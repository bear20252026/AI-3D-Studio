# tests/cli — M1-06 `studio` CLI 测试

> **模拟服务声明**：本目录的 `mock_studio_server.py` 是一个按 Studio 协议 v1
> 回应固定 / 脚本化结果的 **模拟 studiod**，仅用于 CLI 的命令解析、连接、超时、
> 错误码映射、stdout 纯净性与安全重试测试。它**不是真实 studiod**，也不是原版
> 验收环境；真实后台联调属于 M1-07（双终端验收）。

## 1. 从新终端运行

```bash
# 1. 构建 CLI（测试驱动会在二进制缺失时自动执行这一步）
cargo build -p studio-cli

# 2. 运行全部端到端用例（本地模拟服务，不依赖真实后台）
python3 tests/cli/run_cli_tests.py

# 只跑单个用例
python3 tests/cli/run_cli_tests.py --case lost-write-unknown
```

真实输出、每条请求的记录、退出码与摘要保存在 `tests/cli/evidence/<用例名>/`：

- `stdout.txt` / `stderr.txt`：CLI 原始标准输出 / 标准错误；
- `exit.txt`：期望退出码；
- `state/requests.json`：模拟服务收到的全部请求（用于断言“motion 只发一次”等）；
- `summary.json`：用例断言结果；
- `run-log.txt`：本轮全部用例汇总。

手动调试（先自行启动模拟服务）：

```bash
python3 tests/cli/mock_studio_server.py \
    --socket /tmp/studio-demo/demo.sock \
    --state-dir /tmp/studio-demo/state \
    --scenario normal

# 另一个终端
STUDIO_ENDPOINT=/tmp/studio-demo/demo.sock studio hello
STUDIO_ENDPOINT=/tmp/studio-demo/demo.sock studio status --session demo
```

## 2. 命令一览

| 命令 | 用途 | 关键参数 | 写操作 |
| --- | --- | --- | --- |
| `hello` | 握手 / 版本协商与服务信息 | 无 | 否 |
| `open <工程路径>` | 打开（或复用）工程会话，立即返回任务号 | `--session`、`--reuse` / `--no-reuse`、`--accepted-consents a,b`、`--view` | 是 |
| `status` | 读取最近状态快照 | `--session`、`--include state,worker,project,frame` | 否 |
| `motion` | 提交动作时序任务 | `--session`、`--sequence walk,run,jump,land`、`--step action:duration_ms[:blend_ms]`（可重复）、`--steps-file path.json`、`--seed`、`--view` | 是 |
| `capture` | 抓无损 PNG，返回文件位置与元数据 | `--session`、`--view`、`--width`、`--height`、`--target-object obj:ns:id,...` | 是 |
| `stop` | 显式停止指定会话 | `--session`、`--reason` | 是 |
| `result` | 按任务号 / 原请求 ID 查询留存结果 | `--task-id`、`--request-id`（二者至少其一） | 否 |
| `subscribe` | 订阅状态 / 帧 / 故障事件，保持连接直到 Ctrl-C 或对端关闭 | `--session`、`--topics state,frame,fault`、`--include-latest` | 否 |

会话名也可取环境变量 `STUDIO_SESSION`；`status / motion / capture / stop / subscribe`
必须有会话名。

### 全局选项

| 选项 | 环境变量 | 说明 |
| --- | --- | --- |
| `--instance <名>` | `STUDIO_INSTANCE` | 实例名，默认 `default` |
| `--endpoint <地址>` | `STUDIO_ENDPOINT` | 直接指定 Unix socket 路径 / Windows 管道名，优先于发现文件 |
| `--timeout-ms <毫秒>` | `STUDIO_TIMEOUT_MS` | 单次请求超时，默认 10000 ms |
| `--timeout <秒>` | — | 超时的秒级写法（与 `--timeout-ms` 二选一） |
| `--request-id <ID>` | `STUDIO_REQUEST_ID` | 本次请求 ID；只读重试复用同一 ID。注意：`result --request-id` 是按原 ID 查询结果，含义不同 |
| `--json` | — | 兼容标志；输出始终为 JSON |

顶层全局选项（含 `--request-id`、`--instance`、`--endpoint`、`--timeout*`）须写在
子命令之前：`studio --request-id <ID> status --session <会话>`；`result` 子命令自己的
`--request-id` 写在子命令之后，表示按原 ID 查询留存结果。

### 动作序列默认时长（`--sequence` 展开）

