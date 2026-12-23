# Phase 2 · 真实渲染门限补强（`studio-render` / `studio-viewer`）报告

状态：**viewer 预览视口已移除 `unit_cube` 占位几何，改为把 `SceneDocument` 的真实网格（顶点 / 索引 / 法线 / UV / 蒙皮权重）与材质（base color / metallic / roughness / opacity / 双面 / 表面类别）上传 wgpu 渲染；接入真实数据驱动的 skin / hair / cloth 着色分支、主光 shadow map 与程序化环境漫反射辐照度卷积。本机 fmt / check / clippy `-D warnings` / 相关测试串行通过；无显示环境可编译。**

- 分支：`rust-native/realrender`
- 基线提交：`4a59e54`（main）
- 工作目录：独立 git worktree `rust-native-wt/realrender`；原目录 `AI-3D-Studio` 未改动
- 日期：2026-12-23
- 环境：Linux x86_64，2 CPU，4032 MB 内存，无独显；Rust `1.100.1`，Cargo `1.100.1`；`CARGO_BUILD_JOBS=1`；wgpu 软件回退 adapter（llvmpipe）无头离屏渲染。

> 本报告是 `phase2-studio-render.md`（Phase 2 基线：占位立方体 + 三点光 + 固定环境项）的补强记录；基线报告中“占位几何 / 未接真实场景”的边界以本报告为准。

## 1. 交付物清单

| 路径 | 说明 |
|---|---|
| `crates/studio-viewer/src/scene_bridge.rs` | 新增接入层桥接：`SceneDocument → SceneRenderData`；材质 / 网格 / 蒙皮转换、表面类别判定、几何校验、场景包围盒取景；含可独立单测的纯 CPU 逻辑 |
| `crates/studio-viewer/src/viewport.rs` | 预览视口改为桥接真实场景；无场景 / 空网格 / 非法索引返回真实错误并记录；加载后按包围盒自适应轨道相机；预览状态栏回传网格 / 顶点数 |
| `crates/studio-render/src/types.rs` | 新增 `SurfaceKind`（通用 / 皮肤 / 发丝 / 布料 / 皮革 / 金属）；`PbrMaterial` 增加 `surface` 字段 |
| `crates/studio-render/src/math.rs` | 新增 `smooth_normals`：索引累加面积加权平滑法线重建；`Mat4::ortho` 正交投影（阴影相机用） |
| `crates/studio-render/src/renderer.rs` | 阴影贴图（Depth32Float + 比较采样器 PCF）、程序化环境辐照度卷积贴图上传、顶点布局扩展（关节 / 权重进入 GPU 缓冲）、shadow pass 管线、group(2) 阴影 / IBL 绑定组 |
| `crates/studio-render/src/env.rs` | `EnvironmentLighting::radiance(dir)`：程序化环境在任意方向的辐射度，供 CPU 侧辐照度卷积采样 |
| `crates/studio-render/src/shaders/mesh.wgsl` | 按真实表面类别分支的 skin / hair / cloth / leather / metal 近似着色；深度阴影比较采样；法线采样辐照度贴图 |
| `crates/studio-render/src/shaders/shadow.wgsl` | 新增：主光正交相机深度 pass（仅顶点阶段，光栅化写深度） |
| `crates/studio-commands/src/render_bridge.rs` | 仅补 `..Default::default()` 以适配 `PbrMaterial` 新字段；转换逻辑未重写（见边界 §6） |
| `tests/viewer/viewer.rs` | 新增 Lilia-Contact 归档桥接集成测试（归档缺失时跳过） |

## 2. 实现范围

### 2.1 真实场景网格与材质上传（viewer 路径）

