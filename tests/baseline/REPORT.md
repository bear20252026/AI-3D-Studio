# M1-02 原型基线报告 · 霜翎原版画质、运动与性能基线

- Issue: https://github.com/bear20252026/AI-3D-Studio/issues/2
- 分支: `m1/02-baseline` · 基准提交: `b68b447`
- 写入范围: 仅 `tests/baseline/**`；`game/`、`tools/`、`output/`、`resources/` 与两个子模块全程只读。
- 诚实原则: 本次 Linux 云主机**未能启动原版游戏**。下文严格区分「本次静态核对实测」与「历史发布记录」；`output/` 下的历史图片与 `qa.json` 只作参考基线清单，**未冒充本次实测**。

## 1. 交付清单

| 路径 | 作用 |
| --- | --- |
| `baseline.json` | 固定版本与输入清单：子模块提交、工程字节/SHA-256、运行依赖来源、A4 结构期望与核对状态、历史基线参考值、未测项 |
| `node/probe-env.mjs` | 环境能力探测（无 npm 依赖）：Node/Python/浏览器/授权资产/node_modules/GPU 信号，输出 blockers 与 ready 状态 |
| `node/collect.mjs` | 原版基线采集驱动：独立端口 + 独立运行目录，冷启动里程碑、走跑跳运动指标、腾空/落地事件、同相机重复出图；阻塞时只写 blocked 记录，不造数据 |
| `py/static_check.py` | 只读静态核对：工程归档结构、`project.json`/`wardrobe.json` 字段、`qa.json` 结构量、发布图片 SHA-256 与尺寸 |
| `py/compare_png.py` | PNG 对比：差异图、通道/整体平均与最大绝对差、变化像素比例、变化包围盒 |
| `py/check_motion.py` | 运动与物理证据校验：有限性、动漫脸、顶点稳定、位移/跳高、落地、ticks/steps 推进、腾空帧与落地记录 |
| `py/summarize.py` | 汇总脱敏指标 JSON + 人类可读摘要（绝对路径替换为仓库相对路径，保留摘要与数值） |
| `py/make_handoff_frames.py` | 生成 M1-11 离线 RGBA8 对照帧与元数据（可复现，含回读校验） |
| `handoff/` | #11 窗口对照帧的小元数据 `frames/frame-####.json` 与 `manifest.json`；raw RGBA8 不入库，由脚本生成到被忽略的 `work/studio-runs/handoff-frames/` |
| `evidence/` | 本次真实探测与静态核对输出（见 §9 清单） |

## 2. 本次实测：静态核对结果（this_run_static）

以下数值由 `py/static_check.py` 在本环境只读核对得到，证据见 `evidence/static-check.json` / `.txt`。

### 2.1 主工程 `output/Lilia-Contact.humanoit`

| 项 | 实测值 |
| --- | --- |
| 字节数 | 8,000,605 |
| SHA-256 | `4cd3e96b4fb3d62b1fb594d780a054740aa6598be720d965a37fbcd5d6e0a39a` |
| 归档格式 | Zip (deflate)，7 个条目 |
| 内嵌参考图 | 5 张 |
| `project.json` | version=3, engine=epic, preset=anime, name=「霜翎 · Lilia 03」 |
| 外观字段 | renderStyle=anime, animeFace=true, shade=studio, light=nocturne |
| `wardrobe.json` | 24 个穿戴层（可见 24，隐藏 0） |

### 2.2 A4 结构期望核对状态

| A4 字段 | 期望 | 本次状态 | 说明 |
| --- | --- | --- | --- |
| Anime 开启 | true | ✅ match（静态核对） | `animeFace=true`、`renderStyle=anime`、`preset=anime`、`shade=studio` |
| 层数 | 24 | ✅ match（静态核对） | `wardrobe.json` items 计数 |
| 附加骨骼 | 71 | ⚠️ runtime_only | 运行时 `a.chains` 计数；归档内不含，仅与历史记录交叉核对 |
| 人体顶点 | 54,412 | ⚠️ runtime_only | 运行时人体几何体；依赖本机 Epic 授权底模 |
| 显示附件顶点 | 225,638 | ⚠️ runtime_only | 运行时激活附件网格合计；换装样例会不同 |
| 布料控制点 | 3,290 | ⚠️ runtime_only | 运行时布料 count；换装样例会不同 |

