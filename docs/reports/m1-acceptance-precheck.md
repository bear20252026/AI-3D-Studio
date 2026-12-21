# M1-09 总验收预检（不依赖真机通过部分；总验收未通过）

日期：2026-12-21。分支：`m1/09-acceptance`（本预检随 `m1/08-viewer` 交接提交）。对应 [Issue #9](https://github.com/bear20252026/AI-3D-Studio/issues/9)。

## 结论
**M1 总验收未通过。** 真机（BEAR）真实原版运行链已到 `running` 且 `load_count=1`/身份/原工程未改/显式 stop 清理基本成立，但 capture 超时与 worker fault 使 A1/A2/A4 未通过；A3/A5/A6 与 30 分钟浸泡未完整实测。M1-08 观察窗口在 Linux 完成 egui/eframe 基线实现与模拟 IPC 测试、可见窗口冒烟，但真实会话订阅/关闭重连/传输成本未测。

## A1–A6 预检表
| 项 | 状态 | 已有证据 | 缺失/阻塞 |
| --- | --- | --- | --- |
| A1 | **未通过** | BEAR gen2 12:58:38Z、gen3 13:02:23Z 真实 `running`，`load_count=1`、真实 node/Edge/python 布料进程；原工程 SHA-256 不变 | `capture` 两次 30s timeout（front 960×600），无两张可解码新 PNG；第二独立终端并发未测；`motion` result 返回 worker_failed(WebGLRenderer.render parent undefined) |
| A2 | **未通过** | 快照字段可见，但 `position` 全 0、`cloth.all_finite=false`；motion task-3 failed/worker_failed | 无位移/高度/腾空落地；无 ticks/contact_steps 增加且有限的证明；无新 PNG |
| A3 | **未测** | 订阅协议最新值语义与 `LatestMailbox` 单测/模拟 IPC；窗口断开只关本地连接 | 真实会话关闭重连 3 次不新增进程、断开期间继续推进、30 分钟内存趋势均未测 |
| A4 | **未通过** | 基线核对 `python3 scripts/verify.py` PASS（Lilia 24 layers、5 embedded references；371 records） | 无正/背新 PNG，无法做同相机/姿态/分辨率对照与差异图 |
| A5 | **部分预检/未测** | host 单测覆盖缺资源/拒绝授权/损坏确认等；M1-05 `cargo test --workspace` 全绿；真实 worker 故障落盘 `worker-failed-001.json` 观察 | Petite 换装工程真机未测；端口占用/GPU 上下文丢失真实路径未做；缺资源只观察到旧 generation 的 `missing-assets-001.json` |
| A6 | **部分通过** | 原工程前后 SHA-256 一致；显式 stop 返回 `stopped:true`，会话 worker/cloth 退出、status `session_not_found`；Linux 可重放 `cargo test` | 残留端口/GPU 未单独测；新运行目录重放真实原版未完成；Vite stdout 污染协议流、时间戳 1970、Windows `studio-cli` 编译失败仍未修 |

## 窗口与性能目标
- 3 次冷启动：BEAR 2/2 次真实 open 达到 `running`（非 3 次）；10 次同会话热抓图 0/10。
- 服务就绪、完整首帧、第二次抓图计时：仅有粗略就绪约 2 分钟量级记录，未按 `work/studio-runs/<run-id>/` 完整落盘（BEAR 诊断在 `C:\Users\17296\studio-bear-runs\s1`）。
- 观察窗口：Linux `cargo test -p studio-viewer --test viewer -- --test-threads=1` 4 passed；Xvfb 冒烟退出码 0，帧时间中位 45.6 ms/P95 408 ms（软件渲染窗口负载，非原版帧率）；目标“窗口响应 2 秒 / 重连 3 秒 / 稳定 24–30 FPS”均**未取得真实原版实测，不得宣称达标**。
- 无观察者 / 单次抓图 / 持续观察的回读与传输成本：因 capture 失败无法测；订阅协议传 PNG 路径非像素流。

## 后续进入总验收的前置条件
1. 修 BEAR 暴露真实缺陷并回仓库：Windows worker `pathToFileURL` 修复、Vite stdout 隔离、时间戳格式化、`studio-cli` Windows 构建、capture/motion 路径 `WebGLRenderer.render` 崩溃与抓帧超时。
2. 在真机完成同会话两次 capture（复用身份/load_count=1）、motion 位移/高度/布料有限值、正背 PNG 与 A4 对照。
3. 完成 A3 关闭重连 3 次 + 30 分钟、A5 Petite/故障注入、A6 残留端口/GPU/新运行目录重放、3 冷启 + 10 热抓图与计时落盘。
4. 用真实会话运行 `studio-viewer --discovery ... --session s1 --metrics ...` 采集首次启动、重连与显示成本。
---

## 2026-12-21 修复后复测更新（BEAR m108）
- 缺陷修复已入 main（60f43c0 / 0a0544e / 4ef27b0）：Windows worker 路径、Vite stdout、时间戳、Windows CLI 编译、motion/capture 配对与渲染、capture fault 快速失败、all_finite。
- **A1 部分通过**：3 次冷启到 running；同会话 front/back capture 成功且解码 1770×1340，load_count=1；10/10 热抓图成功（389–635ms）；独立 CLI 进程顺序访问，但“两个独立终端严格同时并发”证据仍不足。
- **A2 基本通过**：motion task-19 succeeded，ticks 12→3417、contact 7→355、all_finite=true、峰值高度 0.72558m、位移 z=-13.62466m、落地 height=0；未单独提交腾空帧 PNG。
- **A4 仍部分**：正/背新 PNG 已取得且可解码，但未做与 02 基线图像差异对照。
- **A3 未完成**：真实 viewer 仅完成握手与 latest 快照（connect 4.47ms），关闭后台继续、重连 3 次、30 分钟浸泡未测。
- **A5 未完成**：Petite 换装与真实端口/GPU 故障注入未测。
- **A6 部分**：原工程 SHA 前后一致、stop 早前验证 stopped=true；最终残留端口/GPU 未单独复测；Windows CLI 已可编译。
- M1-09 总验收仍**未通过**，剩余项如上；不得把部分通过写成全通过。
