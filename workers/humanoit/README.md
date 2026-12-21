# M1-04 · Humanoit 常驻无头工作进程

Issue #4 交付物。本目录实现 host（M1-05 Rust 后台）↔ Node 工作进程之间的
逐行 JSON 协议，持有一个无头原版页面、一个 WebGL 上下文和按设计的 ThreadFit
布料桥，保持场景常驻；显式 `stop` / `shutdown` 才回收资源。

## 1. 目录与模块

| 文件 | 职责 |
| --- | --- |
| `worker.mjs` | 进程编排层：stdin NDJSON 命令循环、stdout 事件、stderr 诊断、信号与异常处理、生命周期状态机 |
| `protocol.mjs` | 命令 / 事件信封校验与构造（对齐 `crates/studio-protocol/src/worker.rs`） |
| `state.mjs` | 页面原始状态 → 协议 `SessionSnapshot` 映射；页面侧采集脚本 |
| `actions.mjs` | 适配层输入控制：动作序列按键驱动、阶段状态 / 位移 / 峰值高度 / 腾空事件 / 物理增量 |
| `browser-runtime.mjs` | 真实引擎：Playwright + 原版 Vite + ThreadFit Python 子进程追踪与身份核查 |
| `diagnostics.mjs` | 诊断落盘与 stderr 日志器 |

## 2. 启动方式

工作进程由 host（M1-05）拉起，也可手动从命令行观察协议流：

```bash
node workers/humanoit/worker.mjs \
  --session-id demo \
  --generation 1 \
  --run-dir work/studio-runs/demo
```

- stdin：逐行 JSON 命令（NDJSON），一行一条。
- stdout：逐行 JSON 事件（NDJSON），协议消息专用。
- stderr：浏览器 / Vite / 引擎诊断日志，不进入协议流。

环境变量（与命令行参数等价，参数优先）：

| 变量 | 含义 | 默认 |
| --- | --- | --- |
| `HUMANOIT_SESSION_ID` | 会话 ID | `studio-session` |
| `HUMANOIT_GENERATION` | 会话代次（u32，从 1 起） | `1` |
| `HUMANOIT_RUN_DIR` | 运行目录（PNG / 元数据 / 诊断落盘处） | `work/studio-runs/<session>-<时间戳>` |
| `HUMANOIT_BROWSER` | 浏览器通道：`chrome` / `msedge` | `chrome` |
| `HUMANOIT_PACKAGES_ROOT` | Epic Companion 包目录 | `~/.humanoit/PrivateAssets/Companion/Packages`（原 `~/Humanoit/...` 约定见 `game/server.mjs`） |
| `HUMANOIT_EPIC_ROOT` | Epic 缓存目录 | `~/Humanoit/Caches/QA-29ef3b4d` |

## 3. 协议（与 `tests/contracts/PROTOCOL.md` §11 对齐）

### 3.1 命令信封（host → worker）

```json
{ "seq": 1, "command": "open", "payload": { "project_path": "output/Lilia-Contact.humanoit", "accepted_consents": [] } }
```

| `command` | payload |
| --- | --- |
| `open` | `{ project_path: string, accepted_consents?: string[] }` |
| `motion` | `{ sequence: MotionStep[], seed?: u64 }`，`MotionStep = { action, duration_ms, blend_ms? }` |
| `capture` | `{ view?, width?, height?, target_object_ids?: obj:<ns>:<id>[] }` |
| `status` | `{}` |
| `stop` | `{ reason? }` |
| `shutdown` | `{}` |

动作名：`idle / walk / run / jump / land / turn_left / turn_right`。

### 3.2 事件信封（worker → host）

```json
{ "seq": 2, "ts": "2026-12-21T13:01:55Z", "event": "ready", "payload": { "pid": 48213, "browser_id": "browser-1", "page_id": "page-7f3a", "webgl_context_id": "gl-ctx-2", "load_count": 1, "phase": "physics_ready" } }
```

| `event` | 载荷 |
| --- | --- |
| `ready` | `{ pid, browser_id, page_id, webgl_context_id, load_count, phase }` |
| `progress` | `{ phase, message?, percent? }` |
| `state` | `{ snapshot: SessionSnapshot }`；`snapshot.project` 摘要含 `path/name/bytes/sha256/project_version` |
| `capture_done` | `{ png_path, metadata: CaptureMetadata }`；元数据同批携带 `project_version`、`action_frame`、`camera`、`physics_sample_time`、`target_object_ids` |
| `motion_done` | `{ status, ticks, contact_steps, all_finite, finished_at }` |
| `fault` | `{ code, message, diagnostic_path?, fatal }` |

标识格式（与 `studio-protocol` `ids.rs` 对齐）：

- `project_version`：`pv1:<64 位小写十六进制 SHA-256>`，由工程字节内容摘要生成，与 `ProjectDigest.sha256` 同源；同一内容取值稳定，内容变化必然变化。
- `target_object_ids`：`obj:<namespace>:<id>` 数组，M1 仅透传记录，不实现对象级过滤 / 写入；缺省为空数组。

### 3.3 失败与拒绝语义

- 缺工程 / 读取失败 / 动漫脸失活 / 硬件 WebGL 不可用 / 上下文丢失：`fault` + 诊断落盘；**禁止**静默改用内置霜翎或降低画质。
- 同路径工程内容变更：`project_changed`；另一重型场景在跑：`busy`（切换协调待 M1-05）。
- 未知命令 / 参数错误：`invalid_argument` fault。
- 页面崩溃 / WebGL 丢失：`worker_failed` / `webgl_context_lost`，`fatal=true`。