### 2.3 历史发布记录交叉核对（historical_release，非本次实测）

来源 `output/Garden-check/qa.json`（历史 Windows 发布运行）：

- 11 个动作案例，`pass=true`，无报错；所有网格数值有限（`finite=true`）。
- FPS 范围 **3.8 – 25.1**。
- 人体顶点 `body=[54412]`；附加骨骼 `bones=[71]`。
- 显示附件顶点按换装：原装配装 **225,638**、运动装 219,263、花园装 160,088。
- 布料控制点按换装：原装配装 **3,290**、花园装 1,080、运动装 0。

历史运动样本（摘自 qa.json，仅作参考基线）：

| 案例 | FPS | 速度 | 高度 y | 纵深 z | 布料 ticks | 接触 steps | 布料控制点 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| idle | 23.2 | 0 | 0 | 0 | 77 | 8 | 3,290 |
| walk | 9.3 | 1.300 | 0 | -1.555 | 154 | 18 | 3,290 |
| run | 11.6 | 3.388 | 0 | -7.204 | 238 | 25 | 3,290 |
| jump | 12.4 | 3.388 | 0.782 | -11.154 | 286 | 29 | 3,290 |
| land | 24.2 | 0 | 0 | -13.625 | 422 | 43 | 3,290 |

### 2.4 发布图片核对

- `SHA256SUMS.txt` 中 `output/Garden-check/` 与 `output/Lilia-Contact-views/` 下 **20 张 PNG** 全部核对，**0 个摘要不符**。
- Garden-check 截图尺寸 **1340×830**；Contact-views 静态导出尺寸 **1840×2392**。
- 快照整体校验：`python3 scripts/verify.py` → 370 条记录、0 不符，`PASS`（只读运行）。

## 3. 本次阻塞诊断（真实 probe 输出）

### 3.1 环境探测命令与结果

```bash
node tests/baseline/node/probe-env.mjs --out tests/baseline/evidence/env-probe.json
# exit=2
```

真实输出（`evidence/env-probe.json` 与 `evidence/run-blocked/collect.log`）：

```
ready: false
node: v22.24.0 (linux/x64, 2 cpus)
python: Python 3.12.11 {"numpy":"1.26.4","PIL":"10.4.0"}
browser: chrome=null msedge=null
assets: ~/Humanoit exists=false packagesRootExists=false epicRootExists=false
node_modules: false
blockers:
  - [MISSING_NODE_MODULES] humanoit/node_modules is absent; playwright-core/vite/ws cannot be imported.
  - [MISSING_EPIC_ASSETS] Local Humanoit authorized asset cache (~/Humanoit) is absent; Epic base body cannot load.
  - [MISSING_COMPANION_PACKAGES] HUMANOIT_PACKAGES_ROOT directory does not exist.
  - [MISSING_EPIC_RUNTIME_CACHE] HUMANOIT_EPIC_ROOT directory does not exist.
  - [NO_GPU_BROWSER] Neither Google Chrome nor Microsoft Edge was found on PATH/common paths.
```

### 3.2 阻塞原因判定

1. **缺 Epic 授权资产**：`~/Humanoit` 不存在，Companion Packages 与 Epic Runtime 缓存目录均缺失；原版人体底模无法加载。
2. **缺运行时依赖**：`humanoit/node_modules` 未安装，`playwright-core`/`vite`/`ws` 无法导入，采集驱动的 live 分支无法在此执行。
3. **无硬件 GPU 浏览器**：本机仅有无头 Linux 环境，未发现 Chrome/Edge；软件 WebGL（SwiftShader/llvmpipe）会被原版渲染器拒绝（检测见 `game/load.mjs`、`tools/render.mjs`）。
4. Python 3.12 与 NumPy/Pillow 已就绪，仅可支撑静态核对与事后分析，不能启动原版。

