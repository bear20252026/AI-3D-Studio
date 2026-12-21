# studio-host · `studiod` 常驻服务（M1-05）

`studiod` 是 AI-3D-Studio 的后台常驻服务：持有工作进程、管理会话与代次、
执行有界命令队列、留存任务结果、维护状态快照与观察订阅。控制通道只接受
**本机当前登录用户**连接，不监听公网 / TCP。

协议类型与错误码全部来自 `studio-protocol`；本 crate 不自定义线上字段。

---

## 1. 启动

```bash
# 默认前台运行（实例名 default，运行目录按平台推导）
studiod

# 常用覆盖
studiod --instance preview \
    --runtime-dir /tmp/ai3d-studio-preview \
    --run-root /tmp/ai3d-studio-preview/runs \
    --queue-capacity 32

# 测试 / 开发：覆盖 worker 启动命令（按空白切分为 argv）
studiod --worker-command "node tests/host/fixtures/worker-fixture.mjs"
```

| 参数 | 环境变量 | 默认 | 说明 |
| --- | --- | --- | --- |
| `--instance <name>` | `STUDIO_INSTANCE` | `default` | 实例名；同一实例同一时刻只允许一个存活服务 |
| `--runtime-dir <dir>` | `STUDIO_RUNTIME_DIR` | 平台默认 | socket / 发现文件 / 启动锁所在目录 |
| `--endpoint <spec>` | `STUDIO_ENDPOINT` | 按实例名推导 | 直接指定 Unix socket 路径或 Windows 管道名 |
| `--run-root <dir>` | `STUDIO_RUN_ROOT` | `work/studio-runs` | 会话运行目录、PNG / 元数据、诊断与 stderr 日志根目录 |
| `--worker-command <...>` | — | `node workers/humanoit/worker.mjs` | 覆盖 worker 命令（测试桩 / 调试用） |
| `--queue-capacity <n>` | — | `64` | 有界命令队列容量；满则返回 `queue_full` |
| `--foreground` | — | 前台 | 保留参数以对齐部署约定；本版本即前台运行 |
| `--help` / `--version` | — | — | clap 内建 |

运行目录平台默认值：

- Unix：`$XDG_RUNTIME_DIR/ai3d-studio`（未设则 `/tmp/ai3d-studio-<uid>`），目录权限 `0700`；
- Windows：`%LOCALAPPDATA%\AI-3D-Studio\run`。

## 2. IPC 端点、发现文件与启动锁

### 端点

- Unix：`<runtime-dir>/<instance>.sock`，Unix 域套接字，文件权限 `0600`。
- Windows：`\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`，用户名取 `USERNAME`
  小写、非字母数字替换为 `-`。**Windows 真机 ACL / 多用户行为未验证**，见 §8。
- `--endpoint` / `STUDIO_ENDPOINT` 可直接覆盖端点；不提供固定 TCP 端口。
  内部如需临时端口，只绑定 `127.0.0.1:0` 并由 worker 报告，不使用老端口 5873/5882。

### 发现文件 `<runtime-dir>/<instance>.json`

服务监听器绑定成功、就绪握手完成后才写入；退出时删除（仅删自己拥有的）：

```json
{
  "endpoint": "/tmp/ai3d-studio-1000/default.sock",
  "pid": 48213,
  "protocol_version": 1,
  "session_count": 1,
  "started_at": "2026-12-21T08:30:00Z"
}
```

客户端 / 观察窗口应先读发现文件定位端点；发现文件缺失、PID 不存活或
`protocol_version` 不符时，**不得**接管仅路径 / 端口同名的旧服务。

### 启动锁 `<runtime-dir>/<instance>.lock`

独占创建，内容 `{"pid": <pid>, "started_at": "<rfc3339>"}`：

- 第二个 `studiod` 启动时检测到存活服务：打印诊断并以退出码 `2` 退出，不接管；
- 锁内容损坏或 PID 已不存在（陈旧锁）：删除后重新独占创建；
- 退出时仅释放自己持有的锁；socket / 发现文件同理。

## 3. 线上格式：NDJSON

