# AGENTS.md · 协作与工程规则

本文件是仓库内 AI 代理（与人类提交者）共同遵守的工程约束。改动 Rust 代码、
Cargo 清单、CI 或目录结构前先读本文件；与 `docs/PLAN.md`、`docs/TASKS.md`
冲突时，以本文件的结构性约束为准，产品范围以任务表为准。

## 1. Crate 依赖 DAG（严格，禁止反向依赖）

目标分层依赖方向（叶子在上，宿主 / 窗口在下）：

```text
studio-protocol
   └─ studio-scene
        ├─ studio-render
        └─ studio-physics
             ├─ studio-host
             └─ studio-viewer
```

规则：

- 下层 crate 只能依赖同层或上层 crate，**禁止**下层向上层反向依赖，
  也不允许循环依赖；`studio-protocol` 是叶子协议层，不得依赖任何宿主、
  窗口或平台 crate。
- 跨层复用先抽公共类型到 `studio-protocol` / `studio-scene`，不要把宿主
  类型塞进协议层。
- 当前仓库在 M1 阶段的 crate 命名（`studio-geometry`、`studio-revisions`、
  `studio-script` 等）是上述目标层的过渡形态；新 crate 必须按目标 DAG
  归位，归属不明先在 PR 描述中说明。
- `studio-platform` 提供进程指标、CJK 字体发现、沙箱后端抽象等跨平台
  基础设施，可被宿主 / 窗口 / 脚本层按需依赖，不反向依赖业务 crate。

## 2. 代码规模与拆分

- 单个源文件 **500 行软上限**；超过时按职责拆模块（参考 `studio-host`
  的 `rpc / lifecycle / events / state / bootstrap` 拆分）。
- 拆分只做职责搬迁，**不改变协议、路由、方法签名与对外行为**；行为变更
  必须单独说明并补测试。
- 模块职责单一：RPC 分发、生命周期 / 会话、事件循环、启动引导不得混在
  同一文件。

## 3. 生产代码零 unwrap / panic

- 生产代码（`crates/**/src`）**禁止**新增 `unwrap()`、`expect()`、
  `panic!`、`unreachable!`、`unimplemented!`；锁中毒必须显式处理
  （推荐 `parking_lot::Mutex`，非中毒锁；或 `std::sync::Mutex` 时
  匹配 `Err` 分支走错误路径）。
- 错误必须沿 `Result` 向上传递并给出可读原因；不得用 panic 毒化把
  `studiod` 拖垮。
- 例外仅限：`#[cfg(test)]` 测试代码、bench 主程序、以及已在本报告
  明确标注的存量代码；新改动涉及的文件不得新增 panic 路径。

## 4. CI 必须绿

- PR 合并前，CI 三项在 Linux / Windows / macOS 全部通过：
  1. `cargo fmt --check --all`
  2. `cargo clippy --workspace --exclude studio-viewer --all-targets -- -D warnings`
     与 `cargo clippy -p studio-viewer --all-targets -- -D warnings`
  3. `cargo test --workspace --exclude studio-viewer -- --test-threads=1`
     与 `cargo test -p studio-viewer --test viewer -- --test-threads=1`
- `studio-viewer`（egui/eframe）始终串行、单独运行，
  `CARGO_BUILD_JOBS=1`，不与其余工作区并行争抢资源。
- 提交前本地至少跑通所改 crate 的 `cargo check` 与对应测试；无法在
  本地平台验证的项必须在报告里标注证据等级。

## 5. Linux / Windows / macOS 规则

- 平台相关代码必须 `#[cfg(...)]` 门控；跨平台抽象（进程指标、字体发现、
  沙箱后端）放在 `studio-platform`，业务层只面向 trait。
- 指标 / 字体等返回值在非 Linux 平台也必须给出**真实值或明确回退值**，
  并在 `source` 字段标注来源（如 `procfs` / `win32` / `fallback-mach`），
  不得静默返回 0 而不留痕迹。
- 本环境主要在 Linux 验证；Windows / macOS 专有 API 代码可以先落地为
  `cfg` 门控实现，但必须：
  - 在代码注释与报告中写明「未在该平台真机编译 / 验证」；
  - 不得让未经验证的系统调用在半成品状态拖垮编译；
  - 预留可替换的 trait 边界，便于真机补齐。
- 测试中用到 Unix socket / Unix 命名管道的用例必须 `#[cfg(unix)]`，
  Windows 用例按平台分支另写或占位并标注。

## 6. 许可边界

- 仓库原生 MIT 代码不得与 GPL / 受限上游代码混编在同一可分发产物中。
- GPL / 受限来源（Humanoit、ThreadFit 等子模块及对应素材）只能保留在
  **独立目录**（子模块路径、`vendor/`、`references/`、`output/` 等），
  原生 Rust crate 不得 `include!` / `include_bytes!` 引入这些目录内的
  受限文件。
- 新增第三方依赖必须在 `docs/ASSETS.md` / `notices/` 登记来源与许可；
  许可证冲突时先停下来确认，不要合并。

## 7. 受保护内容

- 不得修改 `SHA256SUMS.txt`、`docs/TASKS.md`、`output/Lilia-Contact.humanoit`
  及子模块版本指针；`python3 scripts/verify.py` 必须保持 PASS。
- 不关闭历史 M1 issue，不虚报完成度；遗留项在 `docs/reports/` 报告中
  如实核对。
