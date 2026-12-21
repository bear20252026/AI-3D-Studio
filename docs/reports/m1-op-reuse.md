# M1-10 · OP Studio 模块解耦评估报告（Issue #10）

- 分支：`m1/10-op-reuse`
- 实验区：`experiments/op-reuse/`（独立 Cargo 工作区，自带 `Cargo.lock`，不改动主工作区依赖与锁）
- 上游固定输入：`17fce0da52bb8492b5b472f90f0ba67837bcfbe0`
- 配套说明：[OP-STUDIO.md §10](../../docs/OP-STUDIO.md) · [任务表](../../docs/TASKS.md) · 实验区 [README](../op-reuse/README.md)

## 1. 结论先行

**三层判定严格分开，不互相替代：**

| 层级 | 含义 | 本批结果 |
| --- | --- | --- |
| 上游编译通过 | 在固定检出上 `cargo build` 取得退出码 0 | op-ai、op-editor-core、op-mcp、op-cli、op-orchestrator(lib)；op-host-services 未编译 |
| 独立调用通过 | 在隔离工作区从外部实际调用上游公开 API 并跑通 | **仅 op-ai** |
| 适合接入 | 行为符合、许可明确、收益大于维护成本，可提接入 PR | **仅 op-ai 的窄接口**；其余均不接入 |

> 证据不足时，05、06 沿用 Studio 原生协议与自有实现；本报告不把“上游能编译”当作“可以嵌入 Studio”。

### 1.1 给各任务的建议（摘要）

- **#1 协议**：保持 Studio 原生信封、`request_id` 指纹、幂等回放、`request_conflict`、断线按原 ID 查询；不把上游 `.op` 文档类型 / UI 类型引入协议。`project_version`、`target_object_ids` 作为 M3 预留可选字段。
- **#5 Rust 后台**：自建常驻会话与任务登记表，按原生协议实现断开不关场景、显式停止回收；**不链接** op-host-services / op-orchestrator。可借鉴 op-ai 的提供者 trait 抽象、M4 三态校验拆分与候选隔离思路。
- **#6 Rust CLI**：按原生协议实现命令、结果查询、错误码与安全重试；op-cli 仅作交互参考，**不作为 Rust 库链接**。

## 2. 固定输入核对（evidence/upstream/）

| 项 | 记录值 | 核对 |
| --- | --- | --- |
| 上游 HEAD | `17fce0da52bb8492b5b472f90f0ba67837bcfbe0` | `git rev-parse HEAD` 一致 |
| `vendor/jian` | `62ed0b8ff0cd85c69809122e9257254967fe80f7` | superproject gitlink = 子模块实际 HEAD |
| `vendor/casement` | `ffdd672cbda3abe5cd78d056fb75683f2a74f7fe` | gitlink = 实际 HEAD |
| `vendor/agent` | `1bff9040acdfc5aba1cc3574cd37af868bd4a538` | gitlink = 实际 HEAD |
| 上游许可 | MIT（Copyright 2026 ZSeven-W）；workspace `license = MIT` | `LICENSE`、`Cargo.toml` |
| 子模块许可 | jian MIT、agent MIT、anthropic-agent-sdk MIT、**casement Apache-2.0** | `vendor/*/LICENSE` |

> 若未来正式引入任一 crate，须在交付物料中分别记录来源、版本、许可与需保留的声明；Apache-2.0 的 casement 须保留其许可条款。

### 2.1 环境与口径

证据：`evidence/env/env-probe.txt`、`evidence/env/fs-and-contention.txt`。

- OS：Ubuntu 22.04.5（内核 6.6.95 x86_64）；2 vCPU（AMD EPYC 9Y24）；**3.9 GiB 内存、无交换分区**。
- rustc / cargo：1.100.1 stable；上游 `rust-toolchain.toml` 声明 1.94，实验用 `RUSTUP_TOOLCHAIN=stable` 覆盖。
- 构建：`CARGO_BUILD_JOBS=1`；home 为 `hpvs_fs`（FUSE 类网络文件系统）。
- 口径：`direct` = 依赖树根层直接依赖数；`distinct` = normal 闭包去重 crate 数；耗时为墙钟秒。除标注外构建在已有 target 缓存上恢复/增量完成，**不是从零冷构建**。

## 3. 六包结果总表

完整日志：`evidence/packages/<pkg>/`（`tree.txt`、`tree-summary.txt`、`build-first.log`、`build-incremental.log`、`test.log`、`*.meta`、`artifacts.txt`）。

