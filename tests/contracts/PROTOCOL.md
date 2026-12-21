# Studio 会话协议 v1（PROTOCOL.md）

> 本文件是 M1-01 交付的对外契约，与 `crates/studio-protocol/` 中的 Rust 类型
> 一一对应。M1-03 资源、M1-04 工作进程、M1-05 host、M1-06 CLI、M1-08 观察窗口
> 均按本文件与 `samples/` 样例独立开发。样例目录：`tests/contracts/samples/`。
>
> 协议版本：`PROTOCOL_VERSION = 1`（Rust 常量见 `version.rs`）。

## 1. 传输 framing

| 项 | 约定 |
| --- | --- |
| 编码 | UTF-8 JSON |
| 帧划分 | NDJSON：一行一条 JSON 对象，`\n` 分隔；不允许一条消息跨行 |
| 单行上限 | `max_line_bytes = 65536`（64 KiB）。超限内容必须落盘，信封只传文件路径 |
| 控制通道 | CLI / MCP / 观察窗口 ↔ `studiod`。M1 为本地命名管道（仅当前登录用户，拒绝远程连接）；消息方向为请求-响应 + 服务端推送事件 |
| 工作进程通道 | `studiod` ↔ Node 工作进程：协议消息走工作进程 **stdout** 逐行 JSON；浏览器 / Vite / 引擎诊断日志走 **stderr**。两条流持续排空，互不混用 |
| 帧内禁止项 | 不在命令通道传输图像 Base64、大块诊断文本或网格数组；这类内容落盘后传路径与摘要 |
| 换行 | 消息结尾按 `\n` 成帧；Windows 管道上由实现侧处理 CRLF |

## 2. 时间、单位与坐标

| 项 | 约定 |
| --- | --- |
| 时间戳 | UTC RFC3339，样例一律 `Z` 后缀，如 `2026-12-21T13:02:10Z` |
| 长度 / 坐标 | 米（m）；角色位置 `x/y/z` 与离地 `height` |
| 时长 | 毫秒（ms），字段名以 `_ms` 结尾 |
| 摘要 | SHA-256，小写十六进制 64 字符 |
| 坐标轴向 | 沿用原版 Three.js 右手系；具体骨骼 / 局部空间约定由适配层在 04 记录 |

## 3. ID 语义

| 类型 | 格式 | 语义 |
| --- | --- | --- |
| `request_id` | 8–64 字符；首字符字母数字，其余字母数字 / `.` / `_` / `-`；推荐 `req-<ulid>` | 调用方生成，逻辑请求内唯一。幂等重试必须复用同一请求 ID |
| `session_id` | 1–64 字符；小写字母数字与 `-` / `_` | 调用方在 `open` 指定的会话名称，后续请求凭它访问同一常驻会话 |
| `task_id` | `task-<1–16 位数字>`，如 `task-17` | 服务端分配，标识一个异步任务；`result` 按它查询留存结果 |
| `generation`（代次） | `u32`，从 1 起；未绑定工程为 0 | 同一工程每重新载入一次（崩溃重开、停止后再开、上下文丢失重建）加一。旧代次结果不得混入新代次 |
| `project_version`（工程版本） | `pv1:<64 位小写十六进制 SHA-256>`，如 `pv1:9f86d0…0a08` | 由后台按工程**字节内容摘要**生成：同一内容取值稳定，内容变化必然变化。M1 只读写原版 `.humanoit`，摘要取工程包字节（与工程摘要 `sha256` 同源）。抓图结果通过它 + 文件摘要定位到确定工程版本 |
| `target_object_id`（目标对象 ID） | `obj:<namespace>:<id>`；命名空间 1–32 小写字母数字 `-`，ID 1–64 小写字母数字 `.` / `_` / `-`，如 `obj:bone:hair-tail-01`、`obj:cloth:skirt-layer-03` | Studio 自身对象标识。M1 只预留字段，不实现对象级过滤 / 写入语义；M3 多 AI 编辑与对象级冲突检查时启用。协议层**禁止**出现 `.op` 文档、Jian、编辑器 UI / GUI 线程类型 |

