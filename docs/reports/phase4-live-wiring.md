# Phase 4 · Live AI Wiring（Issue #13）报告

状态：**Phase 4 代码部分完成；原生场景加载 / SceneStore 联动 / 无头 wgpu 截图链路接通，Rust 与 Python 测试通过，`scripts/verify.py` PASS；来源归档只读未改。**

- 分支：`rust-native/wire`
- 基线提交：`b46b269`
- 工作目录：独立 git worktree `rust-native-wt/wire`（main 工作区 `AI-3D-Studio` 未修改）
- 日期：2026-12-23
- 环境：Linux x86_64，无物理 GPU；wgpu 探测到软件 fallback adapter `llvmpipe (LLVM 15.0.7, 256 bits)`（backend `Gl`，device_type `Cpu`，`is_fallback: true`）；Rust/Cargo 1.100.1；`CARGO_BUILD_JOBS=1`，debug 构建。

## 1. 交付物清单

| 路径 | 说明 |
|---|---|
| `crates/studio-commands/commands.json` | 唯一命令来源；新增 9 个 `scene.*` 命令（32 → 41 条），Rust / CLI / MCP / Python SDK 共用同一注册表 |
| `crates/studio-commands/src/scene_store.rs` | 工作根持久化的原生 SceneStore：`SceneDocument` 热状态 + `studio-revisions` 候选/版本状态；跨进程可恢复 |
| `crates/studio-commands/src/render_bridge.rs` | 无头 wgpu 桥接：`SceneDocument` / `GeometryDocument` → `studio-render` 渲染数据 → PNG；区分已执行 / 未执行 / 失败 |
| `crates/studio-commands/src/lib.rs` | 新命令分发；`feedback.round` 接入候选几何无头截图；SceneStore 相关错误映射 |
| `crates/studio-render/src/renderer.rs` | `render_scene_png`：离屏图像编码 PNG 落盘并返回路径 / 尺寸 / 字节数；`PngRenderOutput` 导出 |
| `crates/studio-commands/Cargo.toml` | 新增依赖 `studio-scene`、`studio-render`、`studio-platform` |
| `sdk/python/ai3d_studio/commands.py` | 本地命令前缀补 `scene.` |
| `sdk/python/tests/test_sdk.py` | 命令面 / 参数校验断言；CLI 跨进程 `scene.load` → `scene.inspect` → `scene.render_headless` 与 revision show/rollback 端到端用例 |

依赖方向保持约束：`studio-scene`、`studio-render` 不依赖 `studio-commands` / `studio-host`；依赖只从命令层指向 scene / render / revisions / validation / geometry / platform，无循环。

## 2. 新增命令（`commands.json` 为唯一来源）

| 命令 | 传输 | 输入 | 返回 / 行为 |
|---|---|---|---|
| `scene.load` | local | `path`（必填）、`cache_dir`、`enable_cache` | `SceneDocument` 摘要（网格 / 顶点 / 三角形 / 材质 / 骨骼 / morph / 动画 / 附件计数）、材质与网格清单、契约、`cache_hit`（冷/暖）、`elapsed_ms`、`rss_bytes` 近似；提交基准 revision |
| `scene.inspect` | local | — | 当前 SceneStore 热状态：摘要、网格清单、材质、骨骼、契约、当前 / 基准 revision 与对象 id 列表、加载元信息 |
| `scene.export_glb` | local | `output_path`（必填） | 当前场景最小 GLB 2.0 导出；返回路径、字节数、网格 / 顶点计数 |
| `scene.render_headless` | local | `output_path` / `output_dir`、`width`、`height`、`shading_mode`、`camera_position/target/up` | 无头 wgpu 离屏 PNG；返回路径、尺寸、字节数、adapter 信息；**无 adapter 明确返回错误码 `no_adapter`，不伪造成功** |
| `scene.revision_fork` | local | `candidate_id`、`base_revision`、`author` | 在 SceneStore 绑定的 revision 存储上 fork 候选 |
| `scene.revision_edit_object` | local | `candidate_id`、`object_id`、`payload`（SceneMesh JSON）、`base_object_hash`、`bone_deps` | 候选对象（网格）编辑，带基准哈希与共享骨骼依赖 |
| `scene.revision_commit` | local | `candidate_id` | 无冲突生成新 revision 并热更新当前原生场景；冲突拒绝并保留候选 |
| `scene.revision_rollback` | local | `revision_id`、`author` | 回滚到历史 revision（生成新 revision，不删历史）并热更新当前场景 |
| `scene.revision_show` | local | `revision_id`（可选） | 当前 revision、基准 revision、全部 revision 与候选状态 |

既有 `revision.*` 命令保持原样，继续服务几何文档链路；`scene.revision_*` 是 SceneStore 绑定的场景侧联动命令。

## 3. SceneStore 联动设计

### 3.1 状态与持久化

- 进程内持有当前 `SceneDocument`；同时把状态落盘到工作根：
  - `<work_root>/scene-state.json`：文档骨架（来源、材质、骨骼、morph、动画、附件、契约）与加载元信息；
  - `<work_root>/scene-revisions.json`：复用 `studio-revisions::RevisionManager`，每个网格以 SceneMesh JSON 作为 revision 对象 payload。
- 新进程（CLI 一次性调用 / MCP 重连）首次访问场景命令时，从工作根恢复：读取 `scene-state.json`，再按当前 revision 状态重建网格集合。
- `scene.load` 重置绑定的 revision 存储并重新提交基准；`scene.revision_commit` / `scene.revision_rollback` 后按 revision 状态重建内存网格并回写持久化状态。

### 3.2 已实现的联动闭环

