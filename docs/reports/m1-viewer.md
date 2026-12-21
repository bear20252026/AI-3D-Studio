# M1-08 原生观察窗口报告（egui / eframe 基线；Linux 构建与模拟 IPC 测试通过，真实会话订阅未通过）

日期：2026-12-21。分支：`m1/08-viewer`。对应 [Issue #8](https://github.com/bear20252026/AI-3D-Studio/issues/8)。

## 1. 选型结论与依据
- 按 M1-11 `docs/reports/m1-viewer-choice.md`：Jian 证据不足（wgpu 表面无法挂载、保真未核对、无实测收益），采用 **egui / eframe 0.38.1 基线**。
- 代价：debug 二进制大（约 473 MiB）、Linux 软件渲染帧时间中位约 45 ms（仅窗口叠加负载，不代表原版帧率）；不引入 Jian/casement 依赖。
- 观察窗口严格只读：只发 `hello` + `subscribe`，不发 `open` / `motion` / `capture` / `stop`，不打开第二套游戏页面或布料进程。

## 2. 已实现（`crates/studio-viewer/`、`tests/viewer/`）
- 首次启动页：复用 M1-03 `AssetConfig` / `ConsentStore::load` / `status_view`，展示三项资源的来源、发布者、用途、条款摘要与匹配、本机确认状态与绑定资源条目；提供“重试检查”“跳过并进入观察窗口”；确认仍由终端 `studio-asset-consent` 完成，窗口只读不代签。
- 只读订阅客户端 `client.rs`：
  - 发现文件 `--discovery` 校验 `protocol_version`，不匹配拒绝接管旧服务；`--endpoint` 直接指定 Unix socket / Windows 命名管道。
  - `connect_viewer()` 发 `hello` + `subscribe`（topics `state`/`frame`/`fault`，`include_latest=true`），读线程持续解析 `SubscriptionEventEnvelope`。
  - 关闭窗口仅断开本连接（读线程退出、后台不受影响）；重连带 `reconnect_counter` 连接序号。
- 最新值邮箱 `model.rs`：状态 / 帧 / 故障各自只保留最新一条，慢消费者覆盖旧条目计数 `skipped`，无界队列不存在；乱序 `seq` 计数。
- 窗口 `app.rs`：显示连接/只读状态、加载阶段、代次、stale、动作、位置、布料 ticks/contact_steps/all_finite、worker/browser/page/webgl/load_count、工程摘要、最近有效帧时间；暂停/继续（暂停期间不消费邮箱，继续后显示最新）、重连、视角偏好（前/后/侧/自由）、1:1/适应窗口、关闭（后台继续）；最新帧按 path 读 PNG 解码显示并记录字节数/解码耗时；故障事件与连接错误展示。
- 指标 `--metrics`：connect_ms、first_state_ms、first_frame_ms、first_input_ms、frames_shown/failed、frame_decode_avg_ms、frame_time median/p95、mailbox received/skipped/events、last_state/last_fault；`--slow` 可注入慢消费者。
- Windows 命名管道用 `std::fs::OpenOptions` 读写打开，编译期按 cfg 分支；Windows 真机未构建/未实测。

## 3. 实测
### 3.1 自动化测试（Linux，`cargo test -p studio-viewer --test viewer -- --test-threads=1`）
4 passed / 0 failed（0.31s）：
- `mailbox_latest_value_skips_old_and_never_blocks`：100 条状态只交付最新（generation=100/run），skipped=99；乱序 seq 计数，不阻塞。
- `mailbox_frame_event_updates_frame_and_snapshot`：frame 事件更新帧引用并同步同刻快照。
- `discovery_requires_matching_protocol_version`：发现文件协议版本不符拒绝接管。
- `viewer_subscribes_only_and_reads_latest_events_without_touching_session`：Unix socket 模拟 studiod，收到 state/frame/fault 最新事件；服务端记录方法严格为 `["hello","subscribe"]`，无 open/motion/capture/stop；断开后读线程快速退出。
> 注：测试为模拟 studiod，**不是**真实原版会话画面证据。

### 3.2 可见窗口冒烟（Linux Xvfb :99，1280×900）
- `DISPLAY=:99 target/debug/studio-viewer --skip-first-run --duration 2 --metrics work/studio-runs/viewer-smoke/metrics.json --offline-frame work/studio-runs/viewer-smoke/test-frame.png`
- 进程正常退出码 0（自动关闭）；中文字体 `DroidSansFallbackFull.ttf` 加载；离线测试帧仅用于 UI 冒烟（非会话证据）；窗口帧时间中位 45.6 ms、P95 408 ms（首次含初始化），为软件渲染下窗口叠加负载，**不得**读作原版帧率。
- 调试产物 `target/debug/studio-viewer` 473 MiB。

## 4. 未通过 / 未测 / 阻塞
- **真实 studiod 会话订阅未实测通过**：M1-07 在 BEAR 真机 capture 超时/worker fault，没有成功新 PNG 帧事件；本环境无真实 Humanoit 资产/GPU/原版可运行环境，不伪造真实画面。
- **双终端/关闭重连真机证据**：模拟 IPC 已测断开重连不重开页面（无 open 方法），但真实后台会话关闭窗口后继续推进、重连不新增页面/布料进程、3 次重连仍依赖 M1-07 抓图与真机通过，未实测。
- **相机控制**：窗口提供视角偏好显示（前/后/侧/自由）；宿主协议无独立设置相机命令，实际抓帧视角仍由 `capture.params.view` 决定，未向会话发送控制命令（遵守只订阅）。
- **画面传输成本**：订阅协议帧事件只传本地 PNG 路径（无像素流）；本次仅记录 PNG 字节/解码耗时。无观察者 vs 单次抓图 vs 持续观察的 GPU 回读/编码/传输对比因 M1-07 capture 失败无法测；不得声称达标。
- **目标**：窗口响应 2 秒、已加载工程重连 3 秒、稳定 24–30 FPS 均未取得真实原版实测，报告明确不宣称达标。
- Windows 构建/运行未测。

## 5. 交接 M1-09
- 复现命令：`cargo test -p studio-viewer --test viewer -- --test-threads=1`；真实会话时 `cargo run -p studio-viewer -- --discovery <runtime>/<instance>.json --session s1 --metrics <run>/viewer-metrics.json`。
- 首次启动页与连接/重连证据（模拟）见 §3.1；真实首次启动/重连证据待真机。详见 `docs/reports/m1-acceptance-precheck.md`。
---

## 6. 2026-12-21 真实会话复测与 Windows 修复
- `studio-viewer` 已在 Windows BEAR 编译成功（eframe 0.38.1，`studio-viewer.exe` 51 MB），修复 Windows 命名管道阻塞读线程在 Drop/join 导致关窗挂起：`client.rs` 在 `cfg(unix)` 才 join，Windows 分离读线程，由 OS 在进程退出时回收。
- 真实 BEAR m108 session s1（M1-07 修复后）运行观察窗口，metrics `viewer-metrics.json`：`connect_count=1`、`connect_ms=4.47`、`last_state.phase=Running`、`last_state.load_count=1`、`font_cjk=C:\Windows\Fonts\msyh.ttc`；该次 5 秒窗口内 `received=0, frames_shown=0`，只验证了真实会话 `hello` + `subscribe` 握手与 `include_latest` 最新快照。
- 真实会话的“关闭窗口后后台继续推进 / 重连 3 次不新增页面或布料进程 / 帧事件解码显示指标 / 慢消费者 skipped”**尚未完成真机实测**：需重新构建含 Windows 分离线程修复的 exe 后用 `--duration` 与并发 capture/motion 采集；Linux 模拟 IPC 单测 4/4 仍通过。
- Linux Xvfb 冒烟与 4 项模拟测试结论不变；仍不得宣称真实原版观察窗口验收通过。
