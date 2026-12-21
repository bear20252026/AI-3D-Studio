# M1-11 viewer-lab · Jian 与 egui/eframe 同条件观察窗口对照

对应 Issue #11、分支 `m1/11-viewer-lab`。在一个**独立 Cargo 工作区**内做两个最小
桌面窗口，消费同一份离线 RGBA 帧与状态标签，对照窗口显示开销、保真与生命周期。

> **诚实边界（务必先读）**
> 本实验的输入是离线静态帧，只用于**窗口显示 / 交互开销 / 保真 / 生命周期**对照。
> 它**不是**角色运动证据、原版真实帧率证据，也**不构成 A1–A6 验收**。真实连续画面、
> 断连重连、30 分钟浸泡与进程树复测属于 #7/#8/#9。本环境无硬件 GPU，帧时间来自
> llvmpipe/Mesa 类软件渲染，**不得**读作目标设备帧率。

## 固定版本与依赖方式

- OP Studio 检出：`refs/op-studio` @ `17fce0da52bb8492b5b472f90f0ba67837bcfbe0`
- `vendor/jian` @ `62ed0b8ff0cd85c69809122e9257254967fe80f7`
- `vendor/casement` @ `ffdd672cbda3abe5cd78d056fb75683f2a74f7fe`
- eframe / egui `0.38.1`，winit `0.30.13`，wgpu `29.0.4`（见 `Cargo.lock`）
- Jian 上游源码**不复制进本仓库**；`viewers/jian-viewer/Cargo.toml` 以 `path` 依赖指向
  本机固定提交的 `refs/op-studio/vendor/jian`。两个实验均**不改主工作区依赖**，后续正式
  引入需单独评审。

## 目录

```
viewer-lab/
  Cargo.toml / Cargo.lock      独立工作区清单与锁文件（不写主仓库根 Cargo）
  viewers/
    eframe-viewer/             egui/eframe 基线窗口
    jian-viewer/               Jian 最小窗口（path 依赖 vendor/jian）
  shared/
    PROTOCOL.md                共用输入 / 状态 / 生命周期约定
    manifest.json              帧清单 + 像素格式 / 色彩空间 / 来源摘要
    frames/<id>.rgba           原始 RGBA8（不入库，可由 gen_frames.py 重建）
    frames/<id>.png            归一化对照 PNG（小型，入库）
    frames/<id>.json           单帧元数据 + 来源与摘要
  scripts/
    env_probe.py               环境探测 → evidence/env.json
    gen_frames.py              由 output/ 历史发布图生成离线帧
    measure.py                 冷启 / 运行时指标采集（CPU/RSS/首帧/帧时间）
    lifecycle_check.py         关闭重开 / 进程释放 / 是否绑定 .op 会话
    build_meta.py              产物大小 / 依赖数 / 许可证 / 构建耗时
    aggregate.py               扫描 evidence/runs/ 合并每次记录为汇总 JSON/CSV
    verify.py                  提交前校验（PASS/FAIL）
  evidence/
    env.json                   环境快照
    build-meta.json            构建 / 依赖 / 许可证 / 产物元数据
    measure-summary-*.json/csv 每次冷启原始记录 + 汇总
    lifecycle.json             生命周期核对结果
    shots/*.png                窗口截图（小型）
    runs/<tag>-<viewer>-<n>/   每次运行 record.json + metrics.json
```

## 复现命令

```bash
# 0. 环境（Linux；图形会话走 Xvfb :99.0 1920x1080）
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_BUILD_JOBS=1 DISPLAY=:99.0
Xvfb :99.0 -screen 0 1920x1080x24 -ac +extension GLX +render &

# 1. 环境快照（只读，不构建不开窗）
python3 scripts/env_probe.py

# 2.（可选）由 output/ 历史发布图重建离线帧；manifest 已入库，一般无需重跑
python3 scripts/gen_frames.py

# 3. dev 构建（未优化 + 调试信息）
cargo build -p eframe-viewer
cargo build -p jian-viewer

# 4. 基线冷启 ×3（注入一次合成点击，记录首次输入反馈时点）
python3 scripts/measure.py --only eframe --runs 3 --duration 6 --tag baseline --click

# 5. 慢消费者注入（每帧额外 sleep --slow 毫秒）
python3 scripts/measure.py --only eframe --runs 1 --duration 6 --slow 40 --tag slow --click

# 6. 关闭重开 / 资源释放核对
python3 scripts/lifecycle_check.py --only eframe

# 7. 合并每次运行记录为汇总 JSON/CSV
python3 scripts/aggregate.py

# 8. 构建 / 依赖 / 许可证 / 产物元数据
python3 scripts/build_meta.py

# 9. 提交前校验
python3 scripts/verify.py
```

`measure.py` 参数：`--runs N`、`--duration 秒`、`--slow 毫秒`、`--profile debug|release`、
`--only eframe,jian`、`--tag 标签`、`--click`（开窗后注入一次合成点击）。

## 输入帧生成

`gen_frames.py` 从 `output/Garden-check/{portrait,start,rear}.png` 三张历史发布参考图
转换：`RGBA8`、行优先、`W*H*4` 字节、sRGB；每帧来源路径与 SHA-256 记入
`manifest.json` 与 `<id>.json`。帧长边沿 1340px，低于本环境 llvmpipe 纹理上限 2048px。
`*.rgba` 为原始帧，**不入库**；`*.png` 为对照副本，小型入库。

## 指标字段（每次运行 record.json / metrics.json）

| 字段 | 含义 |
| --- | --- |
| `exit_code` | 进程退出码（0 = 正常退出） |
| `wall_s` | 从拉起进程到退出的墙钟时间 |
| `window_found_ms` | 轮询到 OS 窗口出现的时点（相对启动） |
| `first_interactive_ms` | 应用构造完成、可交互时点（相对启动） |
| `first_frame_ms` | 首帧进入 UI 绘制时点（相对启动） |
| `first_input_ms` | 首次输入被应用记录的时点（相对启动）；**非**点击到响应的延迟 |
| `frame_time_ms.median / p95` | 相邻帧间隔（ms）中位数 / P95；样本见 `samples` |
| `peak_rss_kib` | 运行期间峰值常驻内存（KiB，/proc 采样） |
| `peak_cpu_pct_one_core` | 采样峰值 CPU（100% = 占满一个核） |
| `frame_count` | 运行期间绘制帧数 |

## 边界与未测项

- 无硬件 GPU；GPU 占用未测量，渲染后端为软件渲染（llvmpipe/Mesa 类）。`glxinfo`
  未安装，无法取得确切 GL renderer 字符串。
- 首条输入反馈只记录“应用何时收到输入”，**未**单独测量点击到界面状态翻转的延迟。
- 截图级像素比对受窗口合成、偏移与裁剪影响，仅作辅助；字节级保真以应用直接读取
  `.rgba`（长度断言 + `from_rgba_unmultiplied`）为准。
- 未做网络断连重连、30 分钟内存趋势、进程树与第二套渲染场景的长时复测（#9 范围）。
- 页面/角色/ThreadFit 进程数不变性属于 #8/#9 验收，本实验仅核对本地进程在退出后释放。
