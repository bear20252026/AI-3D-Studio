# Phase 4 报告 · Blender addon 独立 GPL + 发布工程 + 旧 issue 核对 + 文档

- 工作树：独立 git worktree `rust-native-wt/release`，分支 `rust-native/release`，基线 `7fdc1ef`
- 日期：2026-12-23
- 范围（本 agent）：Issue #13 Phase 4 中**插件/发布工程/台账/文档**部分。
- 不在本范围（其他 agent 负责）：Rust 大重构、host 拆分、wgpu 渲染器、原生 ThreadFit FFI、studio-scene 加载器。本报告不声称这些已完成。

## 1. 交付物清单

### 1.1 Blender add-on（独立 GPL-3.0-or-later 目录）

目录：`integrations/blender-addon/`

| 路径 | 说明 |
| --- | --- |
| `studio_addon/__init__.py` | 注册入口；`bl_info`（Blender 4.0+）；plain-Python 下容忍无 `bpy` 以便单测 |
| `studio_addon/transport.py` | 协议 v1 NDJSON 客户端：端点解析（显式 > `STUDIO_ENDPOINT` > 发现文件 > 默认 socket/管道）、信封构建、Unix socket / Windows 命名管道往返、错误解码 |
| `studio_addon/scene_io.py` | 选中对象清单、glTF Binary / OBJ 导出、结果图片载入（`bpy` 延迟导入） |
| `studio_addon/operators.py` | `Connect to Host` / `Send to Blender` / `Pull from Blender` 三个操作器与侧栏面板 |
| `studio_addon/preferences.py` | 端点、实例、会话 ID、超时、导出格式偏好 |
| `blender_manifest.toml` | Blender 4.2+ 扩展清单（SPDX: GPL-3.0-or-later） |
| `LICENSE` | GPL-3.0-or-later 声明与许可边界说明（引用 GNU 官网全文） |
| `README.md` | 安装、使用、端点解析、协议信封、构建与测试、限制 |
| `scripts/build_addon.py` | 构建可分发 zip 到 `dist/`（git 忽略；不含测试与脚本本身） |
| `tests/` | `test_transport.py` / `test_scene_io.py` / `test_addon.py`（mock socket/管道、stub `bpy`） |

**许可边界**：该目录仅含 Python 集成代码与测试，不打包/内嵌/静态链接任何 `crates/` Rust crate、`sdk/` 或 `vendor/` 子模块；只通过公开协议 v1 IPC 与本地 `studiod` 通信。发布时作为单独 GPL asset。

### 1.2 发布工作流与打包脚本

| 路径 | 说明 |
| --- | --- |
| `.github/workflows/release.yml` | tag `v*` / workflow_dispatch 触发；ubuntu/windows/macos(ARM64) 矩阵构建；add-on 独立作业；tag 时创建 GitHub Release。未改动既有 `ci.yml` |
| `scripts/package_release.sh` | Linux/macOS 打包：stage 目录、核心二进制、可选 ThreadFit 动态库与 HDRI、tar.gz；macOS `.app` + best-effort `.dmg`；Linux AppImage 仅在工具链存在时尝试 |
| `scripts/package_release.ps1` | Windows 便携 zip；主机二进制接受 `studiod`/`studio-host` 两种命名；可选 Inno Setup 配置 |
| `installer/windows-installer.iss` | 可选 Windows installer 参考配置（CI 不构建） |
| `docs/release-notes-v0.1.0.md` | v0.1.0 草案说明：产物、二进制、可选组件、排除项、验证状态与回滚 |

工作流当前构建的 cargo 包：`studio-cli`（bin `studio`）、`studio-host`（当前 bin `studio-host`，计划改名 `studiod`）、`studio-viewer`（bin `studio-viewer`）。打包脚本两种主机二进制名都接受。

**排除项**：`examples/ac03/sample/` 资产集不进入任何发布归档；未评审的私有 Companion/Epic/Humanoit 资产、缓存与凭据不打包。

### 1.3 文档与台账

| 路径 | 说明 |
| --- | --- |
| `README.md` | 新增「Rust-native 架构与构建（Phase 4）」段落：workspace 概览、协议 v1 IPC、构建/测试命令、跨平台说明、Blender add-on 独立 GPL 边界；未重写既有内容 |
| `docs/reports/issue-reconciliation.md` | #1–#11 逐条核对：本地状态、证据等级、被 Option A 取代关系、建议关闭/保留；**未实际关闭或评论任何 issue** |
| `docs/reports/phase4-release.md` | 本报告 |

## 2. 本地测试结果（Linux 云主机，Python 3.12）