## 4. 请求信封

```json
{
  "protocol_version": 1,
  "request_id": "req-01J7OPEN0001",
  "session_id": "demo",
  "method": "open",
  "params": { "project_path": "output/Lilia-Contact.humanoit" }
}
```

| 字段 | 类型 | 必填 | 含义 |
| --- | --- | --- | --- |
| `protocol_version` | u32 | 是 | 必须为 `1`；不符返回 `protocol_version_mismatch` |
| `request_id` | string | 是 | 请求 ID，格式见 §3 |
| `session_id` | string | 条件 | `hello`、`result` 可省略；其余方法必填 |
| `method` | string 枚举 | 是 | 见 §5 |
| `params` | object | 是 | 方法参数，形状见 §5；无参数为空对象 `{}` |

## 5. 方法、参数与结果

### 5.1 `hello`（握手 / 版本协商）

参数：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `client_protocol_version` | u32 | 客户端协议版本 |
| `client` | object? | `{ name, version }` 客户端信息 |

结果 `ServerInfo`：`protocol_version`、`server_version`、`max_line_bytes`、
`capabilities`（数组，如 `capture-png`、`subscribe`、`worker-nodepipe`、`idempotent-replay`、
`project-version`、`target-object-id`）、`session_count`。

### 5.2 `open`（打开 / 复用工程，立即返回任务号）

参数：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `project_path` | string | 工程路径（`.humanoit`），必填非空 |
| `reuse` | bool? | 已载入且内容一致时是否复用，默认 true |
| `accepted_consents` | string[] | 本次接受的确认项 ID（对应 `consent_required` 列出的条目） |
| `options.view` | string? | 初始视角 |

结果 `OpenResult`：`task_id`、`session_id`、`generation`、`status`（初始 `queued`）、
`project`（摘要：`path`、`name`、`bytes`、`sha256`、`project_version`）。

行为约定：缺少用户确认 → `consent_required`（details.`required_consents`）；
缺少依赖 / 资源 → `missing_assets`（details.`missing_assets`）；工程内容与已载入版本
不一致 → `project_changed`；另一重型场景在跑 → `busy`。

### 5.3 `status`（读取最近状态快照）

参数：`include`（字符串数组，可选）：`state`（默认）、`worker`（进程 / 上下文身份）、
`project`（工程摘要）、`frame`（最近有效画面时间）。

结果 `StatusResult`：`session_id`、`generation`、`snapshot`（§7）、`stale`、
`collected_at`。浏览器忙于编译 / 着色器时也必须响应；快照过期时 `stale = true`
并给出 `stale_reason`，采集时间见 `collected_at`。

### 5.4 `motion`（提交动作时序任务）

参数：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `sequence` | MotionStep[] | 必填非空；`action`、`duration_ms`（正整数）、`blend_ms`? |
| `seed` | u64? | 物理扰动随机种子 |
| `view` | string? | 执行期间锁定视角 |

`action` 取值：`idle`、`walk`、`run`、`jump`、`land`、`turn_left`、`turn_right`。

结果 `MotionResult`：`task_id`、`status`（初始 `queued`）、`sequence`。

### 5.5 `capture`（抓无损 PNG，返回文件位置）

参数：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `view` | string? | 视角 / 命名机位；缺省当前相机 |
| `width` / `height` | u32? | 输出像素尺寸；为 0 拒绝，缺省原尺寸 |
| `target_object_ids` | `obj:*`[] | 目标对象 ID 列表。M1 缺省为空（表示当前场景全部对象），仅预留，不实现对象级过滤 / 写入；M3 启用 |

结果 `CaptureResult`：`task_id`、`status`、`image`（`CaptureImage`，§8）。
相机临时切换后由工作进程恢复原位。**不在命令通道传 Base64 或帧字节。**

### 5.6 `stop`（显式停止会话）

参数：`reason`?（记入诊断）。结果 `StopResult`：`session_id`、`generation`、
`stopped`、`stopped_at`。只关闭本会话页面与工作进程树；不得终止用户已打开的
浏览器或其他工程。客户端断开、观察窗口关闭、任务取消与停止会话分别处理。

