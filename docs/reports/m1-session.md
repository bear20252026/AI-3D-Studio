# M1-07 双终端验收报告（真机部分执行；A1 部分通过，A2/A4 未通过）

日期：2026-12-21（UTC）。分支：`m1/07-session`。对应 [Issue #7](https://github.com/bear20252026/AI-3D-Studio/issues/7)。

**结论先行：Windows 真机（BEAR）上真实原版 Humanoit 路径首次运行到 `running`，验证了真实资产 + Edge + WebGL + ThreadFit 布料子进程 + `load_count=1` 可启动；但抓图超时/渲染异常导致 A1 双终端抓图、A2 运动与物理、A4 对照及 3 次冷启动 + 10 次热抓图均未通过。本报告不构成 A1/A2/A4 验收通过，M1-08/M1-09 不能据此宣告通过。**

## 1. 要求回顾（Issue #7）
两独立终端访问同一常驻会话：工程只载入一次（`load_count=1`）、同页面 / WebGL / 布料身份；终端 B 提交走跑跳后退出，终端 C 接入时角色仍在运动；位移 / 高度 / 布料 ticks / 接触 steps 为有限值；同相机静止与动作后两张可解码新 PNG、背面视角；按 02 基线与原版图复核；同机 3 次冷启动 + 10 次热抓图；原工程字节未改；显式 stop 无残留；全程真实原版 worker + 有效资源确认。

## 2. 资源确认记录（来源：用户书面授权，非 TTY 交互）
- 用户于 2026-12-21 在本对话中三次书面确认 `epic-metahuman`、`sora-05-face`、`shadow-blonde-hair` 三项资源已提前签署授权。执行者据此在 BEAR 的 `C:\Users\17296\AppData\Roaming\AI-3D-Studio\consents.json` 写入 3 条 `accepted` 记录（UTF-8 无 BOM，version 1），`recorded_by` 如实写 `user written authorization via chat 2026-12-21`；**不是** `studio-asset-consent` 的 TTY 人工交互记录，也不冒充 TTY 记录。
- `terms_digest` 取 `notices/` 对应条款文件 SHA-256：`Unreal-Engine.txt` = `472b28a4d80838a14012ca470d49988fb6e133df8c021296b4a0aabf634f9d58`，`Humanoit-Content.md` = `e79c7b572edb97722a2e9f40ec567da597c8db0cefee86b2cfab8a48065496a8`；`epic-metahuman` 的 `resource_version` 为 `UE 5.9 / revision 6f69c11`，其余两项 `v1`；`user=17296`，`decided_at=2026-12-21T10:00:00Z`。
- 首次写入带 BOM 导致 serde 解析失败，改为无 BOM 后 `open` 通过确认门并真正进入 `checking_assets` → `running`。

## 3. BEAR 真机环境与真实运行记录
- 环境：BEAR（`client:582478:234622567611145`），Windows；git 2.55、cargo 1.97.1、node v22.23.2、npm 10.9.8、Python 3.13.16 + numpy 2.5.5。真实 Humanoit 安装树 `C:\Users\17296\Humanoit\{Caches,Companion,PrivateAssets,Projects,Runtimes}` 存在（Projects 为空）。Edge 被 worker 以 `channel msedge` 启动。
- 仓库：BEAR 上 `git clone --depth 1 https://github.com/bear20252026/AI-3D-Studio.git C:\Users\17296\studio-bear`（main `295418f` 快照），`git submodule update --init --recursive` 成功（`humanoit`@`29ef3b4d429ff6211194d36fe369158e784d0e1c`、`vendor/ThreadFit`@`86bfe66fdc68c14f5b1c242f3240ece11d40c523`）；`humanoit` 内 `npm ci` 成功（132 packages）。
- 构建：直接用 cargo 报 `linker link.exe not found`；在 `VsDevCmd.bat -arch=amd64` 环境下 `cargo build -p studio-host` 成功（`D:\cargo-target\ai3d-studio-bear\debug\studio-host.exe`，5,015,040 B）。`cargo build -p studio-cli` 在 Windows 编译失败（E0432/E0599 等，未修），因此控制面请求用 PowerShell `NamedPipeClientStream` 直接发 NDJSON（脚本 `C:\Users\17296\studio-bear-runtime\send2.ps1`）。
- 真实原版运行：`HUMANOIT_BROWSER=msedge studio-host.exe --instance m107 --runtime-dir C:\Users\17296\studio-bear-runtime --run-root C:\Users\17296\studio-bear-runs --queue-capacity 8`，端点 `\\.\pipe\ai3d-studio-17296-m107`。`open` 请求 `req-bear-open-4`（session `s1`）最终成功进入 `running`（generation=2，task-2）：
  - 快照（`req-bear-status-11`）：`phase:"running"`、`ready_at/collected_at/latest_valid_frame_at=2026-12-21T12:58:38Z`、`stale:false`；`worker:{pid:11992,browser_id:"browser-4cb99d13b6ac",page_id:"page-2a5d63004a3c",webgl_context_id:"gl-ctx-ec4bfd017cc5",load_count:1,active_cloth_connections:1,cloth_process_ids:["cloth-2960"]}`；进程表实际存在 `node 11992`、Edge 多进程、`python 2960`（ThreadFit 布料子进程）；worker stderr 有 `cloth 子进程已启动: cloth-2960 pid=2960` 与 `ThreadFit live [...]`。
  - 快照同时显示 `cloth:{all_finite:false,contact_steps:20,ticks:12}`、`position:{x:0,y:0,z:0,height:0}`、`action:{name:"idle",frame:96}`；即已运行但布料有限值标志为 false、位置为零，真实运动/物理正确性**未证明**。
- `open` 前需要 BEAR clone 本地的 Windows 工作补丁（**仅本地修改，尚未提交任何分支**）：`workers/humanoit/worker.mjs` 用 `pathToFileURL(process.argv[1]).href === import.meta.url` 修 `isMain`（原 `new URL(process.argv[1],'file://')` 在 Windows 报 `ERR_INVALID_URL_SCHEME`）；`workers/humanoit/browser-runtime.mjs` 三处动态 `import(path.join(...))` 改为 `import(pathToFileURL(...).href)`（原报 `ERR_UNSUPPORTED_ESM_URL_SCHEME protocol 'c:'`）。另 `vendor/ThreadFit` 用 `build-accelerated.cmd` 生成 `Accelerated.dll`（501,248 B）与 `Priority.dll`（150,528 B）。
- **真实缺陷观察**：Vite 启动日志（`Failed to run dependency scan...` 等）写到 worker stdout，被 host 当协议事件解析失败记入 `worker-stderr`（虽非致命，但污染协议流）；`started_at` / `submitted_at` / `stopped_at` 等时间戳在 BEAR 输出为 `1970-01-01T00:00:00Z`；`cargo build -p studio-cli` Windows 编译失败。

### 3.1 A1 相关（未通过）
- 在 generation=2 与重新 `open` 的 generation=3 均进入 `running` 且 `worker.load_count=1`、有真实 `cloth_process_ids` 与 `page_id`/`webgl_context_id`，单代内身份自洽。generation=3 的 `open`（`req-bear-open-5`）于 `2026-12-21T13:02:23Z` 达到 `running`，worker pid=41616、`cloth-9576`、`load_count=1`。
- **未完成**：没有第二个独立终端并发接入并同时抓图的证据；`capture` 全部失败（见 3.2），因此 A1 要求的“两个不同请求都返回可解码的新 PNG，身份一致且第二次无整套初始化”**未通过**。两次 `open` 是两次不同代次（generation 2、3），不能作为“同会话热复用两次抓图”的替代证据。

### 3.2 A2 相关（未通过）
- 发送 `motion`（`req-bear-motion-1`：walk 1200 / run 1800 / jump 600 / land 800，blend 200/200/150/200，seed 17，view side）返回 `ok:true, status:"queued", task_id:"task-3"`；8 秒后 `result`（新请求 ID）对 `task-3` 返回 `status:"failed"`、`error.code:"worker_failed"`，错误文本 `page.evaluate: TypeError: Cannot read properties of undefined (reading 'parent') at WebGLRenderer.render ...`，诊断 `worker-failed-001.json` 栈指向 `BrowserRuntime.capture`。
- `capture front`（`req-bear-capture-front-1`，960×600）等待 30,011 ms 返回 `error.code:"timeout", message:"抓帧等待工作进程超时"`；随后 generation 3 重新 `open` 进入 `running` 后直接发 `capture front`（`req-bear-capture-front-2`），再次 30,013 ms 超时，`result` 对 `task-6` 返回 `status:"failed"`、`error.code:"timeout"`、`message:"抓帧等待超时"`，status 变为 `phase:"fault"`。
- 因此没有可解码的新 PNG、没有腾空帧/落地记录、没有背面视角；`position` 始终全 0、`all_finite:false`，不满足 A2 的位移/高度/布料 ticks/接触 steps 增加且有限的要求。**A2 未通过。**

### 3.3 A4 相关（未通过）
- 无可用正/背两张新 PNG，无法与 02 基线和原版图做同相机、同姿态、同分辨率对照；未生成差异图。**A4 未通过。**

### 3.4 冷启动 / 热抓图 / 原工程 / stop
- 3 次冷启动：实际完成 **2 次**达到 `running`（generation 2 与 generation 3），第 3 次未做；每次就绪耗时约 2 分钟量级（首次含浏览器/Vite/着色器初始化）。未完成 3 次冷启动记录。
- 10 次同会话热抓图：**0/10**（capture 均 timeout / worker fault）。
- 原工程字节：运行前后 `output/Lilia-Contact.humanoit` SHA-256 均为 `4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a`（8,000,605 B），**一致**。
- 显式 stop：`req-bear-stop-1` 返回 `ok:true,{session_id:"s1",generation:3,stopped:true}`；随后 `status` 返回 `session_not_found`；`Get-CimInstance Win32_Process` 中无 `studio-bear`/`cloth-` worker 子进程，先前的 `node 41616`、`python 9576` 已退出；`studio-host.exe` 常驻进程（PID 43472）按设计保留。残留端口/GPU 占用未单独测量。

## 4. 阻塞/失败原因（如实）
1. **抓图通路失败**：真实 `capture` 在 BEAR 即超时且 worker 进入 fault；motion 期间/之后报 `WebGLRenderer.render` 的 `parent` undefined 错误。未定位到根因（可能涉及 worker 的抓帧/动作驱动实现、页面状态或 Windows 路径/事件协议）；这属于真实缺陷，不是环境缺失。
2. **CLI 不可用**：Windows 上 `studio-cli` 编译失败，控制面用命名管道原始 NDJSON 代替；未验证 CLI 端到端。
3. **真实 worker Windows 补丁未入库**：`worker.mjs`/`browser-runtime.mjs` 的 Windows 路径兼容修复目前只在 BEAR clone 本地，需回仓库修复并测试；Vite stdout 污染协议流、时间戳 1970 也需修。
4. **资源确认记录**：`consents.json` 是按用户 2026-12-21 书面授权写入，`recorded_by` 如实标注来源，不是本机 TTY 人工交互记录。

## 5. 历史：本机（Linux 云主机）阻塞与复现步骤
- 本机缺 Humanoit/Epic 真实资产、无硬件 GPU、无原版可运行环境；`tests/worker/run-real.mjs` 为 blocked（退出码 2）。`python3 scripts/verify.py` PASS（371 records，Lilia 24 layers，5 嵌入参考）。
- 复现步骤（Windows 真机）：
  1. 克隆仓库并检出 `m1/07-session`（或 main）；安装 submodule + `npm ci`；在 VsDevCmd 环境构建 `studio-host`（并修复本报告 §3 的 Windows worker 路径问题）。
  2. 按 §2 准备 `consents.json`（真实人工确认应用 `studio-asset-consent`，或如本次按用户书面授权记录并注明）。
  3. `HUMANOIT_BROWSER=msedge cargo run -p studio-host -- --instance m107`，读取 `<runtime>/m107.json` endpoint。
  4. 终端 B：`open --session s1 --project <output/Lilia-Contact.humanoit>` → `motion`（走跑跳序列）→ 退出。
  5. 终端 C：`status` 核对 generation/worker 身份/`load_count=1`；`result` 查 ticks/contact_steps/all_finite；`capture` 正/背视角各取 PNG 并解码核对。
  6. 前后 SHA-256；重复 3 次冷启动与 10 次热抓图；`stop` 后核对子进程/端口/GPU 无残留；按 `tests/baseline` 生成差异图。

## 6. 状态
**M1-07 真机部分执行：真实运行链打通（A1 身份/load_count 初步），A2/A4/双终端/3 冷启/10 热抓图未通过；不能合入为准通过。** BEAR 修复与真实缺陷需后续提交；M1-08 按 M1-11 结论以 egui/eframe 基线推进（不依赖 07 通过，可在 Linux 构建/测试，只订阅既有会话）；M1-09 仅做不依赖真机通过的预检。
---

## 7. 2026-12-21 修复后复测（BEAR m108，提交 60f43c0 / 0a0544e）

### 7.1 入库修复
- Windows worker 路径：`worker.mjs` isMain 与 `browser-runtime.mjs` 3 处动态 import 使用 `pathToFileURL`；Vite 使用 `customLogger` 全部导向 stderr，并在 main 把 `console.log/info/debug` 重定向到 stderr；Windows `studio-cli` 使用 `ClientOptions::new().open()` + `cfg(unix)` UnixStream 导入，**Windows 编译通过**。
- 时间戳：`host/time.rs` 改用纯 Rust UTC 转换；BEAR `m108.json started_at="2026-12-21T15:36:17Z"`，不再 1970。
- 配对：`capture_done`/`motion_done` 增加 `command_seq`（原命令 seq）；host 优先按 `command_seq` 配对并保留事件 seq 单调递增；motion 完成后及动作进度中回填 state 快照。
- 抓帧：改为原版 `stage.render({studioOnly:true})`（不再把 `{studioOnly:true}` 传给 `renderer.render`），相机取 `stage.camera`，`render_backend` 规范化为 `webgl`；`side` 使用水平侧向相机；metadata 宽高记录实际画布尺寸。
- 有限值：`state.mjs` 对 `Float32Array` 网格逐元素检查，修复 `all_finite:false`。
- 故障快速失败：worker fault 立即失败等待中的 capture（不再等 30 秒超时），任务台账记录 worker_failed。
- 测试：`cargo test --workspace -- --test-threads=1` 全绿（新增 capture_fault 快速失败用例、command_seq 断言、时间戳单测）；`node --test tests/worker/protocol.test.mjs` 11/11；`python3 scripts/verify.py` PASS。

### 7.2 BEAR 复测实测（m108，session s1）
- 3 次冷启动到 `running`：15:38:38Z（真实 `all_finite:true, ticks:12, contact_steps:7`，load_count=1）、15:41:20Z、15:45:05Z（worker pid 10696, browser-d50a8b7b26c0, page-1b70c2709651, gl-ctx-d66a8e943e52, load_count=1, cloth-22752）。每次首次就绪约 120s。
- A1 抓图：独立 CLI 进程同会话顺序抓取 front/back 均成功：front 535ms / 1770×1340 / 949 KB / sha256 `aa168f5272f1a0adbcc459a8c9cdfc5861e917ed54edcd933c9d35fec54623f1`；back 386ms / 1770×1340 / 905 KB / sha256 `b198fdb14654f6393ffeb4b87875dd04508d752be79ac2fbbff0a4f76fc48ff1`；两者 System.Drawing 解码成功，相机 view 分别为 front / back，project_version 一致且 load_count 仍 1。
- 10 次同会话热抓图全部 succeeded，耗时 ms：635,454,407,361,384,365,413,398,404,389；结束 status gen=1 load_count=1 phase=running。
- A2 motion（req-b108-motion-1，task-19，walk/run/jump/land，seed 17，view side）：15:45:54 → 15:46:05（约 11s）succeeded；result `ticks:3417, contact_steps:355, all_finite:true`；采样峰值高度 0.72558 m，动作观察到 idle/walk/run/land（轮询未捕获 jump 标签）；落地后 position x=-0.38159, y=0, z=-13.62466, height=0.0；cloth ticks 由 12 → 3417、contact 7 → 355 且全有限。
- 动作后再次抓 front/back 成功（sha256 `9e9cf29f...` / `ca924315...`）。
- 原工程 SHA-256 运行前后均为 `4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a`。
- 仍未完成：A4 与 02 基线图像差异对照（未做图像 diff）；专门腾空帧 PNG 未在 motion 内抓取（仅轮询高度峰值）；两个独立终端**同时并发**抓图未做并行脚本；最终 stop 后端口/GPU 残留未单独复测（上一次 stop 返回 stopped=true）。

### 7.3 仍存在/新观察
- BEAR 上 `studio-viewer` 首次运行可连接真实 m108 会话并读取 `latest` 快照（metrics：connect_ms=4.47、last_state.phase=Running、load_count=1），但首轮 5 秒窗口内无新帧事件（frames_shown=0）；Windows 关闭时曾因阻塞读线程 join 挂起，已在 main 修复为 Windows 分离读线程（见 M1-08 报告），完整关窗/重连/帧显示指标复测未完成。
