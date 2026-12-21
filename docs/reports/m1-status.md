# M1 状态快照（2026-12-21）

> 本文件由 GitHub 连接器的 `push_files` 直接推送到 `main`：一是验证连接器可以不弹表单直接推送，二是记录当前进度。

## 已合入 main（合并提交 `c8b1bfd`）

| 任务 | 分支 | 分支头 | 备注 |
| --- | --- | --- | --- |
| M1-01 会话协议 v1 | `m1/01-protocol` | `0bd4be3` | PR #12 已合并；预留工程版本与目标对象 ID |
| M1-02 原型基线 | `m1/02-baseline` | `e749780` | 静态核对与离线帧交接；原版游戏未在云主机运行 |
| M1-03 本机资源 | `m1/03-assets` | `ae59ce0` | 资源检查与条款确认状态机，模拟测试通过 |
| M1-04 无头工作进程 | `m1/04-worker` | `0067989` | 协议桩 11/11 通过；真实原版加载待 Windows 真机 |
| M1-06 studio CLI | `m1/06-cli` | `e13ccd4` | 工作区 60 项测试、CLI 端到端 24/24（模拟服务） |
| M1-10 OP Studio 复用评估 | `m1/10-op-reuse` | `cdf0873` | 报告 `docs/reports/m1-op-reuse.md` |
| M1-11 Jian 与 egui 对比 | `m1/11-viewer-lab` | `6cef8cf` | 报告 `docs/reports/m1-viewer-choice.md`；按 egui/eframe 推进 M1-08 |

## 进行中 / 未完成

- **M1-05 studiod 常驻服务**（`m1/05-host`，`24da1e8`）：测试仍有失败/挂起用例（畸形与超长行挂起等），修复且全绿后再合入 `main`。
- **M1-07 双终端原版验收、M1-08 观察窗口、M1-09 总验收**：未开始。
- Windows 真机（BEAR）上的原版运行与人工条款确认相关验收项：未测。

## 远端分支

- `main`：`c8b1bfd`（合并 M1-01/02/03/04/06/10/11）
- `m1/01-protocol`：`0bd4be3`
- `m1/02-baseline`：`e749780`
- `m1/03-assets`：`ae59ce0`
- `m1/04-worker`：`0067989`
- `m1/05-host`：`24da1e8`
- `m1/06-cli`：`e13ccd4`
- `m1/10-op-reuse`：`cdf0873`
- `m1/11-viewer-lab`：`6cef8cf`
