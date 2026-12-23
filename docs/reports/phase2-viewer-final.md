# Phase 2 收尾报告：`studio-viewer` 真实可停靠布局与真实 Inspector / Timeline / Command Log 面板

日期：2026-12-23。分支：`rust-native/viewer2`（基线 `b46b269`，独立 git worktree，未修改 main 工作区）。对应 [Issue #13](https://github.com/bear20252026/AI-3D-Studio/issues/13) Phase 2 中 `studio-viewer` 的收尾工作。

## 1. 交付范围与结论

- 引入真实停靠库 **`egui_dock` 0.23.0**（依赖要求 `egui ^0.38`，与本工作区 `eframe / egui 0.38.1` 兼容；经 crates.io 索引核对版本与依赖后锁定），由它组织四个可停靠、可拖拽、可弹出独立窗口的面板：**场景大纲（Outliner）/ 视口（Viewport）/ Inspector / 时间轴 · 命令日志（Timeline）**。
- 移除 Phase 2 之前用 `egui::Panel::left/right/bottom` 近似的占位布局与 secondary-viewport 分离桥接；面板状态改为纯数据结构 `StudioLayout`，停靠/弹出行为由 `DockState<PanelTab>` 驱动。
- Inspector 三个页签（材质 / 物理 / AI）与 Timeline、Command Log 全部读取真实状态：已加载的 `SceneDocument`、订阅 `SessionSnapshot`、本窗口真实维护的配置与环形缓冲；后端尚未暴露的部分如实显示“尚无数据”，不写硬编码占位数值。
- 拖放加载接入 `studio-scene::load_auto` 真实 loader（`.humanoit` / `.glb` / `.gltf` / `.usd*`），加载失败把真实 `SceneError`（错误码 + 原因）记入面板与命令日志。
- **`crates/studio-viewer/src/client.rs` 未做任何修改**，Phase 0 的只读订阅、300ms 超时轮询取消、最新值邮箱与 10× 重连不泄漏线程测试全部保留通过。

## 2. 面板与真实数据来源

### 2.1 场景大纲（Outliner）

数据来自 `studio-scene::SceneDocument`（拖放/加载成功后保存在 `ViewportBridge.scene`）：

- 来源文件路径、识别格式（`SourceFormat::as_str`）、文件字节数、来源 SHA-256 前 12 位；
- 汇总：网格数 / 顶点数 / 三角形数 / 材质数 / 骨骼数（`SceneDocument::mesh_count / vertex_count / triangle_count`）；
- 逐网格列出名称、顶点数、三角形数、绑定材质 ID；骨架名称与骨骼数；动画条目（名称 / 通道数）；附件数量。
- 未加载场景时：不伪造层级，改为展示订阅快照 `SessionSnapshot.project` 的工程摘要（名称、字节数、SHA-256、版本）；有加载错误时显示真实 `SceneError`。

### 2.2 Inspector · 材质页签

- 先显示当前 `studio-render` shading 模式（真实 `ShadingMode`）。
- 已加载场景时，逐个列出 `SceneMaterial`：`id` / 名称 / shader 名、基础色 RGBA、Metallic / Roughness / Opacity / 双面、五张贴图引用（颜色 / 法线 / 粗糙度 / 遮挡 / 透明，缺失显示 `—`）。
- 未加载场景时明确提示“尚未加载 SceneDocument，无可读的材质 PBR 参数”，不展示示例金属度/粗糙度假值。

### 2.3 Inspector · 物理页签

- 真实 `studio-physics::PhysicsConfig`：物理帧率 Hz、子步数、约束覆盖次数、**CpuSleep（`sleep_quiet_steps`：0 关闭，否则展示安静 tick 数）**、平移/旋转惯性、根速度向量。
- 真实 `studio-physics::TripleRing`：`latest_seq()` 与 `latest()`；有已发布帧时展示帧序号、层数、点总数，无帧时如实说明“环序号 0，独立观察窗口内未运行物理求解器”。
- 热力图开关（`heatmap_enabled`）为面板真实状态，切换时写入命令日志；开关状态已记录，但尚未叠加到渲染预览（见 §6 延后项）。
- 订阅快照里的真实布料统计：ticks、contact_steps、是否全部有限（`ClothStats`）。

### 2.4 Inspector · AI 页签 / Command Log

- 命令记录为 `CommandRecord { seq, at, kind, message }`，环形上限 200 条；分类：连接 / 状态 / 帧 / 故障 / 加载 / 渲染 / 物理 / 操作。
- 顶部展示各分类真实计数；下方倒序列出最近 60 条（序号、分类、时间戳、消息）。
- 记录来源全部为窗口真实发生的事件：连接/重连/失败、代次变化的状态快照、新画面路径、故障事件、场景加载结果、渲染成功/失败、shading 切换、Frame Selected、热力图开关等；不预置演示命令。

### 2.5 Timeline（时间轴）

- 观测历史 `TimelineRow { generation, action, frame, collected_at }` 来自订阅快照：`action.name`、`action.frame`、采集时间；连续相同快照去重，环形上限 200 条。
- 播放头优先指向手动选中行，否则跟随最新一行；每行可点击选中并高亮；“清除历史”清空本地观测（不影响后台会话）。
- 时间轴下半部分复用同一命令环形缓冲展示 AI 命令日志（最近 40 条）。

## 3. 拖放加载与场景接入

- `ViewportBridge::ingest_dropped` 读取 egui 拖放文件列表，按扩展名过滤；命中的文件调用 `ViewportBridge::load_scene` → `studio_scene::load_auto(path, &CacheOptions::default(), progress)`。
- 加载进度经 `LoadProgress` 回调记录最近阶段摘要；成功后保存 `SceneDocument` 与文件路径，把网格/顶点/三角形/材质/骨骼统计写入加载记录；失败时保存 `SceneError` 展示，并把错误码与原因写入命令日志。
- `studio-scene` 以 `default-features = false` 引入：viewer 不启用 OpenUSD 的 `openusd` 依赖；USD 解析路径在该 feature 关闭时由 scene crate 返回明确未启用错误。

## 4. 保留的 Phase 0 / 既有行为

- `client.rs`：握手（hello + subscribe）、本地 IPC 连接、后台读线程 300ms `timeout` 轮询 `stop` 标志、`disconnect()` join 读线程不分离线程、`LatestMailbox` 最新值覆盖与 `skipped` 计数、发现文件协议版本校验——均未改动。
- 既有界面能力保留：首次启动资源/条款确认只读页、连接状态条、暂停/继续、重连、1:1 / 适应窗口、视角偏好、指标面板、metrics JSON 写出、离线测试帧路径。
- 视口既有能力保留：Blender / Maya 轨道预设、拖拽轨道、滚轮缩放、Frame Selected、坐标轴 gizmo、四种 shading 切换、`studio-render` 无头预览渲染与 adapter 探测（无 adapter 时如实记录，不伪造成功）。

## 5. 测试与构建结果

执行环境：Linux 云主机（无显示服务器），Rust 1.100.1，`CARGO_BUILD_JOBS=1`。

| 命令 | 结果 |
|---|---|
| `cargo check -p studio-viewer --all-targets` | 通过（exit 0，Finished `dev` profile） |
| `cargo test -p studio-viewer --test viewer -- --test-threads=1` | **5 passed / 0 failed**（含 10× 同进程断开重连不泄漏读线程测试） |
| `cargo test -p studio-viewer --lib -- --test-threads=1` | **7 passed / 0 failed**（dock 4 项 + viewport 3 项纯数据测试） |
| `python3 scripts/verify.py` | **PASS**：371 条快照记录 0 处不一致；Lilia 工程 24 层、5 张内嵌参考图 |

新增纯数据单测（不依赖 GUI 后端）：

- `dock::tests::records_are_numbered_and_capped`：记录序号单调递增、环形上限 200、分类计数正确；
- `dock::tests::history_dedups_consecutive_and_caps`：连续相同快照去重、历史环形上限 200、选中行跟随最新；
- `dock::tests::select_row_rejects_out_of_range`：越界选中下标被忽略；
- `dock::tests::panel_tabs_cover_four_panels`：四个面板标签齐全且标题非空；
- `viewport::tests::camera_orbit_and_zoom_stay_bounded`：轨道/缩放边界与 Frame Selected 复位；
- `viewport::tests::default_bridge_holds_real_config_and_empty_ring`：默认桥接无场景、空环、真实默认物理配置；
- `viewport::tests::observe_snapshot_records_timeline_row_and_dedups`：快照写入时间轴行并对重复快照去重。

构建期警告（均为既有 crate 自带，非本次引入，未改动对应文件）：

- `studio-scene/src/usd.rs`：关闭 `usd-openusd` feature 时四个未使用导入的告警；
- `studio-physics`：ThreadFit 子模块源码缺失、原生库标记不可用的构建提示。

## 6. 未完成项 / 延后说明

1. **GUI 交互未在有显示环境实测**：本环境无显示服务器，停靠布局渲染、面板拖拽、标签拖动、弹出独立窗口等交互路径只经过编译检查与纯数据单测，未做真人机验证；egui_dock 的窗口表面行为需在桌面环境复验。
2. **物理后端未联到运行中的求解器**：独立观察窗口内没有 ThreadFit 实例，三缓冲环无已发布帧；物理页签展示的是本窗口持有配置的真实默认值，尚未读取运行中物理线程的实时环状态与接触压力；热力图仅记录开关状态，未把热力叠加到渲染预览。
3. **场景文档尚未转换为渲染网格**：无头预览几何体仍是 `RenderMesh::unit_cube` 占位；`SceneDocument` 的网格/材质 PBR 参数已在 Inspector 只读展示，但尚未转换上传到 `studio-render` shader。
4. **拖放加载未做端到端 GUI 验证**：CI / 无文件环境下只验证了 loader 调用与错误处理路径；真实 `.humanoit` / `.glb` 解析后的大纲、材质、骨骼展示需在桌面环境用实际文件复验。
5. **时间轴为本地观测回放**：帧选择只在本地高亮，未联动视口相机或 Inspector 选中具体网格/骨骼；观察窗口仍然只读，不向会话回写任何选择状态。
6. **未在 Windows / macOS 真机构建或实测**；跨平台路径仅按既有 crate 抽象与条件编译推断。

## 7. 变更文件

- `crates/studio-viewer/Cargo.toml`：新增 `egui_dock = "0.23"`、`studio-scene`（default-features=false）、`studio-physics` 路径依赖。
- `crates/studio-viewer/src/app.rs`：接入 `DockState` 与 `show_dock`；快照/帧/故障/连接事件写入命令记录与时间轴；移除旧 SidePanel 布局与 secondary-viewport 分离调用。
- `crates/studio-viewer/src/dock.rs`：`StudioLayout` 纯数据状态、命令记录与时间轴历史环形缓冲、`PanelTab` / `CommandKind` / 记录与行结构及纯数据单测。
- `crates/studio-viewer/src/viewport.rs`：场景/物理/环状态桥接、四个面板真实内容渲染、`TabViewer` 实现、默认停靠布局、拖放 loader 接入与相机/预览既有逻辑保留。
- `Cargo.lock`：仅新增 `egui_dock 0.23.0`、`duplicate 2.0.1`、`paste 1.0.15`、`proc-macro2-diagnostics 0.10.1` 等依赖条目。

未触碰：`client.rs`、`model.rs`、`README.md`、`SHA256SUMS.txt`、`output/Lilia-Contact.humanoit`、`.github/workflows/ci.yml`；未执行全仓 `cargo fmt`。