真实 `scene.load`（Lilia 归档）→ `scene.revision_fork` → `scene.revision_edit_object` → `scene.revision_commit` → `scene.inspect` 反映改名后的网格 → `scene.revision_rollback` 到基准 → `scene.inspect` 恢复原网格。Rust 端到端测试 `scene_load_inspect_commit_rollback_hot_update_e2e` 与 CLI 跨进程用例 `test_cli_scene_revision_show_and_rollback_across_processes` 共同证明该闭环。

### 3.3 边界

- 当前 revision 联动以网格对象为粒度；骨骼 / 蒙皮权重 / morph target / 动画曲线尚未建模为 revision 对象（与 Lilia 样本本身缺失这些维度一致）。
- SceneStore 为单工作根单场景；并发多场景切换未实现。

## 4. M4 无头 wgpu 截图链路

### 4.1 桥接

`render_bridge.rs` 把 `SceneMesh` / `GeometryObject` 转换为 `studio-render` 的 `RenderMesh`（位置 / 法线 / UV / PBR 材质），相机与着色模式由命令参数或 `CameraSpec` 驱动。渲染结果分三种状态：

- `executed`：PNG 落盘，返回路径、宽高、字节数、adapter 信息；
- `not_executed`：无可用 adapter（`RenderError::NoAdapter`），返回原因，不冒充成功；
- `failed`：其他渲染错误，返回错误码与消息。

### 4.2 接入 M4 feedback round

`feedback.round` 在既有软件渲染 / 图像差分 / 碰撞评审之外，新增基于候选几何的无头 wgpu 截图：对 canonical 三视角（front / back / side）逐个渲染到 `<output_dir>/headless/<view>.png`，结果写入评审报告 JSON 的 `headless_renders_candidate`。既有软件渲染与视觉 HTTP 客户端保留；无头截图不阻断既有链路，无 adapter 时逐条记为 `not_executed`。

### 4.3 实测证据（本机 llvmpipe 软件 fallback）

- `scene.render_headless`（128×128）：`executed`，PNG 1477 字节，adapter `llvmpipe (LLVM 15.0.7, 256 bits)` / `Gl` / `Cpu` / fallback。
- `feedback.round`：三视角 `front.png` / `back.png` / `side.png`（96×96）均 `executed`，各 542 字节，adapter 同上。
- `scene.export_glb`：4,608,828 字节，156 网格，196,920 顶点。

## 5. 测试结果

命令（`CARGO_BUILD_JOBS=1`，`--test-threads=1`）：

| 套件 | 结果 |
|---|---|
| `cargo test -p studio-commands` | 11 单元 + 2 MCP 集成，**13 passed / 0 failed** |
| `cargo test -p studio-validation` | **14 passed / 0 failed** |
| `cargo test -p studio-revisions` | **3 passed / 0 failed** |
| `cargo test -p studio-scene`（回归） | **9 passed / 0 failed** |
| `cargo test -p studio-render`（回归） | **3 passed / 0 failed** |
| Python SDK `unittest`（`sdk/python/tests`） | **11 passed / 0 failed**（含 CLI 跨进程 `scene.load` / `scene.inspect` / `scene.render_headless` / revision show-rollback） |
| `python3 scripts/verify.py` | **PASS**：371 records，0 mismatches；Lilia 24 layers，5 embedded references |

关键 Rust 用例：

- `scene_load_inspect_commit_rollback_hot_update_e2e`：真实 Lilia 加载（156 网格 / 196,920 顶点），改名提交后 inspect 反映热更新，回滚基准后恢复原名；归档字节前后一致。
- `scene_load_reports_warm_cache_hit`：冷加载 `cache_hit=false`，同缓存目录二次加载 `cache_hit=true`。
- `scene_render_headless_reports_adapter_or_clear_no_adapter`：有 adapter 校验 PNG 与 adapter 字段；无 adapter 分支断言错误码 `no_adapter`。
- `headless_bridge_synthetic_triangle_or_no_adapter`：合成三角形桥接渲染或明确 `no_adapter`。
- `feedback_round_attaches_headless_renders`：feedback 报告含三视角无头截图，状态为 `executed` / `not_executed` / `failed` 之一。

一致性校验：`commands.json` → Rust 注册表、CLI `commands` 列表、MCP tools 列表、Python `COMMANDS` 同源；`test_cli_commands_matches_sdk_definition` 断言 CLI 与 SDK 命令集合、描述、输入 schema 完全一致。

### 真实归档只读核对

`output/Lilia-Contact.humanoit` SHA-256：`4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a`（加载 / 渲染 / 导出前后一致，未被修改）。实测加载摘要：156 网格，196,920 顶点，358,398 三角形，24 材质，5 附件；样本冷加载约 1.3 s（暖缓存命中），RSS 近似 36.2 MB（进程级近似，非场景专属峰值）。

## 6. 未完成 / 边界

1. 骨骼、蒙皮权重、morph target、动画曲线的 revision 联动尚未建模；SceneStore 当前以网格对象为粒度。
2. 无头截图目前为软件 fallback adapter（llvmpipe）；未在物理 GPU / 真机适配器上验证色彩与性能，采样 / 抗锯齿参数沿用 `studio-render` 默认值。
3. `scene.export_glb` 为最小 GLB 2.0 导出（位置 / 索引 / 法线 / UV / PBR 因子）；蒙皮、morph、动画、贴图不在 Phase 4 边界内。
4. 视觉评审 HTTP 链路保留既有实现；无头截图作为评审输入补充，尚未把 wgpu 截图回传给远程视觉模型打分。
5. 未修改 `README.md`、`SHA256SUMS.txt`、`output/Lilia-Contact.humanoit`、`docs/TASKS.md`、`.github/workflows/ci.yml`、`vendor/ThreadFit`；未执行全仓 `cargo fmt`（新改文件保持格式合理）。