| 包 | direct | distinct | build 退出 | build 耗时 | test 退出 | 通过 / 失败（忽略） | 首个阻塞 / 备注 | 产物大小 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| op-ai | 1 | 5 | 0 | 17.28 s（warm）/ 增量 2.71 s | 0 | 33 / 0 | 无；仅 serde_json，传输无关 | `libop_ai.rlib` 2.0 MiB |
| op-editor-core | 12 | 99 | 0 | 149.01 s（warm）/ 增量 9.56 s | 0 | 1557 / 0 | 无编译阻塞；状态绑定 jian `PenDocument`，默认内嵌 .op 模板 | `libop_editor_core.rlib` 162.9 MiB |
| op-mcp | 14 | 242 | 0 | 181.59 s（恢复/warm） | 0 | 520 / 0（1 忽略） | 无编译阻塞；闭包经 editor-core 拉入 GPU/字体链；默认关闭 `script` 特性 | `libop_mcp.rlib` 82.8 MiB |
| op-cli | 13 | 155 | 0 | 199.90 s（warm）/ 增量 17.34 s | 0 | 128 / 0 | 二进制进程接口，非可嵌入库 | `op` 260.9 MiB（debug） |
| op-orchestrator | 17 | 248 | 0（lib） | 13.27 s（warm）/ 增量 5.26 s | **137（未完成）** | 0 / 0（未进入测试） | `cargo test` 在 FUSE 挂载 target 上卡文件锁（`fuse_setlk`）>2 min 被 SIGKILL；0 条 Compiling；测试闭包大（rquickjs / op-editor-ui / image / 字体链），4 GiB 无交换 | `libop_orchestrator.rlib` 213.7 MiB |
| op-host-services | 49 | 457 | **未编译** | — | **未运行** | — | 构建在锁排队阶段终止，0 条 Compiling；重型闭包未全量构建；仍绑定 EditorState + jian 场景 + op-pen-loader | 无 |

> 说明：op-mcp 增量构建未单独复测；op-orchestrator / op-host-services 的“未完成”均有真实日志与退出码，未伪造通过。

## 4. 逐包评估

### 4.1 op-ai —— 候选「直接依赖」（窄接口）

- **上游编译**：通过；测试 33 passed / 0 failed。
- **独立调用**：通过（见 §5）。隔离工作区实际构造 `ChatRequest`、遍历 `ChatDelta`，分别驱动上游 `EchoProvider` 与本地离线 `ChatProvider` 实现；未联网、未读凭据。
- **依赖成本**：normal 闭包仅 5 个 crate（serde_json 及其传递依赖），wasm32-clean，无 GPU / 网络 / 进程依赖。
- **边界**：trait 是传输无关的；真实 LLM 传输（tokio / reqwest / 子进程 / ACP）按上游设计留在宿主侧，op-ai 不提供。模型凭据与 endpoint 由宿主安全注入。
- **复用形态**：可把 `ChatProvider` / `ChatRequest` / `ChatDelta` / `ThinkingMode` / `EffortLevel` 等数据形状作为 M3 多 AI 接入的内部抽象；接入前需补一次离线契约测试与许可声明核对。
- **撤回路径**：从依赖清单移除 `op-ai`，删除适配层调用；无其他上游闭包被带入。

### 4.2 op-editor-core —— 「仅参考设计」

- **上游编译**：通过；测试 1557 passed / 0 failed。
- **独立调用**：未通过。`EditorState` 直接包装 `jian_ops_schema::PenDocument`（`.op` 文档模型）；selection / tool / viewport / history 全部围绕该节点树，撤销条目克隆整份 doc。
- **阻塞点**：
  1. 复用 `EditorState` 等于把 `.op` 文档模型与 `jian-core / jian-widgets / jian-ops-schema` 一起带入 Studio；
  2. 命令调度 / 撤销不能脱离该文档类型独立使用；
  3. 默认特性内嵌约 7.9 MiB 场景模板 `.op`，关闭需 `--no-default-features` 并自接模板加载钩子。
- **可借鉴**：selection / tool / viewport / history 的分层，以及“候选失败不污染主工程”的状态隔离思路。Studio 工程仍以 `.humanoit` + 骨骼 / 物理数据为准。
- **撤回路径**：未链接；如后续试用，按 §8 删目录即可。