采集驱动在上述阻塞下写入 `run-blocked/blocked.json` 并以退出码 2 退出；**未生成任何本次实测 PNG 或运动/物理指标**。

## 4. 脚本使用说明

### 4.1 环境探测（任意环境可跑）

```bash
# 人类可读摘要，退出码 0=可运行 / 2=有阻塞
node tests/baseline/node/probe-env.mjs

# 完整 JSON
node tests/baseline/node/probe-env.mjs --out tests/baseline/evidence/env-probe.json --json
```

### 4.2 原版基线采集（需原版授权环境）

```bash
node tests/baseline/node/collect.mjs \
  --run-id baseline-001 \
  --project output/Lilia-Contact.humanoit \
  --port 5891 --repeat 3 --viewport 1340x830 --browser chrome
```

环境变量（与参数同义，优先环境变量）：

| 变量 | 默认 | 含义 |
| --- | --- | --- |
| `BASELINE_RUN_ID` | 时间戳 | 运行 ID |
| `BASELINE_RUN_DIR` | `work/studio-runs/<run-id>` | 运行目录（独立目录，不写固定输出） |
| `BASELINE_PORT` | 5891 | 独立回环端口（避开原版 5873/5882） |
| `BASELINE_REPEAT` | 3 | 待机同相机重复出图张数 |
| `BASELINE_VIEWPORT` | 1340x830 | 固定视口 |
| `HUMANOIT_BROWSER` | chrome | `chrome` / `msedge` |
| `HUMANOIT_PACKAGES_ROOT` | `~/Humanoit/PrivateAssets/Companion/Packages` | Companion 资源目录 |
| `HUMANOIT_EPIC_ROOT` | `~/Humanoit/Caches/QA-29ef3b4d` | Epic 运行时缓存目录 |

采集产物（落到运行目录）：

- `env.json`：探测结果；`blocked.json`：阻塞记录与原因（阻塞时）。
- `cases/<tag>.json`：idle/walk/run/jump/land 逐案例状态。
- `frames/idle-front-<n>.png` + `.json`：同相机重复帧及相机/后端/物理采样元数据。
- `events.json`：腾空帧、峰值高度、落地记录。
- `run-manifest.json`：环境、工程摘要、里程碑、案例、重复帧、事件与校验项。
- `collect.log`：采集过程日志。

采集驱动复用 `game/server.mjs` / `tools/gamecheck.mjs` 的生命周期思路，但**独立端口、独立目录**，不修改 `game/` 与 `tools/`。

### 4.3 事后分析

```bash
# 运动/物理证据校验（读 run-manifest.json）
python3 tests/baseline/py/check_motion.py --run-manifest work/studio-runs/baseline-001/run-manifest.json

# 两张同相机 PNG 对比（差异图 + 指标 JSON）
python3 tests/baseline/py/compare_png.py \
  --a work/studio-runs/baseline-001/frames/idle-front-1.png \
  --b work/studio-runs/baseline-001/frames/idle-front-2.png \
  --out-dir work/studio-runs/baseline-001/compare

# 汇总脱敏摘要
python3 tests/baseline/py/summarize.py --run-dir work/studio-runs/baseline-001
```

退出码：对比 0=可比 / 3=尺寸不一致；运动校验 0=通过 / 4=有失败项；其余 1=意外错误。

## 5. Windows 真机复跑步骤

前提：Windows x64、支持 AVX2 的 CPU、已按 `docs/ASSETS.md` 安装并接受条款的 Epic 人体资源与 Companion；硬件加速 Chrome 或 Edge；64 位 Python 3.10+。