### 5.7 `result`（按任务号 / 原请求 ID 查留存结果）

参数：`task_id`? 与 `request_id`?，二者至少其一。结果 `TaskRecord`：`task_id`、`status`、
`submitted_at`、`completed_at`?、`result`?（任意 JSON）、`error`?。
命令写入后响应丢失时，先用原请求 ID / 任务号查结果，不盲目重发。

### 5.8 `subscribe`（观察订阅）

参数：`topics`（必填非空数组：`state` / `frame` / `fault`）、`include_latest`?。
结果 `SubscribeResult`：`subscription_id`、`topics`、`latest`（可选最新快照）。
推送事件见 §10。

## 6. 响应信封

```json
{
  "protocol_version": 1,
  "request_id": "req-01J7OPEN0001",
  "ok": true,
  "result": { "task_id": "task-1", "status": "queued" }
}
```

失败：

```json
{
  "protocol_version": 1,
  "request_id": "req-01J7CONS0001",
  "ok": false,
  "error": {
    "code": "consent_required",
    "message": "以下条款 / 授权尚未确认……",
    "retryable": false,
    "details": { "required_consents": [] }
  }
}
```

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `protocol_version` | u32 | 响应协议版本 |
| `request_id` | string | 对应请求 ID |
| `ok` | bool | 成功 `true`；失败 `false` |
| `result` | object? | 成功结果，形状按方法见 §5 |
| `error` | object? | 失败错误体，见 §6.1 |

### 6.1 错误体

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `code` | string 枚举 | 稳定错误码，见 §6.2 |
| `message` | string | 可读说明，不内嵌敏感路径 / 凭据 |
| `retryable` | bool | 是否建议稍后重试；副作用操作重试前必须先查结果 |
| `details` | object? | 结构化细节，按错误码填充（§6.3） |

### 6.2 错误码表

| `code` | 默认 retryable | 含义 | 主要 details 字段 |
| --- | --- | --- | --- |
| `invalid_argument` | 否 | 参数缺失 / 类型错误 / 取值越界 | `session_id` |
| `protocol_version_mismatch` | 否 | 信封协议版本不受支持 | `supported_versions` |
| `consent_required` | 否 | 条款 / 授权尚未确认，确认前不下载、不挂载、不应用预设 | `required_consents` |
| `missing_assets` | 否 | 缺少必需本机依赖或资源 | `missing_assets` |
| `session_not_found` | 否 | 会话不存在或已停止 | `session_id` |
| `session_conflict` | 否 | 会话身份 / 工程内容与预期冲突（如误接管仅端口相同的旧服务） | `session_id`、`worker` |
| `busy` | 是 | 只允许一个活跃重型场景，需等待或显式切换 | `session_id` |
| `queue_full` | 是 | 命令有界队列已满 | — |
| `request_conflict` | 否 | 同一请求 ID 携带了不同方法 / 会话 / 参数 | `session_id` |
| `task_not_found` | 否 | 任务号不存在或已被清理 | `task_id` |
| `project_changed` | 否 | 工程内容 / 伴随数据 / 资源版本已变更，需显式重新载入 | `project` 摘要 |
| `worker_failed` | 否 | 工作进程异常退出或执行失败 | `worker`、`diagnostic_path` |
| `webgl_context_lost` | 否 | 图形上下文丢失；当前任务明确失败，重开产生新代次 | `worker`、`diagnostic_path` |
| `daemon_unavailable` | 是 | 常驻服务不可达（未启动 / 管道断开） | — |
| `timeout` | 是 | 等待超时 | — |
| `internal` | 否 | 服务端内部错误 | `diagnostic_path` |

### 6.3 细节对象

| 字段 | 类型 | 填充场景 |
| --- | --- | --- |
| `required_consents` | ConsentRequirement[] | `consent_required`：`id`、`title`、`notice`、`source`? |
| `missing_assets` | AssetRequirement[] | `missing_assets`：`id`、`kind`、`title`、`expected`?、`found`? |
| `task_id` | string? | 关联任务 |
| `session_id` | string? | 关联会话 |
| `worker` | WorkerIdentity? | 故障时的进程 / 上下文身份 |
| `diagnostic_path` | string? | 落盘诊断记录路径 |
| `supported_versions` | u32[] | 版本不匹配时可支持的协议版本 |

