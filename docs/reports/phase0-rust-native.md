# Phase 0「Stabilize & Refactor」与跨平台基础设施报告

- 分支：`rust-native/phase0`（独立 worktree，基线 `7fdc1ef`；未 push main）
- 日期：2026-12-23
- 验证环境：Linux 云主机（rustc 1.100.1 / cargo 1.100.1，`CARGO_BUILD_JOBS=1`，串行测试）
- 证据等级口径：
  - **代码实现**：改动已落地到源码；
  - **本地 Linux 测试通过**：在上述环境编译并跑过对应测试；
  - **Windows 未验证**：`#[cfg(windows)]` 门控代码未在 Windows 工具链编译 / 运行；
  - **macOS 未验证**：未在 macOS 工具链编译 / 运行。

## 一、逐项改动（对应 Issue #13）

### 1. Windows CI 编译门控与三平台矩阵

- **代码实现**：`tests/host/host.rs` 中两处使用 `tokio::net::UnixStream` 的测试
  （`socket_hello_discovery_file_and_double_start_lock`、
  `malformed_and_oversize_lines_do_not_crash_service`）加 `#[cfg(unix)]` 门控；
  全仓测试扫描确认 Unix 网络引用仅剩这两处与 `tests/viewer/viewer.rs`（后者已门控）。
- **代码实现**：`.github/workflows/ci.yml` 重写为 `ubuntu-latest / windows-latest /
  macos-latest` 三平台矩阵，三平台均跑 `cargo fmt --check --all`、
  `cargo clippy --workspace --exclude studio-viewer --all-targets -- -D warnings` 与
  viewer 单独 clippy、workspace 测试（排除 viewer）与 viewer 串行测试；
  `studio-viewer` 始终单独串行（`CARGO_BUILD_JOBS=1`）。非 Rust 校验（`verify.py`、
  Python SDK、worker 协议、release bench 冒烟）留在 `linux-extra` 任务。
- **证据等级**：代码实现；**Windows / macOS 未验证**——workflow 未在真机矩阵实际运行。

### 2. 拆分 `studio-host` 巨型服务文件、去除锁 panic

- **代码实现**：原 `crates/studio-host/src/host/server.rs`（1323 行）删除，拆为：
  | 新模块 | 行数 | 职责 |
  | --- | --- | --- |
  | `state.rs` | 44 | `ServiceInner` 状态结构与 `Service` 别名，字段 `pub(crate)` |
  | `rpc.rs` | 493 | 请求分发与各方法 RPC 实现 |
  | `lifecycle.rs` | 480 | 构造 / 打开 / 拆除会话、检查点与恢复 |
  | `events.rs` | 168 | worker 事件循环：状态缓存、订阅推送、台账回填 |
  | `bootstrap.rs` | 163 | 启动 / 监听 / 连接处理器 / 退出清理 / `RunError` |
  指标汇总实现从 `rpc.rs` 移入 `metrics.rs` 的 `collect_metrics`，使 `rpc.rs`
  落在 500 行软上限内。
- **代码实现**：`session.rs`、`subscriptions.rs`、`metrics.rs`、`assets/provision.rs`
  及 `ServiceInner` 字段的 `std::sync::Mutex` 全部替换为 `parking_lot::Mutex`（非中毒锁），
  移除所有 `.lock().unwrap()`；tokio `RwLock` 异步用法保持不变。`grep` 确认 host `src`
  已无 `lock().unwrap()`。
- **代码实现**：拆分未改变协议、路由、方法签名与对外行为；`bootstrap` 仍 re-export
  `run` / `RunError`，`config` 与 `Service` / `ServiceInner` 导出保持兼容。
- **证据等级**：**本地 Linux 测试通过**——host lib 4、assets 13、host 集成 24 全绿。
- **遗留**：`assets/check.rs:152` 一处存量 `resources_dir.clone().unwrap()` 不在本次
  改动范围，未处理；`studio-script` 内存量 std Mutex 锁路径未改（见未完成项）。

### 3. Viewer 客户端可取消 / 超时读取、泄漏测试与 `ViewerError` 清理