1. **取代码**（带子模块）：
   ```powershell
   git clone --recurse-submodules https://github.com/bear20252026/AI-3D-Studio.git
   cd AI-3D-Studio
   git worktree add -b m1/02-baseline ../studio-02 origin/main
   cd ../studio-02
   git submodule update --init --recursive
   git checkout b68b447
   ```
2. **装原版依赖**：
   ```powershell
   cd humanoit; npm ci; cd ..
   python -m pip install -r vendor/ThreadFit/ThreadFit/requirements.txt
   ```
   若资源不在默认目录，显式设置 `HUMANOIT_PACKAGES_ROOT`、`HUMANOIT_EPIC_ROOT`。
3. **先跑探测**确认就绪：
   ```powershell
   node tests/baseline/node/probe-env.mjs
   ```
4. **采集基线**：
   ```powershell
   node tests/baseline/node/collect.mjs --run-id baseline-001 --browser chrome
   ```
5. **分析与汇总**：
   ```powershell
   python3 tests/baseline/py/check_motion.py --run-manifest work/studio-runs/baseline-001/run-manifest.json
   python3 tests/baseline/py/summarize.py --run-dir work/studio-runs/baseline-001
   ```
6. 复核 `run-manifest.json` 的 `checks`：所有网格有限、动漫脸激活、人体顶点跨案例稳定、腾空帧已捕获、落地已记录。

## 6. 给 M1-07 的交接接口

### 6.1 同相机原版图

- 采集产物：`frames/idle-front-<n>.png`，配套 `frames/idle-front-<n>.json`。
- 帧 JSON 字段：
  - `session`：`generation`（会话代次）、`pageId`；
  - `project`：`path` / `bytes` / `sha256`；
  - `camera`：`yaw` / `pitch` / `dist` / `focus` / `fov` / `position`；
  - `output`：`width` / `height`；
  - `render`：`backend`（GPU 字符串）、`lighting`（`garden-scene`）、`studioOnly`；
  - `physics`：`sampleTime` / `ticks` / `contactSteps` / `clothCount`；
  - `image`：`path`（相对）/ `bytes` / `sha256`。
- 光照区分：游戏内帧使用花园场景光照（雾/半球光，见 `game/play.mjs`）；工作室光照静态图由 `tools/render.mjs` 单独产出，**不得混入本系列**做像素对照。

### 6.2 位移与物理基准

- 逐案例 `cases/<tag>.json`：`action`、`frame`、`fps`、`speed`、`x/y/z`、`vy`、`physics.{ticks,ms,peak,steps,count}`、`contact.{steps,peak,ms,count,impulses,residualMm}`、`body`、`display`、`bones`、`finite`、`active`。
- 事件 `events.json`：`peakHeight`（腾空峰值高度）、`airFrame`（腾空帧文件）、`land.{y,speed,action}`（落地记录）。
- A2 判定口径（对齐 `tools/gametest.mjs`）：walk 速度 >1 且纵深较 idle 后退 >0.25；run 速度 > walk+1；跳高 >0.3；落地 y=0 且速度 <0.05；idle→run 期间布料 ticks 与接触 steps 推进；全部网格有限。

### 6.3 波动范围与容差

- 同一机器、同一硬件、同分辨率与角色配置下，用 `compare_png.py` 比较重复帧（第 1 张 vs 第 n 张），取 `mean_abs_diff_overall`、`max_abs_diff_overall`、`changed_pixel_ratio`、`changed_bbox` 作为同相机重绘波动范围。
- 硬件存在数值差异时，先用原版重复渲染测出波动区间，再设验收容差；**禁止静默降分辨率、减面、停物理或换写实头达标**（docs/M1-RUST.md A4）。

### 6.4 脱敏指标字段

`py/summarize.py` 产出的 `baseline-summary.json` 已脱敏：只保留仓库相对路径、文件摘要与数值，不含本机账号、私有路径与凭据。07 可直接消费其中 `cases`、`events`、`repeats`、`imageComparison`、`motionCheck`、`checks` 字段。