| action | duration_ms | blend_ms |
| --- | --- | --- |
| walk | 1200 | 200 |
| run | 1800 | 200 |
| jump | 600 | 150 |
| land | 800 | 200 |
| idle | 1000 | 200 |
| turn_left | 600 | 200 |
| turn_right | 600 | 200 |

`--step` 显式指定时长 / 混合时长；`--steps-file` 提供 `MotionStep[]` JSON，整体替换序列。

## 3. 退出码表（稳定契约）

| 退出码 | 含义 | 对应协议错误码 / 场景 |
| --- | --- | --- |
| 0 | 成功 | — |
| 2 | 参数 / 用法错误 | `invalid_argument`；CLI 本地参数校验失败 |
| 3 | 后台不可达 | `daemon_unavailable`（未启动 / 管道断开 / 端点连不上） |
| 4 | 协议版本不匹配 | `protocol_version_mismatch` |
| 5 | 缺少用户确认 | `consent_required` |
| 6 | 缺少本机资源 | `missing_assets` |
| 7 | 会话不存在 | `session_not_found` |
| 8 | 繁忙 / 队列满 | `busy`、`queue_full` |
| 9 | 请求冲突 | `request_conflict`（同 ID 不同内容） |
| 10 | 等待超时 / 任务未完成 | `timeout` |
| 11 | 其他服务错误 | `session_conflict`、`project_changed`、`task_not_found`、`worker_failed`、`webgl_context_lost`、`internal`、响应格式错误 |
| 13 | 写操作响应丢失，结果未知 | 写命令已发送但未收到响应；按原 `request_id` 查询仍无留存结果 |

## 4. 输出约定

- **stdout 只输出机器可读 JSON**：成功为结果信封，失败为结构化错误信封；
  诊断、进度、人类可读提示写 **stderr**，不进入协议流。
- 信封形如：

```json
{
  "protocol_version": 1,
  "request_id": "req-01J7EXAMPLE0001",
  "ok": true,
  "result": { "task_id": "task-17", "status": "queued" }
}
```

错误信封：

```json
{
  "protocol_version": 1,
  "request_id": "req-01J7CONS0001",
  "ok": false,
  "error": {
    "code": "consent_required",
    "message": "……",
    "retryable": false,
    "details": { "required_consents": [] }
  }
}
```

- 抓帧结果只回传 PNG / 元数据**文件路径**与摘要，不在命令通道传 Base64 或帧字节。
- 工程路径、中文与空格按 UTF-8 原样透传（见 `open-chinese-path` 用例）。

## 5. 常见失败样例

后台未启动（退出码 3）：

```bash
$ studio hello
# stdout: {"ok":false,"error":{"code":"daemon_unavailable",...},"protocol_version":1,...}
# exit 3
```

缺少确认（退出码 5）：

```bash
$ studio open output/Lilia-Contact.humanoit --session demo
# stdout: {"ok":false,"error":{"code":"consent_required","details":{"required_consents":[...]}},...}
# exit 5
```

响应超时（退出码 10）：

```bash
$ studio --timeout-ms 300 status --session demo
# stdout: {"ok":false,"error":{"code":"timeout","retryable":true},...}
# exit 10
```

写操作响应丢失且查不到留存结果（退出码 13）：

```json
{
  "ok": false,
  "error": {
    "code": "result_unknown",
    "message": "未查询到该请求的留存结果；写操作是否生效未知",
    "retryable": false,
    "details": {
      "request_id": "req-uoqvub8bbxyjy4oc",
      "advice": "请稍后用 `studio result --request-id <原请求 ID>` 查询；不要重发写命令"
    }
  }
}
```

## 6. `--request-id` 与安全重试

- **连接阶段**（请求字节尚未发出）：对所有方法做有限次连接尝试（默认 3 次，
  间隔 120 ms），覆盖后台刚启动、socket 暂不可连的竞态；连接建立后不再自动重发。
- **只读方法**（`hello` / `status` / `result`）：连接失败、超时或连接中断时，
  CLI 用**同一请求 ID** 有限次重试（最多 2 次）。调用方也可用 `--request-id`
  指定固定 ID，便于跨进程幂等重试。
