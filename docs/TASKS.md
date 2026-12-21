# 多 AI 开发任务表

[认领或查看进度](https://github.com/bear20252026/AI-3D-Studio/issues?q=is%3Aissue+is%3Aopen) · [M1 开发策略](M1-RUST.md) · [OP Studio 与 Jian](OP-STUDIO.md) · [11 个项目的源码索引](RESEARCH.md) · [总体架构](PLAN.md) · [资源计划](RESOURCE-PLAN.md)

**首轮有 6 项独立工作。** 主线可同时认领 [01 协议](https://github.com/bear20252026/AI-3D-Studio/issues/1)、[02 原型基线](https://github.com/bear20252026/AI-3D-Studio/issues/2)、[03 本机资源](https://github.com/bear20252026/AI-3D-Studio/issues/3)、[04 无头运行](https://github.com/bear20252026/AI-3D-Studio/issues/4)。两项实验为 [10 OP Studio 模块解耦](https://github.com/bear20252026/AI-3D-Studio/issues/10) 和 [11 Jian 与 egui 对比](https://github.com/bear20252026/AI-3D-Studio/issues/11)。如果只有两名执行者，先做 01 和 04。第三名可先查 10 的依赖。

03、04、10 先独立验证，再用 01 样例对接。05、06 在 01 交付后并行，07 仍以 01–06 为前提。08 在 07 通过后启动。虚线是供选型参考的实验结果，未按时交付时走已记录的基线路径。

本文记录分工与依赖，实时进度和逐项验收以每个 GitHub Issue 为准。编号是固定的任务号。目录和命令是开发目标，当前原型的运行方式见[首页](../README.md)。

## M1 任务与依赖

| 任务与认领入口 | 建议负责人 | 启动条件 | 必须交付的证据 |
| --- | --- | --- | --- |
| [M1-01 · 协议](https://github.com/bear20252026/AI-3D-Studio/issues/1) | Rust 架构 | 立即 | 协议类型、成功和失败样例、初始 Cargo workspace |
| [M1-02 · 原型基线](https://github.com/bear20252026/AI-3D-Studio/issues/2) | 原型验证 | 立即 | 同相机原版图、位移和物理基准、波动范围 |
| [M1-03 · 本机资源](https://github.com/bear20252026/AI-3D-Studio/issues/3) | 资源接入 | 立即 | 复用已安装文件，逐项确认，缺失和拒绝可诊断 |
| [M1-04 · 无头运行](https://github.com/bear20252026/AI-3D-Studio/issues/4) | 原版适配 | 立即 | 单一页面加载指定工程、走跑跳、真实 PNG 和物理事件 |
| [M1-05 · Rust 后台](https://github.com/bear20252026/AI-3D-Studio/issues/5) | Rust 后台 | 01，联调需 03、04 | 并发打开只加载一次，断开不关场景，显式停止可回收 |
| [M1-06 · Rust CLI](https://github.com/bear20252026/AI-3D-Studio/issues/6) | Rust 接口 | 01 | 五个命令、结果查询、错误码和安全重试 |
| [M1-07 · 双终端验收](https://github.com/bear20252026/AI-3D-Studio/issues/7) | 集成验证 | 01–06 | 两次独立访问，一次载入，A1、A2、A4 和停止通过 |
| [M1-08 · 观察窗口](https://github.com/bear20252026/AI-3D-Studio/issues/8) | 窗口与交互 | 07 通过，参考 11 | 记录选型、原生观察、用户选择、关闭后继续、重连不新增进程 |
| [M1-09 · M1 总验收](https://github.com/bear20252026/AI-3D-Studio/issues/9) | 独立质量验证 | 07、08 | 实测 A1–A6、另一人物、故障、3 次重连和 30 分钟运行 |
| [M1-10 · OP Studio 解耦](https://github.com/bear20252026/AI-3D-Studio/issues/10) | Rust 模块评估 | 立即，后接 01 样例 | 六个包的构建、独立使用、依赖成本和复用建议 |
| [M1-11 · Jian 与 egui](https://github.com/bear20252026/AI-3D-Studio/issues/11) | 原生窗口评估 | 立即，后用 02 基准 | 同帧对照、资源开销、保真检查和给 08 的选型报告 |

```mermaid
flowchart LR
    A["01 协议"] --> E["05 Rust 后台"]
    A --> F["06 Rust CLI"]
    C["03 本机资源"] -->|真实联调| E
    D["04 无头运行"] -->|真实联调| E
    B["02 原型基线"] --> G["07 双终端验收"]
    E --> G
    F --> G
    G --> H["08 观察窗口"]
    H --> I["09 M1 总验收"]
    J["10 OP Studio 解耦"] -.-> E
    J -.-> F
    K["11 Jian 与 egui"] -.-> H
```

**第一次验收在 07。** 终端 B 提交动作后退出，终端 C 接入时同一角色仍在运动。核对进程、页面、WebGL 上下文、工程载入次数、位移、布料和接触步数。用同相机原版图复核外观。仅有递增帧号、第二张换角度截图或模拟服务通过都不够。完整标准见 [A1–A6](M1-RUST.md)。

## 谁能修改哪些文件

| 任务 | 建议分支 | 写入范围 |
| --- | --- | --- |
| [M1-01](https://github.com/bear20252026/AI-3D-Studio/issues/1) | `m1/01-protocol` | 根 `Cargo.toml`、初始 `Cargo.lock`、`crates/studio-protocol/`、`tests/contracts/`，仅初始化 host、cli 包骨架 |
| [M1-02](https://github.com/bear20252026/AI-3D-Studio/issues/2) | `m1/02-baseline` | `tests/baseline/`，只读 `game/`、`tools/` 和已发布的工程与图片 |
| [M1-03](https://github.com/bear20252026/AI-3D-Studio/issues/3) | `m1/03-assets` | `crates/studio-host/src/assets/`、`tests/assets/`，只读 `resources/`、`notices/` |
| [M1-04](https://github.com/bear20252026/AI-3D-Studio/issues/4) | `m1/04-worker` | `workers/humanoit/`、`tests/worker/`，如需原型接入点，仅本任务改 `game/` |
| [M1-05](https://github.com/bear20252026/AI-3D-Studio/issues/5) | `m1/05-host` | `crates/studio-host/`（排除 `src/assets/`）、`tests/host/` |
| [M1-06](https://github.com/bear20252026/AI-3D-Studio/issues/6) | `m1/06-cli` | `crates/studio-cli/`、`tests/cli/` |
| [M1-07](https://github.com/bear20252026/AI-3D-Studio/issues/7) | `m1/07-session` | `tests/session/`、`docs/reports/m1-session.md` |
| [M1-08](https://github.com/bear20252026/AI-3D-Studio/issues/8) | `m1/08-viewer` | `crates/studio-viewer/`、`tests/viewer/`，根工作区成员变更由集成人合并 |
| [M1-09](https://github.com/bear20252026/AI-3D-Studio/issues/9) | `m1/09-acceptance` | `tests/reliability/`、`docs/reports/m1-acceptance.md` |
| [M1-10](https://github.com/bear20252026/AI-3D-Studio/issues/10) | `m1/10-op-reuse` | `experiments/op-reuse/`、`docs/reports/m1-op-reuse.md` |
| [M1-11](https://github.com/bear20252026/AI-3D-Studio/issues/11) | `m1/11-viewer-lab` | `experiments/viewer-lab/`、`docs/reports/m1-viewer-choice.md` |

- **共享文件**　01 初始化工作区和锁文件。随后指定一名集成人负责根 `Cargo.toml`、`Cargo.lock`、首页和 `SHA256SUMS.txt`。各任务在自己的包内声明依赖，集成人在最新主分支上统一处理工作区、锁文件与校验清单，避免多人同时改动。合并前检查提交内容和校验结果。
- **交接接口**　03 交付资源模块和测试，05 负责在 host 注册。04 交付进程启动、逐行 JSON 和错误样例，05 负责进程管理。06 用 01 的样例开发。07 使用真实服务和 02 的基准。08 用 03 的资源状态和 05 的订阅接口。
- **评估隔离**　10、11 各自维护独立 Cargo 工作区和实验锁文件，上游源码在仓库外单独检出。10 向 05、06 提交依赖和调用证据，11 向 08 提交同帧对比。证据不足时继续使用原生 Rust 协议和 egui 基线，正式引入依赖另行评审。详见[实验与决策条件](OP-STUDIO.md)。
- **首次确认**　07 在资源已就绪且确认记录有效的环境运行。08 窗口完成前，03 提供独立的本机人工确认入口供测试准备。记录缺失时返回待确认项，不能用模拟授权完成真实验收。
- **跨任务变更**　需要改协议时先在 01 记录请求样例、受影响的任务和兼容性。需要改其他目录时在相关 Issue 协调写入人。M1 不改两个子模块的固定版本，不覆盖原工程和已发布的基准图。
- **运行隔离**　每个执行者使用独立克隆或 Git worktree、独立端口及 `work/studio-runs/<run-id>/`。同一显卡上的重型性能测试错开运行，避免把其他任务的负载算入基准。受限资产、授权记录、私有路径和原始运行目录留在本机。

## 认领、验证和交付

1. 读对应 Issue 及其依赖。由协调人分配，或在尚未认领的 Issue 记录执行者、分支和基准提交。多个 AI 共用账号时写明任务号与执行者代号，发现重复先协调。
2. 从已同步的 `main` 创建独立工作目录。例如以下命令在仓库根目录为 04 准备新目录，其他人替换编号和分支。只做协议的任务可跳过子模块初始化。
3. 开发前运行快照校验，按 Issue 实施和复测。遇阻时记录缺失输入、最小复现和可继续的独立工作。保留真实失败，不用替代模型、预录画面或降低精度通过验收。
4. 每项交一个独立 PR，关联对应 Issue。交代变更范围、基准提交、复现命令、实际输出、未测项和下一接手人。由集成人核对后合并。只有实测满足清单才关闭对应任务。

```powershell
git fetch origin main
git worktree add -b m1/04-worker ../studio-04 origin/main
Set-Location -LiteralPath ../studio-04
git submodule update --init --recursive
python scripts/verify.py
```

**可直接交给执行 AI 的任务示例**

> 负责 [M1-04](https://github.com/bear20252026/AI-3D-Studio/issues/4)。先读 M1 策略、任务表和 01 的协议样例。按 04 的写入范围，直接加载指定 .humanoit 工程，保持原版页面和 ThreadFit 常驻。先独立验证重复出图只加载一次。若 01 尚未交付，先做原版进程与渲染生命周期。交付时提供分支、复现命令、进程与物理证据、失败项和交给 05 的接口。保留原工程和原画质。

## 后续开发清单

下列事项按[总体路线](PLAN.md)保留到对应阶段，等输入和验收条件具备后再拆成独立 Issue。

- [ ] **M2 稳定与性能**　用 09 的报告定位启动、编译、GPU 回读和内存瓶颈。按同一硬件、分辨率和动作逐项做前后对照，验证崩溃恢复。
- [ ] **M3 自由编程**　统一 CLI、MCP 和 Python SDK，加入几何读写、脚本隔离、候选版本与回退。演示生成一把剑、绑定手部、重载并撤销。 验证两个 AI 的独立候选可合并，同一对象的过期写入被拒绝。
- [ ] **M4 反馈循环**　对齐原画机位，保存多视角画面、最差帧及修改前后差异，验证失败候选能恢复。 分开记录视觉评审与几何检测状态，未执行的检查保留原因。
- [ ] **M5 游戏角色**　复测独立穿脱、十指动作、头发、翼、尾与多层衣物的双向碰撞。按不同体型和未用于调参的动作报告穿透残留。
- [ ] **M6 通用创作**　复用建模与验证接口完成非人体案例。原生渲染候选需单独通过保真与性能对照。