### 6.5 A4 计数复核入口

真机复跑后，在 `run-manifest.json` 的案例上核对：层数 24、附加骨骼 71、人体顶点 54,412、显示附件顶点 225,638（原装配装）、布料控制点 3,290（原装配装）。本次仅完成静态侧核对，运行时计数待真机确认。

## 7. 给 M1-11 的帧交接（窗口显示成本对照）

> 用途边界：这批离线帧**只用于 M1-11（Jian vs egui）两个窗口的显示/回读/传输成本对照**。它们来自仓库已发布的历史原图，**不是本次实测画面，不是运动证据，也不是实机帧率证据**；同一图源被复用到多个帧号/时间戳，仅用于慢消费者与重连路径测试。

### 7.1 帧契约（`studio-handoff-frame/v1`）

| 字段 | 约定 |
| --- | --- |
| 像素格式 | **RGBA8**，每像素 4 字节，通道顺序 R,G,B,A |
| 布局 | 行优先（row-major），自上而下；字节数 = `width × height × 4` |
| 色彩空间 | **sRGB**；导出时不做 gamma 或色彩空间转换 |
| 解码（Python） | `numpy.frombuffer(raw, dtype=np.uint8).reshape(height, width, 4)` |
| 帧号 | 整数 `frameNumber`（样本固定 1/2/3；真机帧取 `game.g.frames`） |
| 时间戳 | `timestampUtc`（ISO-8601 UTC）+ `monotonicSeconds`（单调秒） |
| 加载阶段 | `stage`：`physics_ready` / `running` 等里程碑 |
| 动作状态 | `action`（样本元数据，`metadataOnly=true`；真机帧取 `game.g.action`） |

### 7.2 本次生成的离线样例（历史发布图，非本次实测）

| 帧号 | UTC 时间戳 | 单调秒 | 阶段 | 动作 | 尺寸 | 字节数 | RGBA8 SHA-256 | 来源 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1 | 2026-12-21T06:00:00.000Z | 0.0 | physics_ready | idle | 1840×2392 | 17,605,120 | `d34a1e969a25bc708615ee21840d3d2789db5d5df4f592825c6503d31ddac577` | `output/Lilia-Contact-views/front.png` |
| 2 | 2026-12-21T06:00:01.000Z | 1.0 | running | idle | 1840×2392 | 17,605,120 | `d34a1e969a25bc708615ee21840d3d2789db5d5df4f592825c6503d31ddac577` | `output/Lilia-Contact-views/front.png`（复用） |
| 3 | 2026-12-21T06:00:02.000Z | 2.0 | running | idle | 1340×830 | 4,448,800 | `2d12dbdb739de809e2d1654a4cc41f7f3f14acb997f2f15a2055872b6292f09a` | `output/Garden-check/portrait.png` |

- **入库边界**：raw RGBA8 是约 38 MiB 的二进制，**不提交进仓库**（仓库只留脚本、清单、小元数据与脱敏指标）。脚本默认把 raw 写到被根 `.gitignore` 忽略的独立运行目录 `work/studio-runs/handoff-frames/frame-####.rgba8`；`tests/baseline/.gitignore` 另兜底忽略 `*.rgba8`。
- 已入库的小元数据：`tests/baseline/handoff/frames/frame-####.json`（宽高、格式、色彩空间、帧号、时间戳、动作、字节数、SHA-256、来源路径与源 SHA-256）；汇总清单 `tests/baseline/handoff/manifest.json`。元数据里的 `frameFile` 指向被忽略的 raw 相对路径，`committedToRepo=false`。
- 文件系统上当前保留的 raw（供 #11 直接读取，被 gitignore、不入库）：
  - `work/studio-runs/handoff-frames/frame-0001.rgba8` — 17,605,120 B，SHA-256 `d34a1e969a25bc708615ee21840d3d2789db5d5df4f592825c6503d31ddac577`
  - `work/studio-runs/handoff-frames/frame-0002.rgba8` — 17,605,120 B，SHA-256 `d34a1e969a25bc708615ee21840d3d2789db5d5df4f592825c6503d31ddac577`
  - `work/studio-runs/handoff-frames/frame-0003.rgba8` — 4,448,800 B，SHA-256 `2d12dbdb739de809e2d1654a4cc41f7f3f14acb997f2f15a2055872b6292f09a`