## 7. 状态快照（`SessionSnapshot`）

| 字段 | 类型 | 单位 / 含义 |
| --- | --- | --- |
| `session_id` | string | 会话 ID |
| `generation` | u32 | 会话代次 |
| `worker` | WorkerIdentity | 进程 / 浏览器 / 页面 / 上下文身份（见 §9） |
| `project` | ProjectDigest? | `path`、`name`、`bytes`、`sha256`、`project_version` |
| `phase` | LoadPhase | 加载 / 运行阶段，见 §7.1 |
| `collected_at` | string | 本快照采集时间（UTC RFC3339） |
| `latest_valid_frame_at` | string? | 最近有效画面时间；尚无则 null |
| `ready_at` | string? | 场景就绪时间；未就绪 null |
| `action` | ActionInfo? | `name`、`frame`?、`since`? |
| `position` | Position? | `x`、`y`、`z`（米）、`height`（米，离地高度） |
| `cloth` | ClothStats? | `ticks`、`contact_steps`、`all_finite` |
| `stale` | bool | 快照是否过期 |
| `stale_reason` | string? | 过期依据，如 `worker_compiling_materials`、`worker_unresponsive`、`last_frame_too_old` |

### 7.1 加载阶段（`LoadPhase`）

| 字面量 | 含义 |
| --- | --- |
| `queued` | 任务已入队，尚未开始资源检查 |
| `checking_assets` | 检查授权、资源版本与依赖完整性 |
| `opening_page` | 正在打开无头浏览器页面 |
| `creating_materials` | 正在创建材质 / 着色器 |
| `first_frame` | 已完成首次绘制 |
| `physics_ready` | 物理（布料 / 碰撞）已就绪并回包 |
| `running` | 场景运行中 |
| `fault` | 故障（崩溃、上下文丢失、工作进程退出） |
| `stopped` | 已停止 |

阶段顺序为提案性进度；任意阶段可进入 `fault`，正常收尾进入 `stopped`。
超时与各阶段等待阈值由 05 实现侧按硬件记录，协议层不写死秒数。

## 8. 抓帧结果与元数据（`CaptureImage` / `CaptureMetadata`）

`CaptureImage`：`png_path`、`metadata_path`、`width`、`height`、`sha256`、
`metadata`（`CaptureMetadata`）。

`CaptureMetadata`：

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `session_id` | string | 会话 ID |
| `generation` | u32 | 抓帧时代次 |
| `action_frame` | u64? | 对应动作帧号 |
| `camera` | CameraSpec | `view`、`fov_degrees`?、`position`?（CameraPoint `x/y/z` 米）、`target`? |
| `width` / `height` | u32 | 输出像素尺寸 |
| `format` | string | M1 固定 `"png"` |
| `render_backend` | enum | `webgl` / `webgpu` / `unknown` |
| `physics_sample_time` | string | 物理采样时间（UTC RFC3339） |
| `project_version` | `pv1:*`? | 抓帧时的工程版本；抓图结果通过它 + `file_sha256` 定位到确定工程版本 |
| `target_object_ids` | `obj:*`[] | 本帧关联的目标对象 ID（M1 仅记录，不做对象级过滤 / 写入） |
| `file_sha256` | string | PNG 字节 SHA-256 |
| `bytes` | u64 | PNG 字节数 |

## 9. 工作进程身份（`WorkerIdentity`）

| 字段 | 类型 | 含义 |
| --- | --- | --- |
| `pid` | u32? | 工作进程（Node）PID |
| `browser_id` | string? | 浏览器实例标识 |
| `page_id` | string? | 页面标识 |
| `webgl_context_id` | string? | WebGL 上下文标识 |
| `cloth_process_ids` | string[] | 活跃布料（ThreadFit）子进程标识 |
| `load_count` | u32 | 工程载入次数；热复用为 1，崩溃重开后递增 |
| `active_cloth_connections` | u32 | 当前活跃布料连接数 |

