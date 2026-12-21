# OP Studio 与 Jian 的复用评估

[总计划](PLAN.md) · [并行任务](TASKS.md) · [原版验收](M1-RUST.md) · [开源索引](RESEARCH.md)

**当前决定**　把 OP Studio 作为 Rust 编辑器架构的首要参考。继续由 `studiod` 持有工程、动作和任务。保持原版 Humanoit 读取、动漫渲染、ThreadFit 物理与无损出图。Jian 和 egui 只负责显示已有画面。当前已读源码，独立编译、接入和性能结论均待实验。

**固定输入**　[OP Studio 源码 17fce0d](https://github.com/ZSeven-W/op-studio/tree/17fce0da52bb8492b5b472f90f0ba67837bcfbe0)、[工作区清单](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/Cargo.toml#L1-L31)、[子模块清单](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/.gitmodules#L1-L10)、[Jian 仓库](https://github.com/ZSeven-W/jian)。实验按 OP Studio 该提交的 gitlink 选择 Jian、Casement 和 agent-rs，报告实际 SHA。上游根目录有 [MIT 声明](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/LICENSE)，计划引入的每个依赖、素材和字体需分别记录来源、版本、许可与需保留的声明。

## 先定边界

| 可以现在采用的设计 | 落在 Studio 的位置 | 不得破坏的行为 |
| --- | --- | --- |
| 一个后台接收多个客户端的命令 | 01、05、06 共用同一份协议和结果查询 | 关闭人类窗口或 CLI 后，动作继续。只有明确停止才回收会话 |
| 每个 AI 在独立候选中积累修改，统一提交 | 01 预留工程版本和对象 ID，M3 验证冲突与回退 | 一个候选失败不污染主工程。对同一对象的过期写入必须报告冲突 |
| 渲染后再验证 | 02、04、07 提供证据，M4 进行视觉复核 | 同步记录版本、机位、动作帧和物理采样。检查失败或未运行都不能算通过 |
| 显示独立于计算 | 11 比较窗口框架，08 接正式会话 | 观察端不启动第二份游戏、布料或人物渲染。保留将来用系统默认或自选浏览器查看的能力 |

[文件后台](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/mcp_serve.rs#L1-L12)围绕 `.op` 文档工作，[实时桌面路径](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/mcp_live.rs#L1-L6)把快照与写操作交给界面线程。[三维舞台](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/docs/NATIVE_3D.md#L129-L145)面向可编辑部件和静态几何。两者都不能直接证明霜翎能在窗口退出后继续运动。我们的验收始终以原版 `.humanoit`、配套骨骼和物理数据为准。

## 10 · OP Studio 模块能独立使用吗

[认领 #10](https://github.com/bear20252026/AI-3D-Studio/issues/10) · 建议分支 `m1/10-op-reuse` · 结果写入 `docs/reports/m1-op-reuse.md`。

| 先读这些源码 | 需要回答的问题 |
| --- | --- |
| [op-ai 清单](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-ai/Cargo.toml#L1-L16) | 直接依赖只有 serde_json。用本地模拟提供者验证消息与模型能力接口，列出实际网络传输还需哪些宿主能力 |
| [op-editor-core](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-editor-core/src/lib.rs#L1-L8) 和 [依赖](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-editor-core/Cargo.toml#L14-L21) | 能否借鉴状态、撤销与命令调度，同时让 Studio 只读打开原工程，独立保存修改 |
| [op-host-services](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/lib.rs#L1-L10) 和 [依赖](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/Cargo.toml#L32-L59) | 无窗口服务仍依赖编辑器 UI、加载器和导出模块。列出最小可拆接口和依赖成本，检查是否需要图形线程 |
| [op-cli](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-cli/src/usage.txt#L1-L22)、[op-mcp](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-mcp/Cargo.toml#L18-L34) 和 [按部件修改](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-mcp/src/model3d.rs#L35-L100) | 测试多个客户端能否共用请求 ID、结果查询与对象级更新。CLI 作为可执行程序单独测试，不能把命令行调用算成 Rust 库链接 |
| [op-orchestrator 的并发缓冲](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-orchestrator/src/concurrent.rs#L1-L30) 和 [依赖](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-orchestrator/Cargo.toml#L11-L25) | 能否只引入并发控制与候选隔离，避免将整套编辑文档类型带入 Studio |
| [视觉验证提供者](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/validation_providers.rs#L42-L60) 和 [实际选择逻辑](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/design_session.rs#L115-L139) | 检查启用、禁用和提供者缺失三种情况。真实截图、视觉推理与几何验证分开报告 |

**实验步骤**　上游检出放在本机单独目录。以下是待执行的 PowerShell 示例，运行位置为独立的 OP Studio 源码目录。记录编译器、系统、GPU 和依赖版本。每个包独立记录退出码及首个阻塞原因。

```powershell
git checkout --detach 17fce0da52bb8492b5b472f90f0ba67837bcfbe0
git submodule update --init --recursive
git submodule status --recursive
rustc -Vv
cargo -V
foreach ($pkg in @('op-ai','op-editor-core','op-cli','op-mcp','op-orchestrator','op-host-services')) {
    cargo tree --locked -p $pkg -e normal
    cargo build --locked -p $pkg
    Write-Output "$pkg build exit $LASTEXITCODE"
    cargo test --locked -p $pkg
    Write-Output "$pkg test exit $LASTEXITCODE"
}
```

1. **原仓构建**　固定上游及子模块版本。记录每个包的直接及传递依赖、首次和增量耗时、产物大小。测试共享缓存与独立冷构建分开标明。
2. **独立使用**　在 `experiments/op-reuse/` 建独立工作区。库包从外部调用公开 API，可执行程序测试进程接口。以 01 样例复测状态读取、重复写入去重和断线后结果查询。记录引入的 UI、文档、脚本、网络及运行时依赖。无法拆出时列出最小阻塞点。
3. **对照决定**　对每个包标明原仓构建、独立调用、语义验证、依赖成本、许可、撤回路径。候选结论为直接依赖、独立进程适配、只参考设计或证据不足。只有独立复现、行为符合、许可明确且收益大于维护成本的选项才可提接入 PR。证据不足时 05、06 沿用 Studio 原生协议。

## 11 · Jian 与 egui 的同条件比较

[认领 #11](https://github.com/bear20252026/AI-3D-Studio/issues/11) · 建议分支 `m1/11-viewer-lab` · 结果写入 `docs/reports/m1-viewer-choice.md`。

先看 [OP 原生宿主](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-native/Cargo.toml#L1-L11)与 [egui 的 eframe 入口](https://github.com/emilk/egui/blob/74e4dac7ac472446af76e8e6ec85581bb777fdfb/crates/eframe/src/lib.rs#L1-L13)。在 `experiments/viewer-lab/` 做两个独立窗口。输入共用同一份原尺寸 RGBA 帧、帧号、时间戳、加载阶段和模拟输入。保持硬件、分辨率、DPI、刷新节奏和构建模式一致。每个窗口至少冷启 3 次，交替测试并单列每次结果。

| 核对项目 | 判定方法 |
| --- | --- |
| 保真与交互 | 在 1:1 显示下检查内容区域像素和色彩，核对中文、缩放、窗口响应、首帧和首个输入反馈 |
| 成本 | 分别记录窗口创建、帧传输和呈现延迟，比较帧时间中位数和 P95、CPU、GPU、峰值内存、依赖和产物 |
| 生命周期 | 注入慢消费者、断开和重连，验证旧帧可丢弃、任务结果不丢失，窗口关闭后释放本地显示资源 |
| 真实场景 | 07 通过后，08 用所选窗口接入直播，09 复测 3 次重连、30 分钟运行及进程树。离线结果仅作窗口开销对照 |

08 启动时先读 11 的报告。Jian 若通过保真与生命周期检查，且在预先选定的瓶颈指标上有超出重复测试波动的收益，记录代价后可采用。证据不足或实验尚未结束时用 egui / eframe 基线推进。正式窗口仍须通过 A1–A6，失败项保持开放。两个实验均不改主工作区依赖，后续引入要单独评审。

## M3、M4 的可复现案例

- **M3 多 AI 编辑**　从同一工程版本分别修改发饰和翅膀。先检查各自的对象与骨骼依赖，再由一个写入端合并。第二轮让两个 AI 同时改同一根骨骼，验证第二个过期请求被拒绝、候选仍可取回。M1 的任务并行只指不同执行者在独立分支开发。
- **M4 自动复核**　固定原画、相机和动作，记录修改前后同一姿态下的 PNG、网格与碰撞结果。视觉评审输出问题位置、对象 ID 和修改建议，碰撞仍用几何检测。未配置视觉服务时标为未执行。每轮都从最新候选重新抓图，用保留动作复测，再决定接受或回退。