- UTF-8，一行一条消息，**最大行 65536 字节**（`MAX_LINE_BYTES`）；
- 一条连接可携带多个请求，响应按 `request_id` 配对；
- 协议版本不符（`protocol_version != 1`）：返回 `protocol_version_mismatch`；
- 非法参数：`invalid_argument`；畸形 JSON / 超长行：返回结构化错误后继续读取，
  或安全断开，**不得崩溃**；
- 响应严格使用 `studio_protocol` 的 `ResponseEnvelope` 与类型。

### 握手 `hello`

请求：

```json
{"protocol_version":1,"request_id":"req-hello-0001","method":"hello","session_id":null,"params":{}}
```

响应：

```json
{
  "protocol_version": 1,
  "request_id": "req-hello-0001",
  "ok": true,
  "result": {
    "protocol_version": 1,
    "server_version": "0.1.0",
    "max_line_bytes": 65536,
    "capabilities": ["capture-png","subscribe","worker-nodepipe","idempotent-replay","project-version","target-object-id"],
    "session_count": 0
  }
}
```

### 打开工程 `open`

请求：

```json
{
  "protocol_version": 1,
  "request_id": "req-open-0001",
  "method": "open",
  "session_id": "session-main",
  "params": {
    "project_path": "/work/model.humanoit",
    "accepted_consents": ["terms-ai3d/2026-11-20"]
  }
}
```

响应（异步任务，立即返回 `task_id`）：

```json
{
  "protocol_version": 1,
  "request_id": "req-open-0001",
  "ok": true,
  "result": {
    "task_id": "task-1",
    "session_id": "session-main",
    "generation": 1,
    "status": "queued",
    "project": {
      "path": "/work/model.humanoit",
      "name": "model.humanoit",
      "bytes": 124800,
      "sha256": "9f2c…",
      "project_version": "pv1:9f2c…"
    }
  }
}
```

会话与生命周期规则：

- **单活跃重型工程**：另一会话已有活跃重型场景时，新 `open` 返回 `busy`；
- **同会话同内容合并**：同会话工程 `sha256` 一致时复用已有 worker / 加载，
  只启动一次、只加载一次（`load_count=1`），两次请求得到同一 `session_id` /
  `generation` / `task_id`；
- **同会话不同工程**：`project_changed`，不隐式重载；
- **停止 / 致命故障后重开**：代次递增（`generation+1`），旧代次结果 / 帧不混入；
- 打开前先跑 03 资源检查：条款未确认 → `consent_required`；资源缺失 →
  `missing_assets`；检查失败不启动 worker / 页面。确认记录是真实本机记录，
  无头调用不能伪造用户确认。

### 状态 `status`

加载 / 编译期间也必须响应；快照过期时 `stale=true` 并带 `stale_reason`，
采集时间见 `collected_at`。

```json
{"protocol_version":1,"request_id":"req-status-0001","method":"status","session_id":"session-main","params":{}}
```

### 运动 `motion` / 抓帧 `capture`

- `motion`：立即返回 `MotionResult { task_id, status: queued, sequence }`；
  完成事件 `motion_done` 回填任务记录（`ticks` / `contact_steps` / `all_finite`）。
- `capture`：等待对应 `capture_done` 后返回 `CaptureResult { task_id, status, image }`；
  `image` 含 `png_path` / `metadata_path` / 宽高 / `sha256` / 完整 `CaptureMetadata`。
  等待超时返回 `timeout`。

### 停止 `stop`

关闭本会话页面 / 工作进程树及布料子进程并等待退出，回收端点 / 资源并记录证据；
**只回收本会话子进程**，不杀其他用户 / 浏览器 / 其他会话。停止后状态
`stopped`，`stopped_at` 落盘。

### 结果 `result`

按 `task_id` 或原 `request_id` 查询；客户端断线后仍可查询已留存记录。

```json
{"protocol_version":1,"request_id":"req-result-0001","method":"result","session_id":"session-main","params":{"task_id":"task-1"}}
```

## 4. 观察订阅 `subscribe`

请求：

```json
{
  "protocol_version": 1,
  "request_id": "req-sub-0001",
  "method": "subscribe",
  "session_id": "session-main",
  "params": { "topics": ["state", "frame", "fault"], "include_latest": true }
}
```