- 桥接 [`scene_bridge.rs`](../../crates/studio-viewer/src/scene_bridge.rs) 逐网格转换：
  - 位置（`vertices`，扁平 `x/y/z`）、索引（`indices`）原样上传；
  - 法线：来源提供则沿用；缺失时 CPU 侧 `smooth_normals` 按三角形面积累加重建平滑法线（`.humanoit` 衣柜部件通常只带 positions/indices）；
  - UV：来源提供则沿用，否则 `[0,0]` 占位；
  - 蒙皮：`SceneSkin` 的关节索引 / 权重随顶点进入 GPU 顶点缓冲（骨骼矩阵求解为延后项，见 §6）；
  - 材质：`base_color`（opacity 叠入 alpha）、`metallic`、`roughness`（clamp 到 `[0.04,1]`）、`double_sided`、表面类别如实映射。
- 校验失败返回真实 `BridgeError`：空场景、空网格、顶点长度非 3 倍数、索引非 3 倍数、索引越界、非有限值；不在渲染层伪造成功。
- 相机取景：`scene_bounds` 计算场景 AABB 中心与半径，轨道相机目标对准中心、距离按半径自适应。
- viewer 预览不再构造 `RenderMesh::unit_cube`；`unit_cube` 仅保留在渲染核心作为合成测试夹具（`types.rs` 测试与 `tests/headless.rs`）。

### 2.2 表面类别与 skin / hair 着色路径

- 类别由**真实场景数据**判定（`classify_surface`）：材质 `shader` 名（skin / hair / leather / woven-cloth 等）、网格 / 部件名称关键词（curls / fringe / bang / shoe / bomber / shell 等）、PBR 参数（metallic > 0.5 → 金属）；识别失败回 `Generic`，shader 内不对所有材质套用无条件常量肤色 / 发色。
- shader 分支（`mesh.wgsl`，近似模型，非完整 BRDF）：
  - **皮肤**：包裹漫反射（wrap diffuse）+ 视角 / 光源背散射次表面暖色近似 + 宽高光；
  - **发丝**：沿切线剥离的双高光近似（双 lobe）；
  - **布料**：高粗糙度漫反射 + 掠角 sheen 近似；
  - **皮革 / 金属 / 通用**：标准 GGX metallic-roughness BRDF。

### 2.3 Shadow map

- 主光方向光正交阴影相机：由场景 AABB 中心 / 半径与主光方向计算 `look_at` + `ortho`；
- 第一遍 shadow pass 把全部网格写入 512² `Depth32Float` 深度贴图（仅顶点阶段，无片元）；
- 主 pass 绑定深度贴图 + 比较采样器，`textureSampleCompareLevel` 做 PCF（硬件插值采样），固定深度偏移 `0.0008` 抑制阴影痤疮；阴影系数只作用于主光直接项；
- 无场景包围盒或环境为 `None`（仅环境光）时关闭阴影，绑定 1×1 占位深度贴图与比较采样器。

### 2.4 IBL 卷积（程序化环境）

- CPU 侧对内置三点光程序化环境做漫反射辐照度离散卷积：黄金螺旋 16 个半球采样方向，按 `max(N·L, 0)` 加权平均 `EnvironmentLighting::radiance`；
- 生成 64×32 RGBA8 等距柱状辐照度贴图上传 GPU；主 pass 按世界法线方向采样，作为漫反射环境项；镜面环境项取 `F0 · 辐照度` 近似。

## 3. 实测证据

### 3.1 真实归档桥接（Lilia-Contact.humanoit）

归档只读解析（`output/Lilia-Contact.humanoit`，未修改）：

| 指标 | 数值 |
|---|---|
| 部件 / 网格（parts） | 156 |
| 顶点 | 196,920 |
| 三角形 | 358,398 |
| 材质 shader | woven（布料）1388 区域、leather（皮革）156 区域 |

集成测试 `bridge_loads_lilia_contact_real_meshes`（`tests/viewer/viewer.rs`）实测断言：

- 桥接后网格数 == 文档网格数（156）；
- 渲染顶点总数 == 文档顶点总数（196,920），无占位几何体顶替；
- 至少一个网格落到非通用表面类别（皮革 / 布料 / 发丝关键词命中）；
- 所有材质 alpha / metallic / roughness 有限且在合理区间。

