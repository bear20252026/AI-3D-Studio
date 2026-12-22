# Issue 核对报告 · #1–#11（Phase 4 台账整理）

- 基线提交：`7fdc1ef`（分支 `rust-native/release`，工作树起始干净）
- 核对日期：2026-12-23
- 核对方式：GitHub REST API 拉取 `bear20252026/AI-3D-Studio` 全部 open/closed issues 的标题与正文；本地证据对照仓库内代码、测试与 `docs/reports/`。
- **边界：本报告只做核对与建议，未实际关闭任何 issue，也未发表评论。** 关闭/保留由主 agent 决定。
- 参考评估：`docs/reports/overall-assessment.md`（§1.2 M1 逐任务核验）。Issue #13 是 Option A（Rust-native）转向计划，部分 M1 任务被其 Phase 0–3 取代；下文逐条标注取代关系。

## 结论速览

| Issue | 标题（缩写） | 本地状态 | 证据等级 | 建议 |
| --- | --- | --- | --- | --- |
| #1 | M1-01 Rust 工作区与会话协议 v1 | 核心已交付（protocol + contracts） | A+B | **可关闭**（协议 v1 保留；Option A 扩展类型时再开新 issue） |
| #2 | M1-02 原版画质/运动/性能基线 | 部分完成：静态核对完成；真实同相机帧与物理基准未取得 | A+B | **保留**（待真机基线采集；不要用历史样本冒充） |
| #3 | M1-03 本机资源检查/用户确认/缓存复用 | 代码与模拟完成；真机人工确认入口与多场景拒绝未全量验证 | A+B+C(部分) | **保留**（待真机验收；Option A 原生加载器可能替换资源补齐流程） |
| #4 | M1-04 Humanoit 无头场景与 ThreadFit 常驻 | 真实链路打通；按 Option A 决定退出在线路径，仅留离线参考/导出 | A+B+C(部分) | **建议关闭（被 Option A Phase 1 原生加载器取代）**；保真对照仍需 #2 基线 |
| #5 | M1-05 studiod 常驻/并发/进程回收 | 核心通过；关闭重连/30 分钟、残留端口/GPU 指标未实测 | A+B+C(部分) | **保留**（可靠性缺口；Option A 将重构为 single-writer 核心） |
| #6 | M1-06 studio CLI 与机器可读结果查询 | 五命令与安全重试本地通过；真机完整命令矩阵未逐项复测 | A+B+C(部分) | **建议关闭代码部分**，错误码/发现文件/超时矩阵留待 Phase 0 修复后复验 |
| #7 | M1-07 双终端同场景运动与保真验收 | **未通过**：缺严格双终端并发证据、专门腾空帧 PNG、与 #2 基线的外观 diff | B+C(部分) | **保留**（阻塞级验收；Option A Phase 1/2 验收后重跑） |
| #8 | M1-08 可关闭重连 Rust 观察窗口/首启页 | **未通过真机**：真实帧 `frames_shown=0`；关闭继续/3 次重连/资源指标未测；Option A 用 wgpu 视口取代 | A+B+C(部分) | **建议关闭（被 Option A Phase 2 wgpu 视口取代）**；egui 快照壳退役 |
| #9 | M1-09 复测窗口/异常恢复/第二人物并出 M1 验收表 | **未通过**：无最终 `m1-acceptance.md`；A1/A2 部分、A3/A5 未完成、A4/A6 部分 | C(部分) | **保留**（Option A Phase 0–3 门槛取代 M1 验收标准；验收表随新阶段重出） |
| #10 | M1-10 OP Studio 模块独立编译与复用边界 | 评估交付完成：仅 `op-ai` 窄接口可考虑，其余不接入；未引入依赖 | A+B | **可关闭**（评估结论已归档；后续接入另立 issue） |
| #11 | M1-11 Jian 与 egui 观察窗口对比 | 评估交付完成：Jian 表面挂载失败，结论采用 egui；离线帧对照 | A+B | **可关闭**（选型记录归档；Option A Phase 2 视口选型以 wgpu 为准） |

> 另有 #12（M1-01 Rust 工作区/协议）已关闭；#13 为本转向计划，不在本次逐条核对范围。

## 逐条明细