| 检查 | 命令 | 结果 |
| --- | --- | --- |
| 发布快照完整性（基线） | `python3 scripts/verify.py` | 371 条记录，0 不符（基线 `7fdc1ef` 复跑） |
| 发布快照完整性（本次改动后） | `python3 scripts/verify.py` | 371 条记录，**1 处不符：`README.md`** |
| Python SDK 单测 | `python3 -m unittest discover -s sdk/python/tests -v` | 9 项，OK（2 项跳过：`studio` 二进制未构建，属既有环境限制） |
| Blender add-on 单测 | `python3 -m unittest discover -s integrations/blender-addon/tests -v` | **29 项，全部 OK** |
| add-on 分发包 | `python3 integrations/blender-addon/scripts/build_addon.py` | 生成 `dist/ai3d-studio-blender-addon-0.1.0.zip`，8 个条目（4 个 Python 模块 + `__init__.py` + LICENSE + README + manifest），测试/脚本未入包 |
| shell 脚本语法 | `bash -n scripts/package_release.sh` | 通过 |
| 工作流 YAML 解析 | `yaml.safe_load(.github/workflows/release.yml)` | 通过，jobs：`build` / `blender-addon` / `publish-release` |

### 关于 `README.md` 快照不符的说明

按任务要求更新了 `README.md`（Rust-native 架构/构建/跨平台/add-on GPL 边界段落）。`README.md` 同时被 `SHA256SUMS.txt` 保护；本任务**未修改** `SHA256SUMS.txt`，因此其快照哈希未刷新，`verify.py` 报告该 1 处不符。后续由集成人在评审通过后统一刷新保护清单哈希。除 `README.md` 外，其余受保护文件（`docs/TASKS.md`、`output/Lilia-Contact.humanoit`、子模块、Rust crates）均未改动。

## 3. add-on 实现要点与边界

- **协议信封**：`{protocol_version:1, request_id, method, session_id?, params}`，单行 NDJSON；响应 `ok:true` 带 `result`，`ok:false` 带 `error:{code,message,details}`。与 `crates/studio-transport/src/lib.rs`、`crates/studio-cli/src/endpoint.rs`、`sdk/python/ai3d_studio/client.py` 规则对齐。
- **端点解析**：显式偏好 > `STUDIO_ENDPOINT` > 发现文件 `<runtime>/<instance>.json`（`endpoint` 字段）> 默认 Unix `<runtime>/<instance>.sock` / Windows 命名管道 `\\.\pipe\ai3d-studio-<sanitized-user>-<instance>`。运行目录规则与 CLI/SDK 一致。
- **Send**：收集选中对象清单（名称/类型/顶点/多边形/材质），导出 `.glb` 或 `.obj` 到运行目录临时区，再以 `send_objects` 方法发送清单与导出路径。
- **Pull**：有会话 ID 时先 `capture` 再按 `task_id` 取 `result`；否则直接 `result`；结果中提取图片路径并载入 Blender。
- **主机侧导入端点**：`send_objects` 的服务端落库/场景同步属于 Phase 4 后续接线；add-on 当前发送稳定的协议 v1 信封并完成本地导出与结果拉取，未声称主机已支持该方法。

## 4. 未完成 / 未验证项

1. **GitHub Actions 未实跑**：`release.yml` 与打包脚本在本地仅做语法/YAML 校验；未在 ubuntu/windows/macos runner 上真实构建、打包或创建 Release。Windows `package_release.ps1` 未在 Linux 执行。
2. **真实 Blender 未运行**：add-on 仅由 plain-Python 单测（mock socket/管道、stub `bpy`）覆盖；未在安装 Blender 4.x 的环境中加载操作器、导出资产或拉取图片。
3. **ThreadFit 动态库 / studio HDRI 未打包**：FFI crate 与 HDRI 资源由其他工作流提供；脚本在产物存在时才捆绑，缺失时记录警告。
4. **安装包产物未验证**：Windows 便携 zip、macOS `.app/.dmg`、Linux `.tar.gz`/AppImage 的真实可安装性与启动行为未在对应 OS 上验证；Inno Setup installer 仅为参考配置。
5. **Rust 核心未构建/未测**：本阶段未运行 `cargo build` / `cargo test`；SDK 两项跳过测试依赖 `studio` 二进制。Rust 重构、wgpu 视口、原生加载器、物理 FFI 属其他 agent 范围。
6. **Issue 处置未执行**：`issue-reconciliation.md` 仅给出关闭/保留建议；未调用任何 GitHub issue 写接口，最终由主 agent 决定。
7. **快照哈希待刷新**：`README.md` 改动后 `SHA256SUMS.txt` 需在评审后由集成人更新（本任务禁止改动该保护文件）。

## 5. 受保护内容核对

- 未修改：`SHA256SUMS.txt`、`docs/TASKS.md`、`output/Lilia-Contact.humanoit`、`.gitmodules` 与子模块、`crates/` 下任何 Rust crate、`sdk/python/` 既有代码。
- 未运行全仓 `cargo fmt`；未触碰 `work/`、`output/`、`references/`、`resources/` 下受忽略内容。
- 本次新增/改动文件清单见 `git status`（提交前工作树应干净）。