- **代码实现**：`crates/studio-viewer/src/client.rs` 重写。连接、握手与后台读取全部
  发生在读线程自己的 tokio 当前线程运行时内（避免 IO 句柄跨运行时迁移导致注册被注销）；
  握手结果经 mpsc 通道回传调用方；握手与后台读共用同一个持久 `BufReader`（避免握手临时
  缓冲预取字节被丢弃）。读循环每 300ms `timeout` 轮询 `stop` 标志，超时边界丢弃挂起的
  异步读以实现取消；`disconnect()` 置位 `stop` 后 `join` 读线程，不再 `drop(JoinHandle)`
  分离线程。
- **代码实现**：`ViewerError` 改为单一 thiserror derive（`#[error("{0}")]`），删除与
  derive 冲突 / 冗余的手写 `Display`。
- **代码实现**：`tests/viewer/viewer.rs` 新增 Linux 泄漏测试
  `ten_reconnects_do_not_leak_reader_threads`：同进程 10 次连接 / 断开，按
  `/proc/self/task` 计数，断言 after ≤ baseline + 2；Windows 分支为 Toolhelp32 占位
  计数（`live_thread_count`），未编译验证。
- **证据等级**：**本地 Linux 测试通过**——viewer 5 个测试全绿（含泄漏测试）。
- **限制**：Windows 命名管道的 overlapped / `CancelSynchronousIo` 未在本机实现；当前
  取消依赖 tokio 超时边界丢弃挂起读，Windows 真机行为未验证。
- **代码实现**：`model.rs` 邮箱锁由 std Mutex 换为 `parking_lot::Mutex`，去除锁
  unwrap。

### 4. CLI 错误码双引号修复

- **代码实现**：`studio-protocol/src/enums.rs` 的 `ErrorCode` 增加
  `as_str() -> &'static str`（16 个变体逐字对齐 Serde snake_case 字面量）与
  `Display` impl；`studio-cli/src/client.rs` 两处（`recover_lost_write`、
  `from_response`）原先 `serde_json::to_string(&body.code)` 再 `trim_matches('"')`，
  改为直接 `body.code.as_str()`。
- **代码实现**：新增单测 `error_code_in_envelope_is_quoteless_literal`（client.rs）与
  `error_code_as_str_matches_serde_and_has_no_quotes`（enums.rs），断言无引号且与
  序列化字面量一致。
- **证据等级**：**本地 Linux 测试通过**——protocol lib 17 + contracts 18、cli 12 全绿。

### 5. `studio-platform`：进程指标 / CJK 字体发现 / 沙箱后端抽象

- **代码实现**：新增 `crates/studio-platform`：
  - `process.rs`：`ProcessMetrics{pid, rss_bytes, virtual_bytes, threads, source}`；
    Linux 走 `/proc/self/statm` + `/proc/self/status`（source `procfs`）；Windows 走
    `GetProcessMemoryInfo` + Toolhelp32 线程快照（source `win32`，失败 `fallback-win32`）；
    macOS 与其他平台给明确回退值并标注 `fallback-mach` / `fallback-unsupported`，
    回退 0 但 `source` 不静默。
  - `fonts.rs`：`find_cjk_font()` 按平台候选——Linux Noto / Droid / WQY / Kaiti；
    macOS PingFang / Hiragino / STHeiti / Arial Unicode；Windows `msyh.ttc` /
    `msyhbd.ttc` / `simhei.ttf` / `simsun.ttc`（恢复微软雅黑候选）。
  - `sandbox.rs`：`SandboxKind` 枚举、`SandboxBackend` trait、`default_backend()`
    及 Linux bwrap / unshare / rlimit、Windows Job Object、Unsupported 后端描述。
- **代码实现**：viewer `install_cjk_font` 改用 `studio_platform::find_cjk_font()`；
  host `metrics.rs` 进程指标委托 `studio_platform::current_process_metrics()`，不再静默
  上报 0。
- **证据等级**：Linux 路径 **本地 Linux 测试通过**（platform 2 个自测）；**Windows
  win32 API 代码、macOS 回退路径未在对应真机验证**。