### 4.3 op-mcp —— 「仅参考设计」

- **上游编译**：通过；测试 520 passed / 0 failed（1 忽略）。
- **独立调用**：未做。工具注册表直接挂在上游 `EditorState` / `EditorCommand` 上，无法脱离 editor-core 复用。
- **依赖成本**：242 个 distinct crate；传递拉入 `jian-scene`、`wgpu/ash/naga`、`image/parley/skrifa` 等 GPU / 字体链；`script` 特性启用 rquickjs 原生 QuickJS（默认关闭）。
- **可借鉴**：JSON-RPC 工具注册、对象级更新、过期写入冲突的协议形状。Studio 侧工具注册表自建，不链接上游 MCP crate。

### 4.4 op-cli —— 「隔离适配（独立进程参考）」

- **上游编译**：通过（二进制 `op`）；自有单测 128 passed / 0 failed。
- **独立调用**：不适用。它是进程接口，通过 HTTP MCP 传输驱动运行中的上游编辑器；**命令行调用不能算作 Rust 库链接**。
- **复用形态**：仅参考其命令集、结果查询与错误交互；M1-06 CLI 按 Studio 原生协议实现。
- **依赖成本**：155 个 distinct crate；debug 二进制约 260.9 MiB。

### 4.5 op-orchestrator —— 「仅参考设计 / 证据不足直接依赖」

- **上游编译**：lib 构建通过（warm 13.27 s，增量 5.26 s）；**测试未完成**（`cargo test` 卡 FUSE 文件锁被 kill，退出 137，无通过/失败计数）。
- **阻塞点**：
  1. 并发缓冲 / 候选隔离原语 `clamp_concurrency`、`effective_concurrency` 为 **`pub(crate)`**，不对外导出，外部无法单独复用；
  2. 公共校验 trait 签名取 `&EditorState`（上游 jian 文档状态），隔离不掉 editor-core；
  3. 拉入 `op-editor-ui`、rquickjs、`op-image-enrich`、`jian-core/jian-scene`、tokio、futures，独立维护成本高。
- **可借鉴**：多候选扇出、失败重试阶梯、并发回放按完成顺序原子落盘的设计；M3 候选隔离 / 冲突回退可参考其思路。
- **证据缺口**：本环境未跑通测试；并发与候选隔离的真实行为未在 Studio 侧验证。

### 4.6 op-host-services —— 「证据不足直接依赖」

- **上游编译**：未在本环境取得编译结果；测试未运行。
- **依赖成本**：457 个 distinct crate，拉入 `reqwest/axum`、`wgpu/krilla/resvg`、协作运行时 `op-collab-host`、`github-copilot-sdk`、`keyring`、`accesskit` 等。
- **阻塞点**：
  1. 虽不依赖 winit / 桌面窗口，但无头后端仍经 `EditorState` + jian 场景 + `op-pen-loader` 布局场景，未脱离上游文档 / UI 闭包；
  2. 真实截图提供者走纯 Rust headless wgpu 渲染管线；视觉 LLM 客户端包装 `ChatProvider`，但其输入仍是 EditorState 实时状态；
  3. 协作运行时、Copilot SDK、HTTP/WS 传输与导出模块耦合在同一后端；要最小拆接口需先在 Studio 侧自定义端口 trait。
- **三态校验（M4 相关，源码核对）**：
  - **启用**：注入视觉 `ChatProvider` 且 `OPENPENCIL_VISION_VALIDATION=1` → `RealScreenshotProvider` + `ChatVisionLlmClient`；
  - **禁用**：环境开关默认关闭 → `SkippedScreenshotProvider` / `SkippedVisionLlmClient` 桩，校验短路；
  - **缺失**：未注入 provider（`None`）→ 即使开关开启也回落桩。

## 5. 独立工作区与适配回放（evidence/adapter/）

隔离 workspace：`experiments/op-reuse/Cargo.toml` + 自带 `Cargo.lock`；只链接上游 `op-ai`。
构建 / 运行：`build.meta`（exit 0，4.17 s）、`run.meta`（exit 0，0.06 s）、`replay-report.json`。

### 5.1 上游 op-ai 实际调用

