# M2 稳定与性能（代码 / Linux 单测阶段报告）

日期：2026-12-22 · 分支：`m2/stability-perf` · 基线：M1 main `d80ec32`

> 本轮按用户要求先完成代码与 Linux 单测 / 模拟验证，不等待 BEAR 真机实测。
> 真机性能复测（A3 30 分钟、A6 残留、3 冷启 + 10 热抓图计时）保留为后续阻塞项。

## 1. 交付内容

### 1.1 性能追踪与指标（host 侧 + 协议 + CLI + 落盘）

- 协议新增 `metrics` 方法（`Method::Metrics`，无 `session_id` 要求）与 `MetricsSnapshot` 类型：
  - `queue`: 容量、当前深度、峰值深度、已受理数、`queue_full` 拒绝数；
  - `tasks`: 提交 / 成功 / 失败 / 活跃数，逐任务 `task_id/request_id/method/status/duration_ms/finished_at`（最多 500 条环形缓冲，查询可限 100/1000 条）；
  - `frames`: 抓帧请求 / 成功 / 失败、慢消费者丢弃、字节数、最近 / 平均 / 最大耗时、最近 PNG 路径与时间；
  - `process`: host PID、RSS / 虚拟内存 / 线程数（Linux 读取 `/proc/self/statm` 与 `/proc/self/status`，非 Linux 为 0）、会话数、worker 数 / PID 列表、订阅数；
  - `cache`: 工程摘要命中 / 未命中 / 失效、会话复用、open 次数、worker 拉起 / 重启 / 复用；
  - `subscriptions`: 活跃数、送达数、慢消费者丢弃数、故障事件丢弃数；
  - `recovery`: 启动加载检查点数、恢复会话 / 任务数、递增 generation 次数、最近检查点时间。
- host `ServiceInner::metrics()` 汇总台账 / 订阅 / 会话 / 检查点指标；每次查询原子写入
  `<run_root>/metrics/latest.json`（临时文件 + rename），并发查询安全。
- CLI 新增 `studio metrics [--no-tasks] [--history-limit N]`，走统一协议客户端（只读重试语义不变）。
- `hello.capabilities` 追加 `metrics`、`metrics-persist`、`checkpoint-recovery`、`slow-consumer-metrics`（只追加，不改既有能力）。

### 1.2 资源复用与增量计算

- `open` 同会话同工程摘要继续复用既有 worker，并记录 `session_reuses` / `worker_reuse`，不重复拉起 / 加载（`load_count` 保持 1）。
- 新增 `DigestCache`：按 `(路径, 文件长度, mtime 纳秒)` 缓存工程 SHA-256 与 `ProjectDigest`；未变化时命中缓存，
  元数据变化时判定失效并重新哈希，避免重复读大文件；命中 / 未命中 / 失效均进入 `cache` 指标。
- 有界队列补齐指标：容量、当前深度、峰值深度、`queue_full` 拒绝次数。
- 慢消费者语义补齐：`Subscriptions::broadcast` 使用 `try_send`，有界队列满时立即丢弃并计入
  `dropped_slow`（故障主题另计 `dropped_by_topic`），不阻塞模拟、命令处理与其他观察者；指标同时暴露在
  `subscriptions` 与 `frames.dropped_slow_consumers`。
- 状态缓存继续作为 `status` 的只读来源（浏览器忙时仍可响应）；检查点使重启后也能返回旧快照。

### 1.3 故障恢复：检查点 + 崩溃后恢复

- 新增 `<run_root>/<session>/checkpoint.json`（原子写入），保存：
  会话 ID、代次、工程摘要、阶段、最新快照、打开任务号、停止标记、最新帧引用、更新时间，以及该会话的
  请求 / 任务台账条目（含原始请求指纹、任务记录与已记录响应）。
- 触发时机：`open` 创建会话、worker `ready` / `state` 事件、`motion_done`、`capture_done`、`fault`、`stop`。
- host 重启 `ServiceInner::new` 时扫描全部检查点：
  - 把请求 / 任务记录灌回台账，崩溃前已完成的 `capture` / `open` / `motion` 结果仍可按原 `task_id` / `request_id` 查询；
  - `status` 对仅存在检查点的会话返回旧快照，标记 `stale=true`、`stale_reason=recovered_from_checkpoint`；
  - 再次 `open` 以检查点 `generation + 1` 启动新代次（`resumed_generations` / `worker_restarts` 计数），旧结果 / 旧帧不混入当前代次；
  - 已显式 `stop` 的检查点不参与恢复代次递增。
- 模拟验证方式：fixture worker `normal` 启动后强杀 worker 进程（不调用 `stop`），丢弃 host 服务对象，以同一
  `run_root` 重新构造 `ServiceInner`，断言旧结果可查、旧快照可读、新 `open` 代次 = 旧代次 + 1。

### 1.4 观察窗口 / 重连指标埋点（供后续真机实测）

- `studio-viewer` 新增输出字段：`connect_samples_ms`、`reconnect_count`、`disconnect_count`、
  `reconnect_delay_ms`、`frames_since_connect`、`frames_after_reconnect`、`connection_uptime_ms`；
  原有 `connect_count/connect_ms/first_state_ms/first_frame_ms/frame_time_ms/mailbox` 保持兼容。
- 断连时递增断连计数并记录重连延迟；重连后成功展示的帧分别计入 `frames_after_reconnect`。
- 真机 30 分钟长稳、断连重连 3 次与真实帧指标仍需 BEAR 后续验收，本阶段只完成埋点与编译检查。

## 2. 测试与验证

- `cargo test -p studio-host --test host m2_ -- --test-threads=1`：4/4 通过：
  - `m2_metrics_are_persisted_and_queryable`
  - `m2_queue_rejection_and_peak_are_counted`
  - `m2_slow_consumer_drops_events_without_blocking`
  - `m2_checkpoint_recovers_results_state_and_generation_after_crash`
- `cargo check -p studio-cli`、`cargo check -p studio-viewer` 通过（viewer 仅既有 dead_code 警告）。
- 回归（2026-12-22 实跑）：`cargo test --workspace --exclude studio-viewer -- --test-threads=1` 全绿
  （protocol 16 + contracts 18、host 单测 4 / `assets` 13 / `host` 24、CLI 11 等）；`python3 scripts/verify.py`
  `Snapshot: 371 records, 0 mismatches` / `PASS`。`studio-viewer` 集成测试在 4GB 内存下需用
  `CARGO_BUILD_JOBS=1` 串行链接（并行两个 lld 会互相等待），串行后 4/4 通过（见 M3 报告 §7）。

## 3. 未完成 / 阻塞（如实列出）

- BEAR 真机性能实测未执行：3 次冷启动 + 10 次热抓图计时、30 分钟稳定性、真实帧 / 内存采样、viewer 真实断连重连 3 次；
- Windows 上 `/proc` 不可用，RSS / 虚拟内存 / 线程数返回 0；Windows 进程内存需后续用 Win32 API 采集；
- 脚本 / 几何 / revision 等 M3 能力不在本报告范围（见 `docs/reports/m3-free-programming.md`）。