### 6. Windows 脚本沙箱 Job Object 方案

- **代码实现**：`studio-script` 新增依赖 `studio-platform`；`src/sandbox.rs` 桥接
  平台默认后端名称；`src/windows_job.rs`（`#[cfg(windows)]`）记录 Job Object 方案：
  `CreateJobObjectW` → `SetInformationJobObject` 设进程内存 / CPU 时间上限与
  `KILL_ON_JOB_CLOSE` → `AssignProcessToJobObject`；明确标注真实 `windows-sys` 绑定
  待 Windows 真机验证，当前不发起未经验证的系统调用。`PolicySummary.mechanism` 在
  Windows 下取 `sandbox::backend_name()`（`windows-job-object`）；Linux bwrap /
  unshare / rlimit 探针逻辑未改。
- **证据等级**：代码实现 / 方案占位；**Windows 未验证**。

### 7. 文档与协作规则

- **代码实现**：根 `Cargo.toml` 注释重写并加入 `studio-platform` 成员；新增
  `AGENTS.md`：严格 crate DAG（`studio-protocol → studio-scene →
  (studio-render, studio-physics) → (studio-host, studio-viewer)`）、500 行软上限、
  生产代码零 unwrap / panic、PR CI 绿、Linux / Windows / macOS 规则、GPL 受限来源
  只能放独立目录的许可边界。
- **限制（如实说明）**：`README.md` 被 `SHA256SUMS.txt` 校验锁定（见 `verify.py`
  第 23–28 行）。本阶段为保持 `python3 scripts/verify.py` PASS 且不改动
  `SHA256SUMS.txt`，未修改 `README.md`；新架构 / crate / 命令说明落在 `AGENTS.md`
  与本报告。解除锁定后再回写 README。

## 二、实测命令与数字（Linux 云主机，串行）

| 命令 | 结果 |
| --- | --- |
| `python3 scripts/verify.py` | **PASS**（371 records, 0 mismatches；Lilia 24 layers / 5 refs） |
| `cargo test --workspace --exclude studio-viewer -- --test-threads=1` | **135 passed, 0 failed**（非零用例合计，见下） |
| `cargo test -p studio-viewer --test viewer -- --test-threads=1` | **5 passed, 0 failed**（3.56s，含 10× 重连线程泄漏测试） |

排除 viewer 的非零用例分布：

| crate / 测试目标 | 通过 |
| --- | --- |
| studio-characters lib | 4 |
| studio-cli lib | 12 |
| studio-commands lib / mcp | 6 / 2 |
| studio-creators lib | 4 |
| studio-geometry lib | 3 |
| studio-host lib | 4 |
| studio-host assets 集成 | 13 |
| studio-host 集成 | 24 |
| studio-platform lib | 2 |
| studio-project lib | 2 |
| studio-protocol lib | 17 |
| studio-protocol contracts | 18 |
| studio-revisions lib | 3 |
| studio-script lib | 5 |
| studio-transport lib | 2 |
| studio-validation lib | 14 |

## 三、未完成项与限制（不虚报）

1. **Windows / macOS 未真机验证**：platform 的 win32 指标、脚本 Job Object 绑定、
   viewer 命名管道取消路径均为 `cfg` 门控实现或占位，未在对应工具链编译；CI 三平台
   矩阵未实际运行。macOS 进程指标当前走 `fallback-mach` 回退（0 值 + 来源标注）。
2. **全仓 clippy `-D warnings` 存在存量告警**：`studio-protocol`（result-large-err、
   needless-borrow）、`studio-validation`（neg-cmp、chunks-exact、useless-conversion、
   doc-lazy、manual-range-contains 等）等未改动 crate 在基线即有告警；本阶段仅对
   `studio-geometry`、`studio-revisions` 加了最小 `#[allow]` 解除阻塞，未大规模清理
   无关代码。改动 crate 的新代码未引入新的 clippy 告警。
3. **`cargo fmt --check --all` 未全仓本地通过**：仓库存在存量格式化债务；按任务约束
   未对无关文件跑 `cargo fmt`，仅保证改动文件可编译、测试通过；全仓格式化留待主分支
   统一处理。
