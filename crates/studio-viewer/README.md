# studio-viewer（M1-08 观察窗口）

egui / eframe 0.38 原生观察窗口基线（选型依据：M1-11 `docs/reports/m1-viewer-choice.md`，Jian 证据不足）。

## 职责边界
- 只通过本机 IPC 对**既有** studiod 会话发 `hello` + `subscribe`（topics `state` / `frame` / `fault`，`include_latest=true`）。
- 绝不发送 `open` / `motion` / `capture` / `stop`，不打开第二个游戏页面，不启动布料/渲染进程。
- 关闭窗口只断开本进程订阅；后台角色、物理与任务继续推进。重连后取最新快照与最新帧引用。
- 状态/帧采用最新值语义：窗口线程用 `LatestMailbox` 只保留最新一条，慢消费者覆盖旧条目并计数 `skipped`。
- 首次启动页只读复用 M1-03 `status_view`：展示三项资源来源、条款摘要、确认记录与资源状态，提供重试/跳过；条款确认仍由终端交互入口 `studio-asset-consent` 完成，窗口不代签。

## 运行
```bash
cargo run -p studio-viewer -- \
  --endpoint /path/to/runtime/studiod.sock \
  --session s1 \
  --metrics work/studio-runs/viewer-metrics.json
# 或发现文件：
cargo run -p studio-viewer -- --discovery /path/to/runtime/m107.json --session s1
```
参数：`--skip-first-run` 直接连接；`--duration <sec>` 自动退出（测试）；`--slow <ms>` 注入慢消费者；`--offline-frame <png>` 仅用于 UI 冒烟（明确标注为离线测试帧，非会话证据）；`--state-dir <dir>` 覆盖确认记录目录；`--no-auto-reconnect` 关闭 2 秒自动重连。

## 测试
```bash
cargo test -p studio-viewer --test viewer -- --test-threads=1
```
测试用本机 Unix socket 模拟 studiod，验证只读订阅、最新值覆盖/skips、帧事件、发现文件协议版本校验，不断言真实原版画面（真实画面需要 M1-07 真机通过，当前未通过）。