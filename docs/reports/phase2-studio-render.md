# Phase 2 渲染核心报告：`studio-render`（wgpu 无头/窗口基础）+ `studio-viewer` 布局桥接

日期：2026-12-23。分支：`rust-native/render`（基线 `7fdc1ef`，独立 worktree，未改 main 工作区）。对应 [Issue #13](https://github.com/bear20252026/AI-3D-Studio/issues/13) Phase 2「studio-render + studio-viewer」。

## 1. 交付范围与结论

- 新建 `crates/studio-render`（license `MIT OR Apache-2.0`）：wgpu 30.0.2 无头离屏渲染基础 + CPU 可测数学/数据校验层；核心 crate 平台无关，不引入目标 OS 分支。
- `studio-viewer` 在**未修改 `crates/studio-viewer/src/client.rs`** 的前提下，新增布局/视口状态文件并对 `app.rs` 做最小接入；既有 4 项集成测试保持通过。
- 本机 Linux 云主机枚举到的是 **llvmpipe 软件 adapter**（OpenGL 后端，Cpu 设备类型，fallback），无头离屏渲染已真实跑通；**未在 Windows / macOS 真机构建或实测**，未给出任何 FPS / 门限数字。

## 2. `studio-render` crate API

### 2.1 与场景 crate 解耦的数据类型（`src/types.rs`）

核心不反向依赖 `studio-scene` / `studio-geometry`；后续接入层把既有网格转换为本 crate 类型即可。

- `SceneRenderData { meshes: Vec<RenderMesh>, camera: Camera, mode: ShadingMode, environment: EnvironmentPreset, background: [f32;4], msaa_samples: u32, exposure: f32 }`
- `RenderMesh { name, vertices: Vec<RenderVertex>, indices: Vec<u32>, material: PbrMaterial }`
  - 构造入口：`RenderMesh::new(..)`、`RenderMesh::from_position_normal_uv(name, positions, normals, uvs, indices, material)`、占位 `RenderMesh::unit_cube(name, material)`。
  - 派生：`wireframe_edges()` 去重三角形边列表；`aabb()` 返回 `Option<Aabb>`；`triangle_count()` / `vertex_count()`。
- `RenderVertex { position, normal, uv, tangent, joints: [u32;4], weights: [f32;4], heat }`：关节索引/权重为可选绑定字段，已随顶点结构上传（**见 §6 延后项：shader 尚未求解蒙皮**）。
- `PbrMaterial { base_color, metallic, roughness, emissive, double_sided }`；`PbrMaterial::clay()`、`clamped()`（metallic/roughness/alpha 裁剪到合法区间，roughness 下限 0.04）。
- `Camera { position, target, up, fov_y, near, far, aspect: Option<f32> }`。
- 枚举：
  - `ShadingMode`：`StudioPbr` / `ClayMatcap` / `Wireframe` / `ClothHeatmap`（`label()`、`all()`；常量 `SHADING_MODE_COUNT = 4`）。
  - `EnvironmentPreset`：`Studio`（三点影棚光）/ `Procedural`（程序化渐变天空）/ `None`（仅环境光）。
- CPU 侧校验 `SceneRenderData::validate()`：空网格、索引数非 3 倍数、索引越界、非有限值、MSAA 采样数非法（仅允许 1/2/4/8），错误类型 `RenderDataError`。

### 2.2 CPU 可测数学与环境（`src/math.rs`、`src/env.rs`，不依赖 GPU）

- `math`：`Vec3`（dot/cross/normalize/lerp/scale…）、`Mat4`（列主序 `[f32;16]`，`identity` / `perspective`（zero-to-one 深度）/ `look_at` / `mul`）、`Aabb`、`aces_tonemap`、`linear_to_srgb`、`clampf`。
- `env`：`EnvironmentLighting::from_preset(preset)` 生成主光/补光/轮廓光方向与颜色 + 环境辐照度；`normalized()` 归一化方向。

### 2.3 无头渲染器（`src/renderer.rs`）

- `Renderer::new_headless() -> Result<Renderer, RenderError>`：`pollster::block_on` 阻塞 `request_adapter` / `request_device`；`RequestAdapterOptions` 优先 `LowPower` + `force_fallback_adapter: true`，`compatible_surface: None`。
- `Renderer::probe_headless() -> Result<AdapterInfo, RenderError>`：只探测 adapter/device，不建管线，供环境报告与 UI 桥接。
- `Renderer::render_scene(&SceneRenderData, width, height) -> Result<RgbaImage, RenderError>`：建离屏 RGBA8 目标、可选 MSAA 解析目标、`Depth32Float` 深度；逐网格上传顶点/索引/材质 uniform；管线按 `(mode, samples)` 缓存，线框管线单独缓存；回读按 256 字节对齐行步长拷贝为 `RgbaImage`。
- `AdapterInfo { name, backend, device_type, driver, is_fallback }`（由 `wgpu::AdapterInfo` 转换，`is_fallback` 识别 llvmpipe/swrast/warp/Cpu）。
- 错误：`RenderError::NoAdapter { backend, reason }`（枚举不到 adapter 时返回，**不伪造渲染成功**）、`DeviceRequest`、`Shader`、`Data`（`From<RenderDataError>`）、`Io`。

## 3. WGSL shader 与四种 shading 模式

单一 shader 语言：仅维护 WGSL，不维护 GLSL / HLSL / MSL 派生。

- `src/shaders/mesh.wgsl`（主网格管线，vertex `vs` / fragment `fs`）：
  - 输入 attribute：position(0)、normal(1)、uv(2)、tangent(3)、heat(6)。
  - 三组 uniform：camera（view/proj/view_pos）、scene（mode/exposure/ambient/三点光方向与颜色/背景）、material（base_color/metallic/roughness/double_sided/heat_scale/emissive）。
  - **Studio PBR（mode 0）**：GGX 分布 + Schlick G + Schlick F 三项方向光，金属度/粗糙度 BRDF；环境辐照度近似（漫反射按金属度衰减，镜面近似取 F0）；自发光叠加。
  - **Clay Matcap（mode 1）**：包裹漫反射（`dot(n,key)*0.5+0.5`）+ 视角边缘光，clay 色。
  - **Cloth Collision Heatmap（mode 3）**：逐顶点 `heat` 走深蓝→青→绿→黄→红色带（`heat_ramp`）。
  - 后处理：逐通道 ACES 色调映射（按曝光倍率）→ `linear_to_srgb` 输出。
- `src/shaders/line.wgsl`（Wireframe 独立线列表管线）：复用主网格顶点位置，线色在材质基础色与深灰之间按 0.6 混合。
- **MSAA**：采样数 1/2/4/8（CPU 校验），离屏目标按 `sample_count` 建 MSAA 纹理并解析到主目标。
- **软阴影**：Phase 2 仅为法线/光向近似，**未实现真实 shadow map / PCF**（见 §6）。
- **skin/hair**：当前为近似 BRDF，无独立皮肤次表面散射或发丝各向异性模型（见 §6）。

## 4. wgpu 初始化结果（本机实测）

- 探测结果（`probe_headless` / headless 测试 `--nocapture`）：
  - adapter 名称：`llvmpipe (LLVM 15.0.7, 256 bits)`
  - backend：`Gl`；device_type：`Cpu`；`is_fallback: true`
  - 即：**已跑软件 adapter（llvmpipe 软件 OpenGL）**，不是“wgpu headless 未实际跑”。
- 无头集成测试 `crates/studio-render/tests/headless.rs`：
  - `probe_reports_adapter_or_clear_no_adapter`：探测到上述软件 adapter。
  - `headless_renders_each_mode_when_adapter_available`：四种模式各渲染 64×64，校验宽高且断言输出**非纯色空帧**（存在与首像素不同的像素），通过。
  - `headless_renders_msaa_target_when_adapter_available`：MSAA=4 渲染 48×48，尺寸校验通过。
- 无 adapter 分支：`Renderer::new_headless()` 返回 `RenderError::NoAdapter`，测试在该分支跳过 GPU 渲染断言，CPU 侧逻辑由单元测试覆盖；本 crate 不会在无 adapter 时返回成功图像。

## 5. `studio-viewer` 改动（不改 `client.rs`）

### 5.1 新增文件

- `crates/studio-viewer/src/dock.rs`：`StudioLayout`（三面板可见性、三面板分离态、Inspector 页签、AI 命令日志环形上限 200 条）；`InspectorTab`（材质/物理/AI）；`Panel`（Outliner/Inspector/Timeline）；`push_log`、`toggle_detached`。
- `crates/studio-viewer/src/viewport.rs`：
  - `TrackPreset`（Blender / Maya 轨道预设，拖拽方向约定不同）；`OrbitCamera`（方位角/仰角/距离/目标，`orbit` / `zoom` / `frame_selected` / `eye_position`）。
  - `ViewportBridge`：shading 选择、已加载文件、adapter 报告、渲染状态、预览纹理；`render_preview()` 调用 `Renderer::new_headless()` + `render_scene(320×240)`，无 adapter 时如实记录状态、不伪造成功。
  - 面板内容：Outliner、Inspector（材质/物理/AI 页签占位）、Timeline（播放头占位 + AI 日志滚动区）；左下角 axis gizmo（X 红 / Y 绿 / Z 蓝）；拖放仅接受 `.humanoit` / `.glb`。
  - `show_detached_windows()`：分离面板作为 egui secondary viewport 立即渲染，状态保存在 `StudioLayout` 中。

### 5.2 `app.rs` 最小接入（diff 仅 +33 行）

- `ViewerApp` 增加 `layout: StudioLayout`、`viewport: ViewportBridge` 两字段及默认初始化。
- 工具栏调用 `viewport.toolbar(..)`；左 Outliner / 右 Inspector / 底 Timeline 三个 `Panel`；中央 `CentralPanel` 先放 `preview_area`（无头预览），再保留原 studiod 帧显示；`update()` 末尾调 `show_detached_windows`。
- `crates/studio-viewer/src/lib.rs` 导出 `dock`、`viewport` 模块；`Cargo.toml` 增加 `studio-render = { path = "../studio-render" }`。
- **`crates/studio-viewer/src/client.rs` 本轮未修改**（`git diff` 为空）。

### 5.3 布局实现说明

Phase 2 **未引入 `egui_dock`**：用 egui 内置 `Panel::left/right/bottom` + secondary viewport 实现等价的 Outliner / 视口 / Inspector / Timeline & AI 日志布局；面板可见性与分离态由 `StudioLayout` 持有。后续若需真正的停靠标签拖拽，可在不改动 `client.rs` 的前提下替换为 `egui_dock`。

## 6. 未完成 / 延后项（如实记录）

- **骨骼蒙皮未在 shader 求解**：`RenderVertex` 已上传 joints/weights，但 WGSL 尚未做骨骼矩阵蒙皮求解；当前仅静态姿态占位。
- **软阴影为近似**：无 shadow map、无 PCF；阴影信息未进入 PBR 光照。
- **skin/hair 为近似 BRDF**：无皮肤次表面散射、无发丝各向异性双高光。
- **IBL 为程序化近似**：无外部 HDRI 加载与环境贴图卷积；`EnvironmentPreset` 仅三点光 + 环境辐照度近似。
- **Inspector / Timeline 为占位**：材质参数、布料/碰撞参数、AI 命令执行、时间轴播放头均为 UI 占位，待接 `studio-scene` / `studio-characters`。
- **分离窗口恢复 <1s 未实测**：状态保留机制已实现（状态在 `StudioLayout`），但重开耗时未在本机测量；不承诺该门限。
- **未跑 release 构建与 headless 基准**：4GB 内存、`CARGO_BUILD_JOBS=1` 下 release 编译成本高；本轮仅 debug profile，未给出 FPS / 帧时间基准数字。本机 Linux 可测的是渲染逻辑与 CPU 侧数学，不代表原版帧率。
- **真实 studiod 会话未在本轮验证**：viewer 既有测试为模拟 IPC；无头预览用占位立方体，不代表真实角色画面。

## 7. 跨平台一致性（Cross-Platform Parity）

- **macOS 主线程规则**：`studio-viewer` 入口 `main.rs` 直接在主线程调 `eframe::run_native`，未在 main 入口派生线程；studiod / 物理线程属于后台进程，viewer 侧保持主线程启动。本轮未改动该入口。
- **单一 shader 语言**：仅 WGSL；核心 crate 无 GLSL/HLSL/MSL 派生。
- **无平台分支泄漏**：`studio-render/src` 内仅 `#[cfg(test)]` 测试模块守卫，无 `#[cfg(target_os = ..)]` 平台分支；后端差异由 wgpu 实例描述符吸收。
- **Windows / macOS 未实测**：本机为 Linux 云主机（llvmpipe 软件 adapter）；Windows 构建/运行、macOS 主线程与 Metal 路径均未在本轮验证，不做达标声明。

## 8. 测试与构建结果（本机 Linux，debug）

| 命令 | 结果 |
| --- | --- |
| `cargo test -p studio-render` | **12 passed / 0 failed**（lib 单元 9 + headless 集成 3；lib 0.00s，headless 0.80s） |
| `cargo test -p studio-viewer --test viewer -- --test-threads=1` | **4 passed / 0 failed**（0.32s），既有 4 项：`mailbox_latest_value_skips_old_and_never_blocks`、`mailbox_frame_event_updates_frame_and_snapshot`、`discovery_requires_matching_protocol_version`、`viewer_subscribes_only_and_reads_latest_events_without_touching_session` |
| `cargo check --workspace` | 通过，Finished dev profile（2m10s）；workspace 其他 crate 未被破坏 |
| `python3 scripts/verify.py` | **PASS**（Snapshot 371 records, 0 mismatches；Lilia 24 layers, 5 embedded references） |

环境：rustc/cargo 1.100.1；`PATH=$HOME/.cargo/bin:$PATH`；`CARGO_BUILD_JOBS=1`；wgpu 30.0.2、eframe/egui 0.38.1。

### 8.1 关键证据

- 软件 adapter：`llvmpipe (LLVM 15.0.7, 256 bits)`，backend `Gl`，device_type `Cpu`，`is_fallback: true`。
- 四种 shading 模式 64×64 离屏渲染非纯色校验通过；MSAA=4 48×48 渲染尺寸校验通过。
- `client.rs`、`SHA256SUMS.txt`、`output/Lilia-Contact.humanoit`、子模块均未改动；根 README 未改动。

## 9. 复现命令

```bash
export PATH="$HOME/.cargo/bin:$PATH"
CARGO_BUILD_JOBS=1 cargo test -p studio-render
CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1
CARGO_BUILD_JOBS=1 cargo check --workspace
python3 scripts/verify.py
```

## 10. 交接说明

- 后续接入 `studio-scene`：把场景网格转换为 `RenderMesh`（position/normal/uv/tangent，可选 joints/weights/heat），组装 `SceneRenderData` 后调 `Renderer::render_scene`；渲染核心无需反向依赖场景类型。
- 待办：骨骼蒙皮 shader、真实 shadow map 软阴影、皮肤/发丝着色、HDRI/IBL 贴图加载、Inspector/Timeline 真实参数绑定、release 基准与 Windows/macOS 真机验证。