4. **存量 panic / unwrap 未清零**：`studio-host/assets/check.rs:152`、`studio-cli`
   部分生产路径、`studio-script` 锁路径等存量 unwrap / expect 未在本阶段处理。
5. **M1 集成验收未覆盖**：双终端同会话验收（#7）、观察窗口真实窗口与重连不新增进程
   （#8）、M1 总验收（#9）、OP Studio / Jian 评估（#10、#11）不在 Phase 0 范围，
   见下节核对清单。

## 四、旧 M1 #1–#11 Issue 如实核对清单

> 仅核对现状，**未关闭任何 issue**；状态分为：已落地 / 部分落地（本阶段增强）/
> 未触及。建议动作列为本阶段建议，不代表已完成。

| Issue | 标题（依 `docs/TASKS.md`） | 现状 | 证据等级 / 建议动作 |
| --- | --- | --- | --- |
| #1 | M1-01 协议 | 已落地：`studio-protocol` 类型 / Serde / 校验 / 错误码；本阶段补 `ErrorCode` 稳定字符串与单测。 | 本地 Linux 测试通过；后续随协议演进维护样例。 |
| #2 | M1-02 原型基线 | 已落地（存量）：`tests/baseline/` 只读基准；本阶段未改动。 | 基线存在；真实基准复测待后续里程碑。 |
| #3 | M1-03 本机资源 | 部分落地：`studio-host/src/assets/` 资源确认 / 缓存，assets 测试 13 通过；本阶段仅调整锁实现。 | 本地 Linux 测试通过；缺失 / 拒绝可诊断性需真机复核。 |
| #4 | M1-04 无头运行 | 部分落地：`workers/humanoit/` 与 worker 协议测试存在；真实浏览器 / ThreadFit 常驻与无头出图验收未在本阶段验证。 | 代码实现；无头出图端到端待后续验收。 |
| #5 | M1-05 Rust 后台 | 部分落地：`studio-host` 常驻服务（会话 / 台账 / 订阅 / 检查点），host 集成 24 通过；本阶段完成拆分与锁去 panic。 | 本地 Linux 测试通过；并发只加载一次、断开不关场景的长稳验收待 #7/#9。 |
| #6 | M1-06 Rust CLI | 部分落地：`studio-cli` 命令 / 超时 / 安全重试，cli 12 通过；本阶段修复错误码双引号。 | 本地 Linux 测试通过；五命令完整验收待集成。 |
| #7 | M1-07 双终端验收 | 未完成：无 `tests/session/` 目录；两个独立 CLI 进程复用同一页面 / WebGL / ThreadFit 的场景未在本阶段运行。 | 未触及；建议按 M1-07 补集成测试与进程复用证据。 |
| #8 | M1-08 观察窗口 | 部分落地：`studio-viewer` 只读订阅；本阶段重写可取消读线程并补 10× 重连泄漏测试（Linux 线程数不增长）。 | 本地 Linux 测试通过；真实窗口、重连不新增进程 / 资源待后续。 |
| #9 | M1-09 M1 总验收 | 未完成：无 `tests/reliability/`；A1–A6、另一人物、故障、3 次重连、30 分钟运行未测。 | 未触及；属总验收里程碑，不在 Phase 0。 |
| #10 | M1-10 OP Studio 解耦 | 未触及：`experiments/op-reuse/` 评估目录存在，本阶段未改动。 | 待按评估报告结论决定复用 / 解耦。 |
| #11 | M1-11 Jian 与 egui 对比 | 未触及：`experiments/viewer-lab/` 评估目录存在，本阶段未改动。 | 待选型报告；当前 viewer 基线为 egui/eframe。 |

## 五、受保护内容核对

- 未修改 `SHA256SUMS.txt`、`docs/TASKS.md`、`output/Lilia-Contact.humanoit` 及子模块
  版本指针；`verify.py` 保持 PASS。
- 主工作区 `/home/user/Doubao/chats/38413064163954213/AI-3D-Studio` 未改动；所有改动
  仅在本 worktree `/home/user/Doubao/chats/38413064163954213/rust-native-wt/phase0`。