先返回 `SubscribeResult`：

```json
{
  "protocol_version": 1,
  "request_id": "req-sub-0001",
  "ok": true,
  "result": {
    "subscription_id": "sub-1",
    "topics": ["state", "frame", "fault"],
    "latest": { "session_id": "session-main", "generation": 1, "phase": "running", "…": "…" }
  }
}
```

之后该连接按行推送 `SubscriptionEventEnvelope`：

```json
{
  "subscription_id": "sub-1",
  "seq": 1,
  "at": "2026-12-21T08:31:02Z",
  "event": { "kind": "state", "snapshot": { "…": "…" } }
}
```

- 主题：`state`（快照）、`frame`（最新帧引用）、`fault`（故障通知）；
- **最新值语义**：慢消费者有界队列（容量 16），队列满时丢弃旧状态 / 旧帧，
  不阻塞模拟、命令处理或其他观察者；故障事件尽力推送；
- 连接断开即退订；离线结果仍可经 `result` 查询，不依赖订阅在线。

## 5. 幂等回放与冲突

- 同一 `request_id` + 相同方法 / 会话 / 参数（规范化指纹一致）→ 回放已存响应，
  不重复执行副作用；
- 同一 `request_id` 但内容不同 → `request_conflict`，客户端应换新的 `request_id`；
- 任务记录按 `task_id` / `request_id` 双索引留存。

## 6. 后台是唯一写入端

- 服务持有 worker 子进程：`node workers/humanoit/worker.mjs --session-id <id>
  --generation <n> --run-dir <dir>`；
- stdin 发 `WorkerCommandEnvelope`，stdout 读 NDJSON 事件，stderr 持续排空到
  会话诊断日志（`worker-stderr.log`），不进入协议流；
- 浏览器 / 观察窗口 / 客户端全部退出：已提交动作与任务继续执行，不停止会话；
- worker 退出 / 崩溃、WebGL 丢失、致命 `fault`：保存诊断文件、当前任务明确失败
  （`worker_failed` / `webgl_context_lost` + `diagnostic_path`），标记会话故障，
  代次在重开后递增；旧帧 / 旧结果按代次隔离。

## 7. 测试模式与证据

- `tests/host/` 为 Rust 集成测试（tokio）；`tests/host/fixtures/` 下的脚本是
  **test double（测试桩）**，不是原版 worker 验收；
- 测试通过 `--worker-command` 注入测试桩，用临时运行目录 / 临时状态目录隔离；
- 至少一个测试真实启动 `workers/humanoit/worker.mjs`：在缺依赖 / 缺资产的环境
  下只会走到故障路径，用于验证错误处理，**不作为原版运行成功证据**；
- 命令与真实输出记录在 `tests/host/evidence/`。

## 8. 未测项（如实标注）

- **Windows 命名管道**：代码按 `tokio::net::windows::named_pipe` 编写，默认
  安全属性限定当前用户；未在 Windows 真机验证 ACL、多用户隔离与断开行为；
- **真实原版 worker 联调**：本机无 Epic 资产、无硬件 GPU，未完成真实渲染 / 抓帧
  链路验收；
- **真实资源联调**：03 资产检查在测试目录内用临时资源 / 注入门控覆盖，未对
  正式发行资产包做端到端验收；
- 固定 TCP 端口复用、跨机访问均不支持；如后续需要远程访问，必须另走明确的
  认证与授权设计。

## 9. 给 06（CLI）/ 07（窗口）/ 08（观察）的交接要点

1. 先读发现文件拿 `endpoint`；连接后第一发 `hello` 校验 `protocol_version`；
2. 请求信封字段：`protocol_version` / `request_id` / `method` / `session_id` /
   `params`；响应按 `request_id` 配对；
3. `open` / `motion` 是异步任务，立即返回 `task_id`；`result` 按任务号 / 请求号查；
4. 订阅连接在 `SubscribeResult` 之后接收事件行；事件行与响应行都带可区分字段；
5. 断线不取消已提交任务；重连后用 `result` 拉取最新状态；
6. 端点 / 路径同名但 PID 不存活或版本不符时，不得接管旧服务。
