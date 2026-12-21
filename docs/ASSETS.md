# 资源获取、许可与校验

[首页](../README.md) · [技术计划](PLAN.md) · [逐文件清单](../resources/manifest.json) · [发布快照校验](../SHA256SUMS.txt)

本仓库发布项目素材、原型、制作过程和可随附资源。各组件保留自己的许可。请分别核对工程、原画、模型、贴图和导出物的使用范围。仓库公开可读，未为全部内容统一授予 MIT 许可。

## 1. 已提交的内容

| 目录或文件 | 范围 | 来源与说明 |
| --- | --- | --- |
| [references](../references/) | 20 张原始 JPG，共 19 份不同内容 | 按项目提供者指定的文件名保存，保留生成标识。两份 1797491131200 图片相同。未额外授予原画再许可 |
| [output](../output/) 与 [work](../work/) | 4 个输出工程、17 个历史草稿、引导线、附属骨骼、服装数据、检测报告、预览和制作包 | 主工程内含 5 张裁剪参考图。角色的基础人体、原版运行时和游戏动态数据分别装载 |
| [Soft Porcelain](../resources/Addons/skin/porcelain/) | 3 张 2048 × 2048 PNG | Humanoit，随附 [MIT 许可](../notices/Humanoit.txt)。霜翎主工程原先选择程序化皮肤 |
| [Sora 05](../resources/Addons/faces/sora-05.face) 和 [Shadow Blonde](../resources/Addons/hairstyles/shadow-blonde.hair) | 脸型、发型及[配套预览](../resources/Addons/hairstyles/shadow-blonde.jpg)共 3 份原件 | Humanoit Content Library v1。使用前请阅读并同意适用条款，见[来源与镜像范围](../notices/Humanoit-Content.md) |
| [面部骨骼图谱](../resources/Addons/anatomy/) | 经 Humanoit 转换的 atlas.json | BodyParts3D，© The Database Center for Life Science，[CC BY 4.0 署名、来源及变更记录](../notices/BodyParts3D.txt) |
| [MediaPipe](../resources/MediaPipe/) | 人脸与姿态模型各一个，保持原始文件字节 | [模型来源和 Apache 2.0 许可](../notices/MediaPipe.txt) |
| [Humanoit](https://github.com/azakhary/humanoit/tree/29ef3b4d429ff6211194d36fe369158e784d0e1c) | Git 子模块，原版代码及文档 | [上游许可范围](https://github.com/azakhary/humanoit/blob/29ef3b4d429ff6211194d36fe369158e784d0e1c/LICENSES.md)及 [MIT 文本](../notices/Humanoit.txt) |
| [ThreadFit](https://github.com/ycwdjb599-hub/ThreadFit/tree/86bfe66fdc68c14f5b1c242f3240ece11d40c523/ThreadFit) | Git 子模块，采用其 ThreadFit 子目录内的原生运行时 | [MIT 许可](../notices/ThreadFit.txt)。上游示例另见该项目自带的说明 |

原始 JPG 中，`1797490173195.jpg` 用作正、侧、背面图，`1797491127318.jpg` 用作面部参考。[导入脚本](../tools/references.mjs)记录了裁剪与定位参数。Blender 审计截图的发布副本移除了文件信息中的本机绝对路径，像素未改动。

## 2. 通过原版 Companion 获取

固定版本的 [安装指南](https://github.com/azakhary/humanoit/blob/29ef3b4d429ff6211194d36fe369158e784d0e1c/docs/companion.md) 和 [资源目录](https://github.com/azakhary/humanoit/blob/29ef3b4d429ff6211194d36fe369158e784d0e1c/docs/packages.md) 优先于其他版本教程。

1. 使用带子模块的完整克隆。在仓库根目录执行下列 PowerShell 命令。
2. 在原版编辑器中打开 **Settings → Integrations → Packages → Set up editor files**。按官方流程安装或连接本机 Companion，核对来源、阅读适用条款。只在接受条款后下载。
3. 因为角色资源存放在本机，其他电脑要重复安装步骤。保留 Companion 的私有目录，不要复制到仓库。安装完成后重新打开编辑器，另开终端校验。
4. **Sora 05** 和 **Shadow Blonde · Layered Waves** 已在本仓库镜像，霜翎原型无需这两项。仓库中的原件和 Companion 已安装资源分别管理。原版编辑器仍可从 Humanoit Content Library 获取。Studio 的随包识别和首次确认流程见[开发规划](RESOURCE-PLAN.md)。

```powershell
git submodule update --init --recursive
Set-Location -LiteralPath .\humanoit
npm ci
npm run dev
```

在另一个从仓库根目录打开的 PowerShell 窗口运行以下检查。

```powershell
npm --prefix humanoit run packages:check
python scripts/verify.py --packages "$HOME\Humanoit\PrivateAssets\Companion\Packages"
```

本地若使用自定义安装位置，请把上面的路径改为实际的包目录，并设置 `HUMANOIT_PACKAGES_ROOT`。使用自行准备的已授权资源时，`HUMANOIT_EPIC_ROOT` 应指向包含 Runtime 的有效目录。原型中出现的 QA 缓存路径是开发机的历史默认值。不要新建空目录假装已完成安装。

### 哪些文件只留本地

| 项目 | 数量 | 清单标记和处理方式 |
| --- | ---: | --- |
| Epic 角色必需资源 | 15 | `companion`，通过原版安装器下载并转换。详见[随版本提供的条款](../notices/Unreal-Engine.txt)、[OpenRigLogic](../notices/OpenRigLogic.txt) 和[上游授权说明](https://github.com/azakhary/humanoit/blob/29ef3b4d429ff6211194d36fe369158e784d0e1c/public/licenses/index.html) |
| Skin Detail 2K、Athletic | 9 + 1 | `optional-not-installed`，本次原型未安装。仅在取得对应授权文件后按固定版本的资源指南导入 |
| 含角色底模的 GLB 与 Blender 导出 | 3 + 2 | `local-export`，保留报告和本机历史摘要，按下面的说明自行生成 |

Epic 原始包、转换缓存、原始人体及骨骼提取中间件、机器凭据、服务日志和构建缓存均不在发布副本中。若要进一步对外分发导出物，应独立核对适用条款。接受本机使用或导出条款不会自动替代再分发审查。

## 3. 本地复核 Blender 导入

游戏和原版无头渲染不需要 Blender。这里只用于复查历史导入差异。

1. 用固定版本 Humanoit 打开 `output/Lilia-Contact.humanoit`，在本机阅读原版导出条款并自行决定是否接受。仅在获得所需许可后使用原版导出功能。
2. 把当前姿态 GLB 保存为 `output/Blender-audit/Lilia-Posed.glb`，完整动画骨架 GLB 保存为 `Lilia-FullRig.glb`。另做一次关闭服装且隐藏所有穿戴层的当前姿态导出，保存为 `Lilia-BodyCheck.glb`。可查阅[当时的导出步骤](../tools/transfer/export.mjs)。
3. 若要重做导入，使用 Blender 自带 glTF 导入器。历史测试使用 Blender 5.2.2。以下命令要求 Blender 已加入 PATH，且目标文件不存在。建议使用工作副本，部分测试会重写同名报告。

```powershell
blender --background --factory-startup --python-exit-code 1 --python tools/transfer/import.py -- Posed
blender --background --factory-startup --python-exit-code 1 --python tools/transfer/import.py -- FullRig
```

导出文件摘要仅识别历史样本。不同工具版本、时间及元数据可能导致重新导出的文件摘要不同。比较拓扑、坐标、贴图、形态键和关节测试时参考[历史报告](../output/Blender-audit/)与[测试脚本](../tools/transfer/)。

## 4. 如何核对文件

- `python scripts/verify.py` 离线核对发布快照、随附资源和主工程结构，不安装软件或访问网络。需要 Python 3.10 以上。原型重渲染可能会改写快照中的输出文件，建议在全新克隆中验证。
- [SHA256SUMS.txt](../SHA256SUMS.txt) 包含仓库发布文件，排除清单本身和两个由 Git 固定提交号的子模块。运行 `git submodule status` 查看实际检出版本。
- [resources/manifest.json](../resources/manifest.json) 记录 39 个资源或本机导出文件的路径、字节数、SHA-256、来源分组及分发方式。`included` 对应仓库随附的 9 个文件。另见 [Epic 官方来源清单](../resources/epic-sources.json)。
- `acceptedLegacy` 是该版本上游明列的兼容摘要。原型实际使用的 `Runtime/epic/form-v1.bin` 符合兼容条目，见 `verifiedLocalSha256`。检查器核对仓库的三份镜像原件。使用 `--packages` 时还核对 15 个本机角色必需文件，缺少必需项会返回失败。