### #1 · M1-01 定义 Rust 工作区和会话协议 v1
- **验收对照**：工作区与 `studio-protocol` 包已建立；协议版本、请求 ID、会话 ID、任务 ID 语义在 `crates/studio-protocol/`；`open/status/motion/capture/stop/result/metrics` 信封与错误码在 `crates/studio-transport/src/lib.rs`、`sdk/python/ai3d_studio/client.py` 有对称实现。
- **本地证据**：`crates/studio-protocol/`、`tests/contracts/`；SDK 传输测试（本机复跑 9 项、2 跳过，OK）。评估记录：protocol 16 + contracts 18 序列化/往返/未知版本/错误参数测试通过。
- **缺口**：无真实原版事件流的长期兼容性数据；Option A 的 scene/render/physics 拆分可能扩展协议类型。
- **建议**：**关闭**。协议 v1 主干已交付；后续协议演进跟随 Phase 0–3 新 issue，不在本任务内追加。

### #2 · M1-02 记录霜翎原版画质、运动和性能基线
- **验收对照**：`tests/baseline/` 静态核对完成（20 张原始图 0 不符，见评估报告）；离线帧交接脚本与阻塞证据在库。
- **缺口**：Linux 云主机无授权资产/GPU，无法启动原版；真实同相机原版帧、位移/布料/接触步数、冷启动与波动范围未完整取得。Issue 明确禁止拿历史样本冒充本次实测。
- **建议**：**保留**。在 BEAR/Windows 真机补采基线后关闭；该基线同时服务 #7 外观 diff 与 Phase 2 视口保真对照。

### #3 · M1-03 检查本机资源、用户确认和缓存复用
- **验收对照**：资产检查/同意/准备模块在 `crates/studio-host/src/assets/`、`tests/assets/`；`resources/manifest.json`、`resources/epic-sources.json`、`scripts/verify.py` 支撑摘要/核对；评估记录 assets 13 项测试，BEAR 曾写入真实授权记录并通过 open 确认门。
- **缺口**：真实人工 TTY 确认入口、多场景资源拒绝/损坏/断网/版本变更未在真机全面验证；缓存复用与重复请求只执行一次主要由模拟覆盖。
- **与 Option A 关系**：原生加载器（Phase 1）可能替换原版 Companion 补齐流程；资源许可与用户确认仍需保留。
- **建议**：**保留**，待真机验收；资源补齐边界在 Phase 1 落地后复核本任务范围。

### #4 · M1-04 保持 Humanoit 无头场景和 ThreadFit 进程常驻
- **验收对照**：`workers/humanoit/`、`tests/worker/`；Node 协议测试 11/11；BEAR 真实 worker/Edge/ThreadFit 进入 `running`，修复后 capture/motion 成功（评估记录）。
- **缺口**：独立 worker 重复出图/新运行目录完整重放证据不足；浏览器冷启动与崩溃问题正是 Issue #13 转向的动因。
- **与 Option A 关系**：#13 §1/Phase 3 明确 `workers/humanoit` 退出在线路径，仅作离线参考/保真导出；原生 ThreadFit FFI 由 Phase 3 `studio-physics` 承担。
- **建议**：**关闭（被 Option A 取代）**，并在关闭说明中保留 worker 目录作为离线保真对照；真实场景常驻由 Phase 1/3 重新验收。

### #5 · M1-05 实现 studiod 常驻服务、并发控制和进程回收
- **验收对照**：`crates/studio-host/`、`tests/host/`；评估记录 host 4 单测 + 24 集成（含 M2 4 项）+ assets 13；BEAR 真实会话/抓图/motion/stop 有数据。
- **缺口**：A3 关闭重连/30 分钟浸泡、A6 残留端口/GPU 指标未实测；Windows 进程 RSS/内存/线程指标当前返回 0。Issue #13 §1 同时指出 host 单体 `server.rs` 过大、锁中毒风险，列入 Phase 0 拆分。
- **建议**：**保留**。初始常驻服务已成型，但可靠性与资源回收缺口未闭环；Phase 0 拆分与 Phase 4 指标/沙箱落地后复验。

### #6 · M1-06 实现 studio 命令行和机器可读结果查询
- **验收对照**：`crates/studio-cli/`、`tests/cli/`；评估记录 CLI 11 测试、模拟端到端 24/24；SDK 本机复跑通过。五命令、结果查询、JSON 输出与安全重试在本地路径成立。
- **缺口**：真机完整命令矩阵（stop/发现文件/中文路径/缺资源/后台未启动/超时/拒绝/版本不匹配）未逐项复测；`client.rs` 错误码双引号问题列入 Phase 0 修复（#13 §1）。
- **建议**：**关闭代码主干**，遗留错误码与真机矩阵挂到 Phase 0/#5 跟踪；若主 agent 倾向保守，可保留到 Phase 0 修复后一并关闭。