## 10. 订阅协议（host → 客户端 / 观察窗口）

订阅采用**最新值语义**：慢客户端可跳过过期展示帧；离线验证按请求完整留存任务结果。
事件信封：

```json
{
  "subscription_id": "sub-01J7SUB0001",
  "seq": 4,
  "at": "2026-12-21T13:02:12Z",
  "topic": "frame",
  "payload": { "latest_frame_at": "2026-12-21T13:02:11Z", "latest_png_path": "……" }
}
```

| 主题 | 载荷 | 含义 |
| --- | --- | --- |
| `state` | `SnapshotEvent`：`snapshot` | 最新状态快照 |
| `frame` | `FrameEvent`：`latest_frame_at`?、`latest_png_path`?、`snapshot`? | 最新画面引用（不传帧字节） |
| `fault` | `SubscribeFaultEvent`：`session_id`、`generation`、`error` | 故障通知 |

## 11. Worker 逐行 JSON 协议（host ↔ Node，04 / 05 复用）

命令信封（host → worker）：`seq`（单调递增）+ `command` + `payload`。
事件信封（worker → host）：`seq`、`ts`（UTC RFC3339）+ `event` + `payload`。

### 11.1 命令

| `command` | 载荷 | 含义 |
| --- | --- | --- |
| `open` | `WorkerOpen`：`project_path`、`accepted_consents`[] | 显式传入请求工程；禁止静默改用内置角色 |
| `motion` | `WorkerMotion`：`sequence`[]、`seed`? | 提交动作时序 |
| `capture` | `WorkerCapture`：`view`?、`width`?、`height`?、`target_object_ids`[] | 抓帧 |
| `status` | `WorkerStatus`：`{}` | 索取最近状态 |
| `stop` | `WorkerStop`：`reason`? | 停止会话页面 |
| `shutdown` | `WorkerShutdown`：`{}` | 请求工作进程退出 |

### 11.2 事件

| `event` | 载荷 | 含义 |
| --- | --- | --- |
| `ready` | `ReadyEvent`：`pid`、`browser_id`、`page_id`、`webgl_context_id`、`load_count`、`phase` | 进程 / 页面 / 上下文就绪，身份可核查 |
| `progress` | `ProgressEvent`：`phase`、`message`?、`percent`?（0–100） | 加载进度 |
| `state` | `StateEvent`：`snapshot` | 最近状态快照；`snapshot.project.project_version` 回填当前工程版本 |
| `capture_done` | `CaptureDoneEvent`：`png_path`、`metadata` | 图片与元数据落盘完成；`metadata.project_version` 与 `target_object_ids` 随帧记录 |
| `motion_done` | `MotionDoneEvent`：`status`、`ticks`、`contact_steps`、`all_finite`、`finished_at` | 运动任务完成与物理统计 |
| `fault` | `FaultEvent`：`code`、`message`、`diagnostic_path`?、`fatal` | 故障；`fatal` 时代次将在重开后递增，旧结果不得混入 |

协议走 stdout，诊断走 stderr；游戏、Vite、浏览器日志不得污染协议流。

## 12. 幂等与重试

1. **请求指纹**：对规范化后的（`request_id`、`method`、`session_id`、`params`）
   取 SHA-256 十六进制（Rust：`fingerprint()`）。
2. **同 ID 同内容**：指纹一致 → 视为同一请求，服务端回放已留存结果，不重复执行副作用。
3. **同 ID 不同内容**：方法 / 会话 / 参数任一不同 → 拒绝，返回 `request_conflict`。
4. **响应丢失**：先用原请求 ID / 任务号调用 `result` 查已存结果；
   跳跃、换装等**有副作用操作禁止盲目重发**。
5. **可重试错误**：`busy`、`queue_full`、`daemon_unavailable`、`timeout` 默认
   `retryable = true`；其余错误需先消除原因（补确认、补资源、改参数）再用新请求 ID 发起。
6. 指纹只用于同 ID 内容比对，不作为加密签名。

