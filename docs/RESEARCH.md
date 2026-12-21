# Rust 开发调研 · 11 个开源项目

[多 AI 任务表](TASKS.md) · [M1 策略与验收](M1-RUST.md) · [M0–M6 路线](PLAN.md) · [首页](../README.md)

优先看[模块复用与窗口评估](OP-STUDIO.md)。项目名指向上游仓库，源码链接指向固定提交。两个新增实验与原有四项首轮任务并行，后面的九项保留原有研究范围。

## 首要参考

| 项目 | 源码位置 | 在本项目中如何验证 |
| --- | --- | --- |
| [OP Studio](https://github.com/ZSeven-W/op-studio) | [后台边界](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/lib.rs#L1-L10)、[并发写入](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-orchestrator/src/concurrent.rs#L1-L30)、[视觉验证](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-services/src/validation_providers.rs#L42-L60) | [10](https://github.com/bear20252026/AI-3D-Studio/issues/10) 验证独立编译和调用。M3 验证多 AI 修改冲突，M4 验证按实际画面复核。 |
| [Jian](https://github.com/ZSeven-W/jian) | [OP 固定的子模块](https://github.com/ZSeven-W/op-studio/tree/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/vendor) 与 [原生宿主](https://github.com/ZSeven-W/op-studio/blob/17fce0da52bb8492b5b472f90f0ba67837bcfbe0/crates/op-host-native/Cargo.toml#L1-L11) | [11](https://github.com/bear20252026/AI-3D-Studio/issues/11) 与 egui 接收相同帧和状态。08 只接一种正式窗口，09 验证可见运行。 |

## 首批阅读

| 项目 | 源码位置 | 在本项目中如何验证 |
| --- | --- | --- |
| [agent-browser](https://github.com/vercel-labs/agent-browser) | [connection.rs · 会话启动锁 L1109–1116](https://github.com/vercel-labs/agent-browser/blob/04a1760c08d130cb8d2da1073d1f9cb5a7b6503d/cli/src/connection.rs#L1109-L1116)， [读写重试 L1495–1520](https://github.com/vercel-labs/agent-browser/blob/04a1760c08d130cb8d2da1073d1f9cb5a7b6503d/cli/src/connection.rs#L1495-L1520) | **04、05、06** 同时发出两次打开请求，只创建一套进程。模拟跳跃响应丢失，按原请求 ID 查询结果，检查是否重复起跳。原版驱动仍使用 Playwright。 |
| [Mozilla sccache](https://github.com/mozilla/sccache) | [commands.rs · connect_or_start_server L387–420](https://github.com/mozilla/sccache/blob/9933152164479ca6429588e7411c5660311a54b1/src/commands.rs#L387-L420) | **05、06** 拆分握手、启动、等待就绪与超时。先测显式启动，后续再考虑自动启动。区分端口占用、协议不符和工作进程启动失败。 |
| [Tokio](https://github.com/tokio-rs/tokio) | [watch.rs · 只保留最新值 L1–10](https://github.com/tokio-rs/tokio/blob/5fb19a83dcd29e63fbd1c185c3a478607b67bd67/tokio/src/sync/watch.rs#L1-L10)， [进程管理](https://docs.rs/tokio/latest/tokio/process/)， [有界消息队列](https://docs.rs/tokio/latest/tokio/sync/mpsc/) | **01、05、08** 慢窗口只收最新状态。命令队列满时返回繁忙，按任务号保存所有离线验证结果。停止指定会话后查进程树。 |
| [Bevy](https://github.com/bevyengine/bevy) | [bevy_remote · 远程协议 L1–24](https://github.com/bevyengine/bevy/blob/addd6a4822e8ef2cb462c224a9007d3fd555cf95/crates/bevy_remote/src/lib.rs#L1-L24)， [headless_renderer.rs · 离屏读回 L1–13](https://github.com/bevyengine/bevy/blob/addd6a4822e8ef2cb462c224a9007d3fd555cf95/examples/app/headless_renderer.rs#L1-L13) | **01、06** 参考请求 ID、方法、参数和结构化错误。**M6** 再研究原生渲染读回，M1 继续使用原版 Humanoit。 |

## 观察窗口和后续建模

| 项目 | 源码位置 | 在本项目中如何验证 |
| --- | --- | --- |
| [Rerun](https://github.com/rerun-io/rerun) | [数据中继 L1–15](https://github.com/rerun-io/rerun/blob/7cfad537c2ed136dfacfdc9ea86819a4589d95fb/crates/data_flow/re_relay_server/src/lib.rs#L1-L15)， [整体架构](https://github.com/rerun-io/rerun/blob/7cfad537c2ed136dfacfdc9ea86819a4589d95fb/ARCHITECTURE.md) | **08、09** 分离采集、保存与显示。观察端晚加入时取得当前画面和时间，核对同帧的动作和布料记录。 |
| [egui](https://github.com/emilk/egui) | [eframe 入口 L1–13](https://github.com/emilk/egui/blob/74e4dac7ac472446af76e8e6ec85581bb777fdfb/crates/eframe/src/lib.rs#L1-L13)， [eframe 文档](https://docs.rs/eframe/latest/eframe/) | **11、08** 原生窗口订阅已有场景。反复打开和关闭，检查页面、角色和 ThreadFit 进程数不变。 |
| [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) | [counter_stdio.rs · 标准流分离 L12–27](https://github.com/modelcontextprotocol/rust-sdk/blob/e189bc69f46d30e2da20c863bfb3031f356d62fa/examples/servers/src/counter_stdio.rs#L12-L27) | **M3** 复用 01 的命令定义，标准输出留给协议。对照 [Humanoit 现有 MCP](https://github.com/azakhary/humanoit/blob/29ef3b4d429ff6211194d36fe369158e784d0e1c/docs/browser-and-mcp.md)，核对 CLI 和 MCP 的结果与权限。 |
| [Graphite](https://github.com/GraphiteEditor/Graphite) | [dispatcher.rs · 命令调度 L150–175](https://github.com/GraphiteEditor/Graphite/blob/9bea894a9e7ae08aa6526d99e7b676c0395b0705/editor/src/dispatcher.rs#L150-L175) | **M3** 让窗口、脚本和 AI 发送同一类编辑命令。通过不同入口修改并撤销同一对象，核对场景版本。 |
| [Zoo Modeling App](https://github.com/KittyCAD/modeling-app) | [KCL cache.rs · 最近成功状态 L43–67](https://github.com/KittyCAD/modeling-app/blob/4f46cb3ba54e28e7ab115c726e1d86f5c49d2e13/rust/kcl-lib/src/execution/cache.rs#L43-L67) | **M3、M4** 为脚本、输入和资源记录版本。故意让建模脚本执行失败，验证稳定工程仍能打开和重放。 |

## 当前原型与接口

| 已有实现 | 本仓库的阅读顺序 |
| --- | --- |
| [Humanoit 原版 · 29ef3b4](https://github.com/azakhary/humanoit/tree/29ef3b4d429ff6211194d36fe369158e784d0e1c) | [工程读取](../game/load.mjs) → [运动与画面](../game/play.mjs) → [游戏无头测试](../tools/gamecheck.mjs)。[静态出图](../tools/render.mjs)用于独立对照。 |
| [ThreadFit · 86bfe66](https://github.com/ycwdjb599-hub/ThreadFit/tree/86bfe66fdc68c14f5b1c242f3240ece11d40c523) | [服务端连接](../game/server.mjs) → [布料进程](../game/fabric.py) → [控制网格](../game/controls.json) → [运动与物理断言](../tools/gametest.mjs)。 |

这两项是已有子模块，单独列出。上面十一项是调研对象，不能据此认定已集成。决定引入依赖时，记录实际版本、许可、构建成本和选用理由。

Rust 起步工具可查 [clap 参数解析](https://docs.rs/clap/latest/clap/_derive/_tutorial/)、[serde_json](https://docs.rs/serde_json/latest/serde_json/)、[tracing](https://docs.rs/tracing/latest/tracing/)、[Tokio 命名管道](https://docs.rs/tokio/latest/tokio/net/windows/named_pipe/)和 [Windows 本机管道权限](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipe-security-and-access-rights)。这些文档跟随上游更新，实施时按 Cargo.lock 中的版本复核。