- **写方法**（`open` / `motion` / `capture` / `stop`）：**绝不盲目重发**。
  请求已发送但未收到响应（读超时 / 连接中断 / 对端关闭）后，CLI 自动用同一原
  `request_id` 调用 `result` 查询留存结果：
  - 查到记录 → 输出留存结果（退出码 0），stderr 提示“原响应丢失，已按原
    request_id 查询到留存结果”；
  - 查不到（`task_not_found`）或结果查询本身不可达 → 输出“结果未知”信封，
    退出码 13，提示稍后用原 `request_id` 查 `result`，**不重发原写命令**。
- 手动恢复建议：

```bash
# 记录原请求 ID 后，稍后查询（不要重新执行 motion/open/capture/stop）
studio result --request-id req-原请求ID
```

## 7. 端点解析与发现文件

解析顺序：显式 `--endpoint` → 环境变量 `STUDIO_ENDPOINT` → 发现文件
`<runtime>/<instance>.json`（字段 `endpoint`）→ 默认端点。

- 运行目录：`STUDIO_RUNTIME_DIR` 覆盖；Unix 默认 `$XDG_RUNTIME_DIR/ai3d-studio`
  （未设则 `/tmp/ai3d-studio-<uid>`）；Windows 默认 `%LOCALAPPDATA%\AI-3D-Studio\run`。
- 默认端点：Unix `<runtime>/<instance>.sock`；Windows 命名管道
  `\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。
- 发现文件缺失或不可解析时回退默认端点；连不上报告 `daemon_unavailable`（退出码 3），
  CLI 不 panic。

## 8. 与 05（studiod）真实对接注意事项

- 帧为 UTF-8 NDJSON：一行一条 JSON，`\n` 结尾，单行 ≤ 65536 字节；超限内容落盘，
  信封只传路径。
- 响应按 `request_id` 匹配；订阅事件行（`subscription_id` / `topic`）与无法识别的行
  容错跳过；信封 `protocol_version` 必须为 1，否则报 `protocol_version_mismatch`。
- 每次命令新建连接（`subscribe` 保持连接）；CLI 进程退出只关闭自身连接，**不发送
  `stop`**，后台会话继续运行。
- 同 ID 同内容回放由后台按指纹去重；同 ID 不同内容返回 `request_conflict`。
- 抓帧元数据中的 `project_version`、`target_object_ids` 由后台回填，CLI 透传不解读。

## 9. 本目录未覆盖的测试项

- 真实 studiod 进程联调（05 完成后由 07 双终端验收覆盖）；
- Windows 命名管道分支（本环境为 Linux，`cfg(windows)` 代码未经本机编译验证）；
- 真实原版工程画面、像素与物理步数对照（02 基线 / 07 验收）；
- 并发队列压力、长时间订阅、故障恢复与内存趋势（09 总验收）。

## 10. 用例索引

| 用例 | 场景 / 期望 |
| --- | --- |
| `hello` | 握手成功，返回服务信息与能力列表 |
| `status` | 状态快照 `running`，会话身份正确 |
| `motion-sequence` | 逗号序列展开为 4 步，动作顺序与默认时长正确 |
| `motion-explicit-steps` | `--step` 显式时长 / 混合时长透传 |
| `capture` | 返回 PNG 路径与元数据，无 Base64 |
| `stop` | 显式停止会话，返回 `stopped: true` |
| `open-chinese-path` | 中文 / 空格 / 间隔号路径原样透传 |
| `result-by-task-id` | 按 `task_id` 查询留存记录 |
| `result-by-request-id` | 按原 `request_id` 查询留存记录 |
| `error-consent` | `consent_required`，退出码 5 |
| `error-missing-assets` | `missing_assets`，退出码 6 |
| `error-session-not-found` | `session_not_found`，退出码 7 |
| `error-busy` | `busy`（retryable），退出码 8 |
| `error-conflict` | `request_conflict`，退出码 9 |
| `error-version-mismatch` | 版本不匹配，退出码 4 |
| `daemon-unavailable` | 后台未启动，退出码 3 |
| `timeout-slow` | 慢响应超时，退出码 10 |
| `lost-write-unknown` | 写响应丢失；motion 仅 1 次，result 查询 1 次；退出码 13 |
| `lost-write-recovered` | 写响应丢失后按原 ID 查到留存结果，退出码 0 |
| `usage-missing-session` | 缺会话名，退出码 2 |
| `usage-result-missing-id` | result 缺查询标识，退出码 2 |
| `usage-bad-action` | 未知动作名，退出码 2 |
| `survival-reconnect` | CLI 退出后服务仍存活，第二次 `status` 成功 |
| `subscribe-stream` | 订阅握手成功并收到一条 frame 事件 |