## 13. 版本兼容规则

- 主版本号升高意味着不兼容变更：旧客户端连接须收到 `protocol_version_mismatch`，
  details 列出 `supported_versions`。
- 向后兼容的扩展（新增可选字段、新增能力标识）不升高主版本号；未知可选字段由接收方忽略。
- 枚举新增取值只能追加，不能改写字面量；删除或改写字面量属于不兼容变更。
- 工作进程协议与控制通道协议同受 `PROTOCOL_VERSION` 约束；版本协商以 `hello` 为准。

### 13.1 本轮新增字段的兼容约定（v1）

- `project_version`（工程摘要、抓帧元数据）与 `target_object_ids`（capture 参数、
  抓帧元数据）为**可选新增字段**：旧 peer 省略时，新类型解析为 `None` / 空列表，
  不得报错；新 peer 输出缺省字段时按 `#[serde(default)]` 处理。
- M1 起后端在工程摘要与抓帧元数据中**必须回填** `project_version`；字段缺失仅用于
  兼容旧客户端 / 旧样例。
- 取值格式受校验：`pv1:<64 位小写十六进制>`、`obj:<namespace>:<id>`；非法格式在
  反序列化阶段拒绝。

### 13.2 协议类型边界

- 协议层**禁止**出现 `.op` 文档、Jian 类型、编辑器 UI / GUI 线程或界面控件类型；
  OP Studio / Jian 的文件格式、UI 类型与命令只允许出现在评估适配器内部，不进入
  本协议信封与 Rust 共享类型。
- `target_object_id` 仅是 Studio 自身不透明对象句柄；对象级读写、冲突检查属于
  M3 多 AI 编辑范畴，M1 不实现。

### 13.3 任务 #10 回放复用

Issue #10（OP Studio 模块独立使用实验）直接复用本批样例验证三类行为：
状态查询（`status` / `result` 样例）、重复请求去重（同 ID 同内容回放、
同 ID 不同内容 `request_conflict`）、断线后按原 `request_id` 查结果（`result`
按 `request_id` 查询样例 `requests/result-by-request-id.request.json`）。
实验不另立消息格式；未引入 OP 依赖前，05 / 06 沿用本协议。

## 14. 样例索引

| 目录 | 内容 |
| --- | --- |
| `samples/requests/` | 八个方法的请求样例（含带 `target_object_ids` 的 `capture-targets.request.json`、按原请求 ID 查询的 `result-by-request-id.request.json`） |
| `samples/responses/` | 成功响应样例（hello / open / status 加载中 / status 运行中 / motion / capture / stop / result / subscribe） |
| `samples/responses/errors/` | 版本不匹配、参数错误、request_conflict、consent_required、missing_assets、session_not_found、busy、webgl_context_lost |
| `samples/state/` | 加载中与运行中独立快照 |
| `samples/subscription/` | state / frame / fault 订阅事件 |
| `samples/worker/` | 六条命令与六条事件 |

集成测试：`crates/studio-protocol/tests/contracts.rs`，遍历上述样例验证
解析、往返、版本 / 参数拒绝、冲突与幂等、枚举字面量稳定，以及工程版本 /
对象 ID 的校验、新旧字段兼容解析与往返。

## 15. 给后续任务的交接要点

- **03 资源**：工程摘要 `project_version` 由工程包字节摘要生成；资源复用 / 变更
  判定可与 `sha256` 同源对照。
- **04 无头运行**：worker `state` 事件须经 `snapshot.project.project_version`
  回填当前工程版本；`capture_done` 元数据随帧携带 `project_version` 与
  `target_object_ids`；`capture` 命令透传 `target_object_ids`，M1 不做对象过滤。
- **05 host**：生成并留存 `project_version`；快照 / 抓帧结果据此定位确定工程版本；
  按 `fingerprint` / `classify` 实现同 ID 回放与 `request_conflict`。
- **06 CLI**：透传 `target_object_ids`（可选）；展示抓帧元数据中的工程版本；
  断线后按原 `request_id` 调 `result`，不盲目重发副作用命令。