### #7 · M1-07 用两个独立终端验证同一场景的运动与保真
- **验收对照**：`docs/reports/m1-session.md`；BEAR 复测 3 次冷启到 running、同会话顺序 front/back PNG、10/10 热抓图、motion ticks/contact/all_finite/位移/高度有记录（评估 B+C 部分）。
- **未通过项**：缺"两个独立终端严格同时并发"的脚本证据；未抓取专门腾空帧 PNG；与 #2 基线的外观差异图/结构核对未做。Issue 明确模拟服务通过、递增帧号或单角度截图都不算验收。
- **建议**：**保留**（阻塞级）。Option A Phase 1 原生加载与 Phase 2 视口就绪后，按 A1/A2/A4 标准重跑双终端验收。

### #8 · M1-08 实现可关闭重连的 Rust 观察窗口和首次启动页
- **验收对照**：`crates/studio-viewer/`、`tests/viewer/`；egui/eframe 只读客户端、4 项模拟 IPC 测试、Xvfb 冒烟；BEAR 编译后 hello/subscribe/latest 快照 connect=4.47ms（评估 A+B+C 部分）。
- **未通过项**：真实帧事件 5 秒内 `frames_shown=0`；关闭后任务继续、3 次重连不新增进程、真实解码/显示指标未测；Windows 线程/管道句柄泄漏列入 Phase 0（#13 §1）。
- **与 Option A 关系**：#13 §2/Phase 2 以 eframe + wgpu 重建视口（PBR/IBL/ACES/可停靠面板/轨道控制），当前 egui 快照壳被取代。
- **建议**：**关闭（被 Option A Phase 2 取代）**；视口真实帧显示、重连与性能指标由 Phase 2 新 issue 承接。

### #9 · M1-09 复测可见窗口、异常恢复和其他人物，发布 M1 验收表
- **验收对照**：`docs/reports/m1-acceptance-precheck.md`（A1–A6 预检表与修复后复测更新）；无最终 `m1-acceptance.md` 通过报告。
- **未通过项**：A1/A2 部分，A3 未完成，A4 部分，A5 未完成，A6 部分；3 冷启/10 热抓图计时未按规范完整落盘；第二人物复测、故障注入与 30 分钟浸泡未闭环。
- **与 Option A 关系**：#13 Phase 0–3 设有独立硬门槛（真实加载耗时/峰值内存/FPS/30 分钟稳定性），M1 验收标准被新阶段门槛取代。
- **建议**：**保留**，但标注"标准已被 Option A 阶段门槛取代"；最终验收表在 Phase 0–3 完成后重出，不在旧 M1 任务内关闭。

### #10 · M1-10 独立编译 OP Studio 模块，验证 Rust 后台和 AI 接口复用边界
- **验收对照**：`experiments/op-reuse/`（独立 Cargo 工作区）、`docs/reports/m1-op-reuse.md`、`experiments/op-reuse/evidence/`；6 包编译/测试/依赖树/最小调用取证，结论仅 `op-ai` 窄接口可考虑，其余不接入。
- **缺口/边界**：未正式引入任何上游依赖；评估结论限于离线构建与适配接口回放。
- **建议**：**关闭**。复用边界评估已交付并归档；未来若接入 `op-ai` 窄接口，另立实现 issue。

### #11 · M1-11 在相同画面和状态输入下比较 Jian 与 egui 观察窗口
- **验收对照**：`experiments/viewer-lab/`、`docs/reports/m1-viewer-choice.md`、`experiments/viewer-lab/evidence/`；离线帧开窗/退出/慢消费者对照；Jian 表面挂载失败，结论采用 egui。
- **边界**：离线输入只验证窗口开销，不作为角色运动/实际帧率证据；软件渲染环境结论受限。
- **与 Option A 关系**：Phase 2 视口以 wgpu 为渲染后端，Jian/egui 选型结论作为历史参考归档。
- **建议**：**关闭**。选型评估完成并记录；视口框架最终选择随 Phase 2 实现 issue 固化。

## 未执行的动作（按要求）

- 未调用任何 issue 关闭/评论/编辑接口。
- 未修改 `docs/TASKS.md`、`SHA256SUMS.txt`、`output/Lilia-Contact.humanoit`、子模块或 Rust crate。
- 建议关闭/保留仅为本报告的核对意见；最终处置由主 agent 决定。
