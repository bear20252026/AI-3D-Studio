# AI 3D Studio · 霜翎

从参考原画到可运动的三维角色。这个仓库保存霜翎的建模代码、原版 Humanoit 工程、实时布料原型、验证记录，以及面向 AI 的三维创作系统开发计划。


## Rust-Native 架构（v0.1.0 开发线）

项目正在按 [Issue #13](https://github.com/bear20252026/AI-3D-Studio/issues/13) 从浏览器原型迁移到 Rust 原生架构（Option A），核心链路为：

```text
studio-cli / MCP / Python SDK        studio-viewer (eframe + wgpu)
             │                                  │
             └──────────────► studio-host ◄─────┘
                      (Single-Writer Core)
             ┌───────────────┼───────────────┐
             ▼               ▼               ▼
       studio-scene    studio-render    studio-physics
   (.humanoit/.glb/    (wgpu WGSL PBR/   (ThreadFit C++17 FFI,
    USD + mmap cache)   headless/presets)  physics thread + ring)
```

- `crates/studio-scene`：原生 `.humanoit` / `.glb` / OpenUSD 加载、SHA-256 `.studio-cache` mmap 缓存与分阶段进度；旧 `studio-project` 保留兼容。
- `crates/studio-render`：wgpu 窗口/无头渲染核心，WGSL-only，支持 Studio PBR / Clay Matcap / Wireframe / Cloth Collision Heatmap、ACES 与 MSAA。
- `crates/studio-physics`：`vendor/ThreadFit` 固定到 `0.4.0-rc.6`（`67181f6`）的跨平台 C++17 FFI 封装；Linux `.so` 已实测构建，Windows/macOS 目标见发布工作流说明。
- `crates/studio-platform` / `studio-transport`：进程指标、CJK 字体发现、`SandboxBackend` 与 Unix socket / Windows named pipe 传输。
- `integrations/blender-addon/`：独立 GPL-3.0-or-later Blender 插件（Send/Pull），不链接、不拷入任何 Rust crate；Rust 代码保持宽松许可边界。

本地校验与测试（Linux，4GB 内存建议串行）：

```bash
python3 scripts/verify.py
CARGO_BUILD_JOBS=1 cargo clippy --workspace --exclude studio-viewer --all-targets -- -D warnings
CARGO_BUILD_JOBS=1 cargo test --workspace --exclude studio-viewer -- --test-threads=1
CARGO_BUILD_JOBS=1 cargo test -p studio-viewer --test viewer -- --test-threads=1
python3 -m unittest discover -s sdk/python/tests -v
node --test tests/worker/protocol.test.mjs
```

架构约束、500 行软上限、生产代码零 unwrap 与三平台 CI 规则见 [AGENTS.md](AGENTS.md)；阶段实测报告见 `docs/reports/phase0-rust-native.md` 至 `phase4-release.md`。Windows/macOS 真机实测状态以这些报告为准，不把 Linux 测试或模拟结果当作真机验收。

[技术方案与里程碑](docs/PLAN.md) · [制作教程](制作教程.md) · [资源获取和校验](docs/ASSETS.md) · [游戏操作](云上花庭-使用与开发.md) · [主工程](output/Lilia-Contact.humanoit)

**参与 Rust 开发**　[多 AI 任务表与分支分工](docs/TASKS.md) · [M1 常驻会话与验收](docs/M1-RUST.md) · [OP Studio 与 Jian 评估](docs/OP-STUDIO.md) · [11 个开源项目的源码索引](docs/RESEARCH.md) · [GitHub Issues](https://github.com/bear20252026/AI-3D-Studio/issues)

首轮有 6 项可并行。主线包括 [01 协议](https://github.com/bear20252026/AI-3D-Studio/issues/1)、[02 原型基线](https://github.com/bear20252026/AI-3D-Studio/issues/2)、[03 本机资源](https://github.com/bear20252026/AI-3D-Studio/issues/3) 和 [04 无头运行](https://github.com/bear20252026/AI-3D-Studio/issues/4)。另有两项独立实验，[10 OP Studio 模块解耦](https://github.com/bear20252026/AI-3D-Studio/issues/10) 和 [11 Jian 与 egui 对比](https://github.com/bear20252026/AI-3D-Studio/issues/11)。实验期间沿用原版 Humanoit 和 ThreadFit。第一轮集成要证明两个独立终端能操作同一个持续运动的霜翎场景，工程只加载一次。

> **可选资源镜像 · 原始发布方 Humanoit**　[Sora 05 脸型](resources/Addons/faces/sora-05.face) · [Shadow Blonde 发型](resources/Addons/hairstyles/shadow-blonde.hair) · [发型预览](resources/Addons/hairstyles/shadow-blonde.jpg)
>
> 这三份原始文件由 Humanoit 发布，适用独立内容条款。请在使用前阅读并同意[来源与许可说明](notices/Humanoit-Content.md)中的适用条款。Epic 人体资源需单独获取。[首次启动与用户确认方案](docs/RESOURCE-PLAN.md)处于规划阶段。

![霜翎在云上花庭中的原版动漫面部和翅膀](output/Garden-check/portrait.png)

| 正面与服装 | 翅膀和龙尾 | 游戏动作 |
| --- | --- | --- |
| ![正面](output/Lilia-Contact-views/front.png) | ![背面](output/Lilia-Contact-views/back.png) | ![跳跃](output/Garden-check/jump.png) |

[正面动作视频](output/Contact/front.mp4) · [背面动作视频](output/Contact/back.mp4) · [环绕视频](output/Lilia-Motion-orbit.mp4) · [更多游戏截图](output/Garden-check/)

## 当前能做什么

- 直接打开 [.humanoit 主工程](output/Lilia-Contact.humanoit)，使用 Humanoit 原版动漫外观和着色器。工程内保存 24 个穿戴层与 5 张裁剪参考图。
- 使用 [游戏原型](game/) 操作人物走、跑、跳、旋转镜头和换装。ThreadFit 负责已接入衣物的动态计算。头发、翼和尾的 71 根附加骨骼及碰撞数据在[独立目录](output/Contact/)中。
- 通过[原版无头渲染工具](tools/render.mjs)输出多视角图片，复核[碰撞实验](output/Contact/summary.json)、[动作测试](output/Garden-check/qa.json)和 [Blender 导入差异](output/Blender-audit/)。运行角色无需 Blender。

**开发阶段**　现有原型依赖原版浏览器运行环境。实际可见窗口曾出现加载卡顿和退出。固定动作的检测结果只覆盖该样本。稳定 30 FPS、任意动作零穿模、通用 AI 自主迭代、Rust 常驻核心及独立桌面窗口仍待验证或开发。详见[技术方案](docs/PLAN.md)。

## 获取与运行

### 1. 克隆并检查

Git 子模块分别锁定原版 Humanoit 和 ThreadFit。推荐在 Windows x64 上用 PowerShell 操作。只下载 GitHub 的 ZIP 会缺少子模块内容。离线校验需要 Python 3.10 以上。

```powershell
git clone --recurse-submodules https://github.com/bear20252026/AI-3D-Studio.git
Set-Location -LiteralPath .\AI-3D-Studio
python scripts/verify.py
git submodule status
```

### 2. 安装原版资源

按[资源获取说明](docs/ASSETS.md)安装 Node.js 依赖和原版 Companion，并在编辑器中准备必需的角色文件。历史原型使用 Node.js 24、硬件加速的 Chrome 或 Edge。先用原版编辑器打开 `output/Lilia-Contact.humanoit` 检查角色。

### 3. 运行云上花庭

需要支持 AVX2 的 CPU、64 位 Python、NumPy、Visual Studio C++ x64 工具和 Windows SDK。建议在 x64 开发者 PowerShell 中运行。原版资源和工程在克隆完成后仍分别管理。

```powershell
python -m pip install -r vendor/ThreadFit/ThreadFit/requirements.txt
.\game\build.cmd
.\Start-Garden.cmd
```

打开 [本机场景](http://127.0.0.1:5882/play/)。WASD 移动，Shift 奔跑，空格跳跃，拖动和滚轮控制镜头，C 换装，I 查看物理状态。使用 `Stop-Garden.cmd` 停止服务。更多细节见[使用与开发](云上花庭-使用与开发.md)。

### 4. 输出无头预览

```powershell
.\Render-Humanoit.cmd output\Lilia-Contact.humanoit front back face
```

脚本默认使用 Edge，可通过环境变量 `HUMANOIT_BROWSER=chrome` 选择 Chrome。渲染会更新对应视角的 PNG 和报告，建议先在未修改的克隆中完成文件校验。制作套件保留早期操作步骤，实际复现优先使用仓库根目录的最新版脚本。

## 从哪里开始读

| 目标 | 文件 |
| --- | --- |
| 对照原画 | [全部 20 张原始 JPG](references/) · [三视图](references/1797490173195.jpg) · [脸部](references/1797491127318.jpg) |
| 看制作过程 | [教程](制作教程.md) · [建模入口](tools/edition.mjs) · [服装](tools/couture.mjs) · [头发](tools/rig/silk.mjs) · [龙翼与尾](tools/dragon.mjs) |
| 查看工程版本 | [初版](output/Lilia-Dragon.humanoit) · [动态版](output/Lilia-Motion.humanoit) · [碰撞版](output/Lilia-Contact.humanoit) · [历史草稿](work/) |
| 复核动态行为 | [游戏代码](game/) · [附属物接触](tools/contact/) · [原生 C++ 接口](tools/contact/native/) · [性能采样](work/game/diagnose.json) |
| 获取历史制作套件 | [动态套件](output/Lilia-Motion-Kit.zip) · [碰撞套件](output/Lilia-Contact-Kit.zip) |
| 参与设计 | [AI 工作流、底层架构、验收与实施顺序](docs/PLAN.md) |

## 资源与许可

按文件来源分别管理许可，详见[资源与授权](docs/ASSETS.md)、[声明原文](notices/)和[资源清单](resources/manifest.json)。除上述三份镜像外，仓库还含 Soft Porcelain 三张皮肤图、BodyParts3D 面部图谱和 MediaPipe 两个模型。[Epic 官方资源地址清单](resources/epic-sources.json)只含来源及核验信息，人体底包和包含底模的 GLB、Blender 导出文件保留在本机。

[发布文件 SHA-256](SHA256SUMS.txt) · [上游 Humanoit](https://github.com/azakhary/humanoit/tree/29ef3b4d429ff6211194d36fe369158e784d0e1c) · [上游 ThreadFit](https://github.com/ycwdjb599-hub/ThreadFit/tree/86bfe66fdc68c14f5b1c242f3240ece11d40c523)

