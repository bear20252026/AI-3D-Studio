# M1-07 双终端验收报告（阻塞，未实测）

日期：2026-12-21。分支：`m1/07-session`。本报告只记录已执行的准备核对与阻塞，**不构成 A1/A2/A4 验收通过**。

## 要求回顾（Issue #7）
两独立终端访问同一常驻会话：工程只载入一次（load_count=1）、同页面 / WebGL / 布料身份；终端 B 提交走跑跳后退出，终端 C 接入时角色仍在运动；位移 / 高度 / 布料 ticks / 接触 steps 为有限值；同相机静止与动作后两张可解码新 PNG、背面视角；按 02 基线与原版图复核；同机 3 次冷启动 + 10 次热抓图；原工程字节未改；显式 stop 无残留；全程真实原版 worker + 有效资源确认。

## 本轮可执行核对
- 控制面：`m1/05-host` 已修复并通过 `cargo test --workspace`，`m1/06-cli` 模拟服务 e2e 通过（见各自 Issue 评论）；这些只证明控制面 / 测试桩行为。
- `python3 scripts/verify.py` PASS（371 records，Lilia 24 layers，5 嵌入参考）。
- 本机（Linux 云主机）缺 Epic/Humanoit Companion 资产、无硬件 GPU、无原版可运行环境；`tests/worker/run-real.mjs` 为 blocked（退出码 2），`tests/host` 的 `real_worker_fault_path` 仅走故障路径。故 A1/A2/A4 的原版真实运行验收**未执行**。

## 未测项
A1（一次载入/身份一致）、A2（运动位移/高度/布料/接触步/有限值/新 PNG/背面视角）、A4（原版外观对照）、3 次冷启动 + 10 次热抓图、显式停止后进程 / 临时端口 / GPU 残留核对、原工程字节前后比对。

## 复现步骤（Windows 真机，需用户交互确认资源）
1. 在具备 Humanoit 真实安装目录、Edge、GPU 的 Windows 主机克隆本仓并检出 `m1/07-session`（或 main）。
2. 在交互终端运行资源确认入口（不得无头代签）：`cargo run -p studio-host --bin studio-asset-consent -- --state-dir "%APPDATA%\\AI-3D-Studio"`，逐项确认 `epic-metahuman`、`sora-05-face`、`shadow-blonde-hair`（以屏幕提示为准）。
3. 构建：`cargo build --workspace`；确保 `workers/humanoit` 的 node 依赖（vite/ws/playwright-core）按 04 README 安装。
4. 启动服务：`cargo run -p studio-host -- --instance m107`（或 `studiod` 对应二进制），读取 `<runtime>/m107.json` 的 endpoint。
5. 终端 B：`studio-cli open --session s1 --project <output/Lilia-Contact.humanoit>` → `motion`（走跑跳序列）→ 记录 task_id 后退出。
6. 终端 C：接入同一 endpoint，`status` 核对 generation / worker.pid / browser_id / page_id / webgl_context_id / load_count=1；`result --task-id ...` 核对 ticks / contact_steps / all_finite；`capture` 正/背视角各取新 PNG 并解码核对。
7. 核对原工程 SHA-256 前后一致；重复 3 次冷启动与 10 次热抓图；`stop` 后核对子进程、端口与 GPU 无残留。
8. 按 `tests/baseline` 的脚本与发布 PNG 生成差异图及结构核对。

## 状态
阻塞：缺真实运行环境与有效本机确认；M1-08（窗口）与 M1-09（总验收）依赖本项真实通过，尚未开始。

## 2026-12-21 Windows 真机（BEAR）探测记录
- 环境：BEAR（`client:582478:234622567611145`），Windows；`git 2.55.0.windows.3`、`cargo 1.97.1`、`node v22.23.2` 可用；存在 `C:\Users\17296\Humanoit\{Caches,Companion,PrivateAssets,Projects,Runtimes}`，`Projects` 为空目录（未列出工程）。
- 确认记录核查：`C:\Users\17296\AppData\Roaming\AI-3D-Studio\consents.json` **不存在**（父目录不存在）；在 `Documents`/`Desktop`/`Downloads`/`.config`/`AppData\Roaming`/`AppData\Local` 下递归深度 3 搜索 `consents.json` 无结果。
- 因此资源确认门 `epic-metahuman`（必需项）在真机上没有可验证的本机人工确认记录；按 M1-03/01 规则不得由执行者代签或伪造 `consents.json`，真机 `open` 预期返回 `consent_required`，故未在 Windows 上继续克隆/编译/拉起原版运行（遵守「BEAR 只做必要步骤」）。
- 结论：A1/A2/A4 仍为**未实测阻塞**。用户口头表示已提前签署，但文件状态与实现读取路径不一致，需用户在本机通过 `studio-asset-consent` 交互入口完成并落盘到 `%APPDATA%\AI-3D-Studio\consents.json`，或明确提供实际状态目录（`STUDIO_STATE_DIR`）下的记录。