该测试在本机归档存在时实际执行并通过；其他环境无归档时跳过。

### 3.2 无头 GPU 管线（软件回退 adapter）

`studio-render` 无头测试在 llvmpipe 软件回退 adapter 上实际跑通新管线（shadow pass 深度贴图、辐照度贴图上传、group(2) 绑定、三种 shading 模式 + MSAA 回读）：

- `headless_renders_each_mode_when_adapter_available`：通过；
- `headless_renders_msaa_target_when_adapter_available`：通过；
- `probe_reports_adapter_or_clear_no_adapter`：通过（无 adapter 时如实返回 `NoAdapter`，不伪造渲染）。

## 4. 本机验证结果

命令（`CARGO_BUILD_JOBS=1`）：

| 命令 | 结果 |
|---|---|
| `cargo fmt --all` | 通过，无格式 diff 残留 |
| `cargo check -p studio-viewer --all-targets` | 通过，0 error / 0 warning（ThreadFit 子模块缺失为既有 info 级提示，非本次引入） |
| `cargo clippy --workspace --exclude studio-viewer --all-targets -- -D warnings` | 通过 |
| `cargo clippy -p studio-viewer --all-targets -- -D warnings` | 通过 |

测试（串行 `--test-threads=1`，debug 构建）：

| crate | 单测 / 集成测试 | 结果 |
|---|---|---|
| `studio-render` | 10 lib + 3 headless GPU | 13 passed |
| `studio-scene` | 5 | 5 passed |
| `studio-commands` | 11 lib + 2 integration | 13 passed |
| `studio-viewer` | 14 lib + 6 integration（含 Lilia 桥接） | 20 passed |

## 5. 未达成边界（明示）

1. **骨骼蒙皮求解未上 GPU**：关节索引 / 权重已随顶点上传，但未上传骨骼矩阵缓冲、未在 vertex shader 做线性混合；网格当前以绑定姿态渲染。
2. **无外部 HDRI 解码**：IBL 环境为内置三点光程序化预设；未加载仓库 / 外部 HDR 环境贴图，未做镜面预滤波（prefiltered env map）mip 链，镜面环境项为 `F0 · 辐照度` 近似。
3. **skin / hair 为近似着色模型**：皮肤是包裹漫反射 + 背散射暖色近似，不是完整次表面散射（无厚度 / 透射积分）；发丝是切线双高光近似，不是纤维级 BRDF（无发束几何 / 折射率色散）；布料 sheen 为掠角标量近似。
4. **贴图通道未采样**：`baseColorMap / normalMap / roughnessMap / opacityMap` 尚未进入 GPU 纹理绑定；本归档部件也未携带贴图，材质颜色来自常量属性。
5. **阴影为单张方向光 512² 深度图**：无级联阴影（cascade）、无点光 / 聚光阴影、无接触阴影 / 软阴影半径滤波；固定正交视锥按场景 AABB 包围，bias 为固定值；阴影贴图未做 PCSS / 多层滤波。
6. **切线为默认 `[1,0,0]`**：来源未提供切线时发丝 / 各向异性高光只能沿默认切线近似。
7. **`studio-commands` 桥接未同步补强**：`render_bridge.rs` 仍是旧简化映射（opacity 未叠入 alpha、缺法线重建、不带表面类别）；本次只补字段默认值以通过编译。viewer 预览路径走新桥接。
8. **窗口化表面未接入**：渲染器仍为无头离屏管线；egui 预览纹理来自离屏回读，未绑定真实 swapchain。
9. **织物碰撞热力图 / 线框模式**：沿用基线实现，未随真实材质路径重算。

## 6. 保护项确认

本次未改动：`README`、`SHA256SUMS.txt`、`output/Lilia-Contact.humanoit` 归档、`vendor/`（含 ThreadFit 子模块指针）、`docs/TASKS.md`、`scripts/verify.py`；原仓库目录 `AI-3D-Studio` 未触碰，所有改动均在 worktree `rust-native-wt/realrender` 内。