- 复现命令（raw 被删时按此重新生成）：
  ```bash
  python3 tests/baseline/py/make_handoff_frames.py
  ```
  脚本会重新解码原图、写 raw RGBA8 到 `work/studio-runs/handoff-frames/`、做回读逐字节校验，并刷新 `evidence/handoff-frames.json` / `.txt`。可选参数 `--frames-dir/--meta-dir/--evidence-dir/--repo` 覆盖输出位置。

### 7.3 真机基准完成后如何导出真实帧（同一契约）

Windows 真机基线采集产出原尺寸 PNG 后，按同一格式导出 RGBA8 raw：解码 PNG → RGBA8 行优先字节；字段映射：`frameNumber=game.g.frames`、`timestampUtc`=物理采样时刻的 ISO-8601 UTC、`monotonicSeconds=game.g.time`、`stage`=采集里程碑、`action=game.g.action`、`size`=渲染输出宽高、`colorSpace=sRGB`、`source`=真机帧文件路径与 SHA-256。**真实帧保持原分辨率，不得为交接降采样。**

### 7.4 基准测量注意事项

- 测窗口显示/回读成本时，**错开其他 GPU 负载**（同一显卡上不并行重型渲染或其他任务），避免把别人的负载计入基准。
- 对照动作保留**未参与调优的动作**片段；样本帧动作字段仅作元数据，不代表实测运动序列。

## 8. 未测项清单（本次 Linux 环境）

1. 未在本机启动原版 Humanoit 游戏（缺 Epic 授权资产、缺 node_modules、无 Chrome/Edge 硬件浏览器）。
2. 未采集本次实测的同相机原版 PNG、冷启动阶段时间点（材质/首次绘制/物理就绪）、走跑跳位移、布料 ticks、接触 steps、腾空与落地事件。
3. 未做同相机重复出图的像素波动范围测量与容差标定。
4. 54,412 人体顶点、225,638 显示附件顶点、3,290 布料控制点、71 根附加骨骼未在本次运行时复核，仅与历史发布记录交叉核对。
5. 长时间运行、断连重连、进程残留与 30 分钟内存趋势属于 M1-03/04/07/09 范围，本任务未覆盖。
6. 给 #11 的交接帧为历史原图离线解码样例；真机原尺寸 RGBA8 帧待 Windows 基线完成后按 §7.3 同一契约导出，本次未产出真实原版运行帧。

## 9. 证据文件清单

- `tests/baseline/evidence/env-probe.json` — 本次环境探测完整结果与 blockers。
- `tests/baseline/evidence/static-check.json` — 工程/wardrobe/qa.json/发布图片静态核对结构化结果。
- `tests/baseline/evidence/static-check.txt` — 上述核对的人类可读摘要。
- `tests/baseline/evidence/run-blocked/blocked.json` — 阻塞记录（含 blockers 与“无本次实测画面/指标”声明）。
- `tests/baseline/evidence/run-blocked/env.json` — 阻塞运行时保存的探测副本。
- `tests/baseline/evidence/run-blocked/collect.log` — 采集驱动阻塞退出的真实日志。
- `tests/baseline/evidence/run-blocked/baseline-summary.json` / `.txt` — 阻塞状态下的脱敏汇总。
- `tests/baseline/evidence/handoff-frames.json` / `.txt` — #11 离线帧样例的尺寸、字节数与 SHA-256 校验输出。