- 构造无附件、无模型 ID 的 `ChatRequest`（历史 2 轮、`thinking=adaptive`、`effort=low`）。
- `EchoProvider` 脚本回放：文本 `["离线回放：", "场景已就绪。"]`，`stop_reason=end_turn`，0 错误。
- 本地离线提供者：1 条 thinking、1 条文本、`end_turn`，0 错误；证明宿主可自实现该 trait。
- 边界标记：`network_access=false`、`credentials_used=false`；未引入 `.op` 文档类型、编辑器 UI 类型、GUI 线程或编辑器进程。

### 5.2 协议样例回放（读取 `tests/contracts/samples/`）

| 场景 | 结果 | 说明 |
| --- | --- | --- |
| `status_query` | 通过 | 提交状态请求，返回快照相位 |
| `idempotent_replay_same_id_same_content` | 通过 | 同 ID 同内容重放，复用留存结果（`replayed=true`），副作用计数不增，任务号一致 |
| `conflict_same_id_different_content` | 通过 | 同 ID 改参数 → `request_conflict`，不产生新副作用 |
| `reconnect_lookup_by_request_id` | 通过 | 断线后按原 `request_id` 取回留存任务结果 |

> 适配层指纹当前用规范化规范 JSON 字符串做相等判定；正式 host 须按 PROTOCOL §12 改为 SHA-256。`project_version`、`target_object_ids` 为 M3 预留可选字段，当前样例以 `generation` 表达代次。

## 6. M3 多 AI · M4 视觉验证接口记录

### 6.1 M3 多 AI 编辑（预留）

- 多执行者可各自实现 `op_ai::ChatProvider` 抽象；会话历史 / 附件形状可复用。
- 候选隔离、对象级过期写入冲突、第二轮同骨骼改写被拒等语义，参考 orchestrator 设计；Studio 侧在自有协议与工程版本 / 对象 ID 上落地，不引用其闭包。
- 预留字段：`project_version`（工程版本）、`target_object_ids`（目标对象 ID）；旧代次结果不得混入新代次。

### 6.2 M4 自动复核（预留）

- 三条链路分开记录：**真实截图**、**视觉推理**、**几何验证**；未配置视觉服务时标“未执行”，不得算通过。
- 三态：启用 / 禁用 / 缺失（见 §4.6）。每轮从最新候选重新抓图，保留动作复测，再决定接受或回退。
- 可对齐的 trait 形状：`ScreenshotProvider::capture_root_frame(&state) -> Option<base64 PNG>`、`VisionLlmClient::validate(req) -> VisionResponse`、`ValidationProviders` 三件套；但其 `state` 参数类型在 Studio 侧应替换为自有快照，不引入上游 `EditorState`。

## 7. 未测项与限制

- 冷构建 / release profile 体积 / wasm32 目标均未测；表内耗时多为 warm / 增量。
- 真实 LLM 网络传输、模型凭据注入、协作多人会话、QuickJS 脚本扩展、headless 渲染导出管线未测。
- op-orchestrator 测试、op-host-services 全量构建与测试未在本环境完成；其并发 / 候选隔离 / 无头后端行为未获运行证据。
- 环境约束：2 CPU / 3.9 GiB 无交换；home 为 FUSE 类网络文件系统，文件锁等待可能卡死；同机有其他 M1 执行者并发争抢 registry 缓存锁。
- 未做上游与 Studio 类型的二进制兼容、ABI 或升级漂移评估。

## 8. 撤回办法

1. 删除 `experiments/op-reuse/` 整个目录（实验代码、独立锁、适配层、证据文本）。
2. 若后续在主清单加入过 `op-ai` 依赖，从对应 `Cargo.toml` 与 `Cargo.lock` 移除；本实验**未修改**主工作区根 `Cargo.toml` / `Cargo.lock`。
3. 上游检出 `../../upstream/op-studio` 为仓库外目录，单独删除不影响本仓库；只读参考 `../../refs/op-studio` 同理。
4. 被忽略的缓存：`experiments/op-reuse/target/`、上游 `target/`、大二进制与 `.op/.png` 均不进入版本控制。

## 9. 证据索引

- 环境：`evidence/env/env-probe.txt`、`evidence/env/fs-and-contention.txt`
- 检出 / 子模块 / 许可 / fetch：`evidence/upstream/01..10-*.log`
- 六包取证：`evidence/packages/<op-ai|op-editor-core|op-mcp|op-cli|op-orchestrator|op-host-services>/`
- 独立工作区回放：`evidence/adapter/replay-report.json`、`build.log`、`run.stdout.json`、`artifacts.txt`
- 可重放命令：`experiments/op-reuse/README.md` §2
