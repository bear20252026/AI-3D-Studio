# M1-11 · Jian 与 egui/eframe 观察窗口选型报告（Issue #11）

分支 `m1/11-viewer-lab` · 实验目录 `experiments/viewer-lab/` · 对应 [M1-08 观察窗口](https://github.com/bear20252026/AI-3D-Studio/issues/8) 的选型输入。

> **诚实边界（先读）**：本实验输入是离线静态帧，只对照**窗口显示 / 交互开销 / 保真 / 生命周期**。
> 它**不是**角色运动证据、原版真实帧率证据，也**不构成 A1–A6 验收**。本环境无硬件 GPU，
> 帧时间来自 llvmpipe/Mesa 类软件渲染，**不得**读作目标设备帧率。真实连续画面、网络断连重连、
> 30 分钟浸泡与进程树复测属于 #7/#8/#9。

## 1. 结论（先行）

**证据不足，按 egui/eframe 基线推进 #8；Jian 暂不采用。**

- eframe/egui 基线在本环境**真正开窗并呈现内容**，3 次冷启全部干净退出，中文与离线帧可见，
  退出后无残留进程、不写会话文件、不绑定 `.op`。
- Jian 最小窗口**dev 构建成功**、进程与窗口外壳能起，但在本 Xvfb/软件渲染环境**无法挂载呈现表面**
  （wgpu surface attach 失败，无兼容 8-bit 格式），画面**未呈现**，保真/中文/图像/缩放均**无法核对**；
  其帧时间样本来自内部布局/重绘钩子，**不能**与已呈现帧的 eframe 做帧率对比。
- 按 OP-STUDIO §11 的采纳条件：Jian 需先通过保真与生命周期核对，且在预选瓶颈指标上有**超出重复测试
  波动**的实测收益。当前 Jian 保真核对未通过、优雅退出未验证、无可比收益 → **证据不足**。

## 2. 环境与固定版本

### 2.1 测量环境（`evidence/env.json`）

| 项 | 值 |
| --- | --- |
| 系统 | Ubuntu 22.04.5 LTS，内核 6.6.95.bck.4-rc6-amd64，x86_64 |
| CPU | AMD EPYC 9Y24，2 逻辑核 |
| 内存 | MemTotal 4,129,432 KiB（约 4 GiB），MemAvailable 2,415,008 KiB（`evidence/env.json`） |
| 显示 | Xvfb `:99.0`，1920×1080，96 DPI，root depth 24 |
| 工具链 | rustc 1.100.1（20ddd0171），cargo 1.100.1，`CARGO_BUILD_JOBS=1` |
| GPU | 无硬件 GPU；`glxinfo` 未安装，确切 renderer 字符串取不到；按软件渲染（llvmpipe/Mesa 类）对待；GPU 占用未测量 |

> 注：测量期间同机还有其他 M1 任务的构建进程在跑，CPU/帧时间存在共享调度干扰，绝对值偏保守。

### 2.2 固定版本与依赖方式

| 组件 | 版本 / 提交 | 说明 |
| --- | --- | --- |
| OP Studio 检出 | `refs/op-studio` @ `17fce0da52bb8492b5b472f90f0ba67837bcfbe0` | 只读参考 |
| `vendor/jian` | `62ed0b8ff0cd85c69809122e9257254967fe80f7` | path 依赖本机固定提交，源码不复制进仓库 |
| `vendor/casement` | `ffdd672cbda3abe5cd78d056fb75683f2a74f7fe` | Jian 桌面宿主配套 |
| jian crates | `0.1.4`（jian-core / jian-host-desktop / jian-ops-schema 等） | 来自 vendor/jian |
| eframe / egui | `0.38.1` | `Cargo.lock` |
| winit | `0.30.13` | 窗口后端 |
| wgpu | `29.0.4` | 图形后端 |

实验为**独立 Cargo 工作区**（`experiments/viewer-lab/Cargo.toml` + 独立 `Cargo.lock`），**未改动**
主仓库根 `Cargo.toml`/`Cargo.lock` 与其他 worktree。

### 2.3 依赖与许可证（`evidence/build-meta.json`）

- 两个工作区成员合计解析 **493** 个 crate（并集）。
- 许可证以宽松许可为主：`MIT OR Apache-2.0` 225、`MIT` 108、`Apache-2.0 OR MIT` 53、`Unicode-3.0` 22、
  `Apache-2.0` 15 等。
- 双选许可、可选 copyleft：`self_cell 1.3.0`（Apache-2.0 OR GPL-2.0-only，可选 Apache-2.0）、
  `r-efi 7.2.0`（MIT/Apache/LGPL 三选）。**未发现强制 copyleft**。正式引入前仍需按仓库规则逐一保留声明。
- 平台依赖：两者都走 winit + wgpu；Linux 下依赖 X11/wayland 客户端库与软件/硬件 GL 表面。Jian 栈还带入
  ICU/harfrust/skrifa/tiny-skia 等文本与渲染依赖。

## 3. 可重放命令

```bash
export PATH="$HOME/.cargo/bin:$PATH" CARGO_BUILD_JOBS=1 DISPLAY=:99.0
Xvfb :99.0 -screen 0 1920x1080x24 -ac +extension GLX +render &

python3 scripts/env_probe.py                       # 环境快照
python3 scripts/gen_frames.py                       #（可选）重建离线帧
cargo build -p eframe-viewer                      # dev 构建
cargo build -p jian-viewer
python3 scripts/measure.py --only eframe --runs 3 --duration 6 --tag baseline --click
python3 scripts/measure.py --only jian   --runs 3 --duration 5 --tag baseline
python3 scripts/measure.py --only eframe --runs 1 --duration 6 --slow 40 --tag slow --click
python3 scripts/lifecycle_check.py --only eframe
python3 scripts/lifecycle_check.py --only jian
python3 scripts/aggregate.py                        # 合并每次记录为汇总 JSON/CSV
python3 scripts/build_meta.py                       # 产物/依赖/许可证元数据
python3 scripts/verify.py                           # 提交前校验
```

原始每次运行记录：`evidence/runs/<tag>-<viewer>-<n>/record.json` + `metrics.json`；
汇总：`evidence/measure-summary-baseline.{json,csv}`、`measure-summary-slow.{json,csv}`。

## 4. 实测对照表（dev profile，软件渲染）

### 4.1 基线冷启（每次单列；`evidence/measure-summary-baseline.csv`）

| viewer | run | 退出 | 墙钟 s | 窗口出现 ms | 呈现阻塞 | 峰值 RSS KiB | 峰值 CPU%（单核=100） | 可交互 ms | 首帧 ms | 首条输入 ms | 帧中位 ms | 帧 P95 ms | 帧数 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| eframe | 1 | 0 | 6.328 | 202.4 | 否 | 182,660 | 281.3 | 676.3 | 687.4 | 1810.5 | 94.55 | 141.44 | 55 |
| eframe | 2 | 0 | 6.421 | 203.6 | 否 | 176,948 | 189.3 | 410.2 | 413.0 | 1931.0 | 94.33 | 278.94 | 46 |
| eframe | 3 | 0 | 6.426 | 204.2 | 否 | 178,592 | 219.0 | 424.1 | 427.0 | 1897.9 | 93.35 | 153.07 | 60 |
| jian | 1 | -15* | 7.219 | 203.3 | **是** | 278,372 | 87.9 | 71.7 | 447.8 | — | 33.68 | 50.95 | 219 |
| jian | 2 | -15* | 7.041 | 202.7 | **是** | 270,012 | 89.9 | 75.9 | 451.8 | — | 35.49 | 79.92 | 149 |
| jian | 3 | -15* | 7.103 | 202.4 | **是** | 277,164 | 74.9 | 94.1 | 506.2 | — | 73.25 | 103.91 | 84 |

\* jian-viewer 无程序化关闭接口，测量脚本看门狗 `SIGTERM` 结束（-15）；生命周期复核中为 `SIGKILL`（-9）。

**汇总（3 次中位数 / 峰值）**

| viewer | 首帧中位 ms | 可交互中位 ms | 首条输入中位 ms | 帧中位 ms（各次） | 帧 P95 中位 ms | 峰值 RSS | 峰值 CPU% |
| --- | --- | --- | --- | --- | --- | --- | --- |
| eframe | 427.0 | 424.1 | 1897.9 | 94.55 / 94.33 / 93.35 | 153.07 | 182,660 KiB（178.4 MiB） | 281.3 |
| jian | 451.8 | 75.9 | 无 | 33.68 / 35.49 / 73.25 | 79.92 | 278,372 KiB（271.8 MiB） | 89.9 |

> **不可比声明**：jian 的帧时间钩子在表面未挂载时仍按内部事件循环触发，样本是布局/重绘节拍，**不是已呈现帧**；
> 表中 jian 帧中位/P95 **不得**读作渲染性能优势。jian 峰值 RSS 反而高于 eframe 约 90 MiB。

### 4.2 慢消费者注入（eframe，`--slow 40` ms/帧，`evidence/measure-summary-slow.csv`）

| run | 退出 | 峰值 RSS KiB | 峰值 CPU% | 首帧 ms | 帧中位 ms | 帧 P95 ms | 帧数 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| eframe-1 | 0 | 173,720 | 159.8 | 453.2 | 135.27 | 292.91 | 38 |

注入 40ms/帧后帧中位由 ~94ms 升到 135ms、P95 升到 293ms、帧数下降，符合“慢消费者拉低节拍”的预期；
窗口仍可退出、未崩。旧帧可丢弃策略由“只保留最新快照”的窗口侧约定保证（见 `shared/PROTOCOL.md`）。

### 4.3 构建与产物

| viewer | 调试产物（dev） | 大小 | dev 构建耗时 | release 产物 | 大小 | release 耗时 |
| --- | --- | --- | --- | --- | --- | --- |
| eframe-viewer | `target/debug/eframe-viewer` | 475,377,176 B（453.4 MiB） | 4m 23s（全量冷构建，日志 `build-eframe-dev.log`） | `target/release/eframe-viewer` | 18,973,264 B（18.1 MiB） | 3m 02s（增量；依赖已缓存） |
| jian-viewer | `target/debug/jian-viewer` | 434,926,408 B（414.8 MiB） | 1m 14s 为依赖已缓存后的增量链接/编译；**全量冷 dev 耗时未干净测得** | 未构建 | — | 本环境未构建 jian release |

> release 耗时为**增量**墙钟（依赖在先前被中断的构建中已缓存），未干净测得全量冷 release 耗时；
> jian 未在本环境出 release 产物。dev 产物含调试信息故体积远大于 stripped release。产物大小与依赖/许可证
> 汇总见 `evidence/build-meta.json`。

## 5. 保真 / 缩放 / 中文 / 生命周期核对

### 5.1 eframe（已核对，受限）

- **字节级保真**：三张离线帧 `.rgba` 与 `manifest.json` 的 SHA-256 逐帧一致（`verify.py` 通过）；
  应用经 `ColorImage::from_rgba_unmultiplied` 直接读入，代码路径未做色彩/尺寸变换。
- **中文**：截图中标题、状态行、按钮（暂停/继续、适应窗口、下一帧、退出）中文可读，回退字体
  `DroidSansFallbackFull.ttf`（`font_cjk` 字段记录）。
- **图像/缩放**：离线帧在内容区可见；提供 1:1 原尺寸 / 适应窗口切换。截图级像素比对受窗口合成、偏移与裁剪
  影响，**仅作辅助**，未做严格逐像素回读（局限见 §7）。
- **生命周期**（`evidence/lifecycle.json`）：两次冷启均开窗、退出码 0；退出后无残留 PID；`shared/` 下无新增文件；
  不绑定 `.op` 会话、未启动第二套渲染场景。

### 5.2 jian（未通过呈现核对）

- **构建**：dev 构建成功（首次为本实验胶水代码两处 `Arc`/`Option` 所有权报错，已修正；原始错误见
  `evidence/jian-build-errors.txt`）。
- **呈现阻塞**：三次冷启均报
  `wgpu surface attach failed: unsupported or forbidden texture format: surface capabilities expose no compatible 8-bit format: []`，
  随后 `present failed (no swapchain surface is attached); recovering` 循环。窗口外壳标题出现，**内容空白未呈现**
  （截图 `evidence/shots/baseline-jian-*.png`）。
- **保真/中文/图像/缩放**：因画面未呈现，**未测**。
- **生命周期**：两次看门狗结束后无残留 PID、第二次窗口外壳可再出现、`shared/` 无新增文件；但**优雅退出路径未
  验证**（无程序化关闭，未走到 shutdown hook 的正常释放）。

## 6. 失败与阻塞记录

| 项 | 真实结果 | 判定 |
| --- | --- | --- |
| jian dev 构建 | 成功（修正胶水所有权后） | 通过 |
| jian 开窗/呈现 | 进程与窗口外壳起得来，wgpu 表面无法挂载，内容未呈现 | **阻塞**，本环境未解决 |
| 阻塞性质 | 表面格式协商失败（Xvfb + llvmpipe 软件表面）；非缺 API、非缺 OP 工作区、非缺系统库的直接报错 | 环境/后端兼容问题；需在带可用 GL/EGL 表面的桌面复测 |
| eframe 开窗/呈现 | 成功，3/3 干净退出 | 通过 |
| eframe 慢消费者 | 节拍下降但不崩、可退出 | 通过（受限） |

## 7. 未测项与局限

1. **GPU/硬件后端**：无硬件 GPU，GPU 占用、真实 renderer、硬件加速帧率均未测；所有帧时间为软件渲染节拍。
2. **真实运动 / 连续画面**：离线静态帧，未测角色动画、交互动画与持续重绘。
3. **网络断连重连**：未测；属 #8/#9。
4. **长时运行**：30 分钟内存趋势、进程树、后台线程残留未测；属 #9。
5. **输入反馈延迟**：仅记录“应用何时收到输入”，未单独测点击→界面状态翻转的延迟。
6. **截图级逐像素回读**：受合成/偏移/裁剪限制，未做严格像素 diff；保真以字节加载 + 目视核对为准。
7. **jian 呈现保真**：表面未挂载，整项未测；其内部钩子帧时间不可用于性能对比。
8. **release 构建**：仅 eframe release 出包（18.1 MiB，增量 3m02s）；全量冷 release 耗时未测得，jian release 未构建。
9. **jian 优雅退出**：未走到正常 shutdown hook，资源释放结论仅限“看门狗结束后无残留进程”。

## 8. 选型结论与证据强度

- **推荐：egui/eframe 基线进入 #8。** 证据强度：**中**——在本环境 eframe 真实开窗、呈现、干净退出、
  生命周期与慢消费者基本通过；但软件渲染、短时长、离线帧，证据不外推到实机长时帧率。
- **Jian：暂缓，证据不足。** 阻塞点是呈现表面在本环境挂载失败，尚不足以评价其保真与真实开销；其有限的
  内部钩子节拍**不构成**“超出波动的实测收益”。待在可用 GL/EGL 表面的桌面环境复跑同一实验、呈现核对通过后，
  再按 §4 指标与 eframe 基线做配对比较。
- 复用条件（OP-STUDIO §11）：Jian 若复跑后同时满足 ① 保真/中文/缩放核对通过、② 生命周期（含优雅退出）
  通过、③ 预选瓶颈指标（首帧、帧中位/P95、峰值 RSS、CPU）稳定优于基线且超出重复波动，记录代价后再采用；
  否则继续 eframe。

## 9. 给 #8 的接入要点

1. **只订阅既有会话**：观察窗口作为纯消费者接入已有的离线/在线帧快照，**不启动第二套渲染场景**，不自行
   重建角色/物理/ThreadFit；保留浏览器观察协议作为并行通道。
2. **最新快照语义**：窗口侧有界缓存，旧展示帧可丢弃；任务结果/状态不丢。断连后重连只刷新快照，不新增进程。
3. **帧交接沿用本协议**：RGBA8、行优先、sRGB，帧号/时间戳/阶段/动作/丢帧标签随帧携带（`shared/PROTOCOL.md`）。
4. **资源纪律**：窗口关闭即释放本地显示资源；退出后不得残留后台线程或绑定 `.op` 会话文件。
5. **复测钩子**：#9 复测 3 次重连、30 分钟浸泡与进程树；窗口实现需在那时接受 A1–A6 复核，失败项保持开放。
6. **Jian 再评估时机**：在带可用图形表面的真机/桌面环境按本目录脚本复跑；呈现与生命周期通过前，不把 Jian
   依赖并入主工作区，后续引入单独评审。