## 4. 生命周期与热复用

- **一个**页面、**一个** WebGL 上下文、**一条**（按设计的）ThreadFit 桥；`load_count` 记录工程载入次数。
- 重复 `open` 同路径且内容一致：复用，不重载，`load_count` 保持 1。
- stdin EOF（控制连接断开）只断开控制通道，**不**关闭场景 / 浏览器 / 布料。
- `stop`：关闭本会话页面、浏览器、Vite 服务与全部布料 Python 子进程并等待退出，可核查无残留。
- `shutdown`：工作进程退出。
- 捕获 `SIGINT` / `SIGTERM`、子进程退出、未捕获异常并通过 `fault` 报告。

## 5. Windows 真机前置（M1-07/09 真实运行环境）

1. **Node 22+**：`node -v` ≥ 22。
2. **依赖安装**：在 `humanoit/` 子模块目录 `npm ci`（复用其锁文件）；本工作进程不新增第三方依赖，只引用 `humanoit/node_modules` 内的 `playwright-core` / `vite` / `ws`。
3. **Epic / 授权资产**：`C:\Users\<user>\Humanoit` 下 Companion 包与 Epic 缓存齐备；首次启动按原套件向导确认条款，AI 不代替用户接受授权。
4. **浏览器**：Chrome 或 Edge（`HUMANOIT_BROWSER=chrome|msedge`），开启硬件图形加速。
5. **ThreadFit 构建**：`vendor/ThreadFit` 原生库按原套件构建；Python 安装 `numpy`（`game/fabric.py` 依赖）。
6. **工程与配套数据**：`output/Lilia-Contact.humanoit`、`output/Contact/weights.bin`、`output/Contact/bindings.json` 在位。

## 6. 给 M1-05（host）的交接

- **拉起**：host 以子进程方式启动 `node workers/humanoit/worker.mjs --session-id <id> --generation <n> --run-dir <dir>`，绑定其 stdin/stdout/stderr。
- **消息流**：host 写命令到 worker stdin；worker 把事件写到 stdout；诊断在 stderr。两条流持续排空，互不混用。
- **停止 / 退出语义**：
  - 客户端 / 观察窗口断开 ≠ 停止会话：worker 保持常驻。
  - `stop`（带可选 `reason`）：回收本会话全部子进程与页面；host 等待退出后再清理会话记录。
  - `shutdown`：worker 进程退出；host 据此清理进程句柄。
- **身份核查**：`ready` / `state` 事件携带 `pid`、`browser_id`、`page_id`、`webgl_context_id`、`cloth_process_ids`、`load_count`、`active_cloth_connections`，供 A1 类验收核对复用关系。
- **故障**：`fault.code` 对应协议错误码；`fatal=true` 时代次在重开后递增，旧结果不得混入。
- **命令队列**：`status` 旁路队列立即响应最近快照；`open / motion / capture / stop / shutdown` 顺序执行。

## 7. 给 M1-07（双终端验收）的复跑命令

在 Windows 真机仓库根目录：

```powershell
# 协议桩测试（不依赖原版运行时，任何环境可跑）
node --test tests/worker/protocol.test.mjs

# 真实原版探测 / 采集（缺资产 / 无 GPU 时记录 blocked，不造数据）
node tests/worker/run-real.mjs --project output/Lilia-Contact.humanoit

# 手动驱动 worker（观察 NDJSON 流）
node workers/humanoit/worker.mjs --session-id demo --generation 1
```

验收核对点（A1/A2/A6）：两次抓图复用同一页面 / WebGL 上下文 / 布料进程，
`load_count=1`；走跑阶段水平位移增加，跳高后回落；布料 ticks 与接触 steps 递增，
所有数值有限；`stop` 后仅本会话子进程退出、端口释放、可重放。

## 8. 实测与未测清单（本次 Linux 云主机）

### 已实测（协议层，不依赖原版运行时）

- 全部 `.mjs` 通过 `node --check` 语法检查。
- `tests/worker/protocol.test.mjs` 11 项协议桩测试通过：NDJSON 双流、信封与样例对齐、
  错误命令、顺序与异步完成、motion 期间 status 响应、stop/shutdown 语义、EOF 不退出、
  工程版本 `project_version` 回填与 `pv1:` 格式、`target_object_ids` 透传与缺省空数组、
  抓帧元数据同批携带动作帧 / 相机 / 物理采样时间。

### 未测（真实原版运行，待 Windows 真机）

- 真实工程加载、动漫脸启用、硬件 WebGL 上下文创建与首次绘制。
- 真实走 / 跑 / 跳 / 落地位移、跳高、腾空帧与落地记录。
- 布料 ticks / 接触 steps 递增与全有限性核对。
- 多视角原尺寸无损 PNG 与配套 `CaptureMetadata` 落盘。
- 进程常驻：30 分钟内存趋势、重连不新增进程、stop 后无残留。

### 本机阻塞事实（见 `tests/worker/evidence/run-real.json`）

- `humanoit` 子模块未初始化，`humanoit/node_modules` 缺失（vite / ws / playwright-core 均不可解析）。
- 无硬件 GPU；`/usr/local/bin/chromium` 为软件渲染，原版 `game/load.mjs` 会拒绝 swiftshader。
- 以上环境不得用模拟 / 预录画面或历史输出冒充真实运行证据。
