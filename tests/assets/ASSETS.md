# M1-03 本机资源：检查、确认记录与缓存复用

对应 Issue #3。库代码位于 `crates/studio-host/src/assets/`，测试与样例位于本目录
`tests/assets/`。协议类型复用 `studio-protocol`（`ConsentRequirement`、
`AssetRequirement`、`ErrorBody`、`ErrorCode`）。

## 1. 安全边界（必须遵守）

- **检查阶段只读**：不下载、不挂载、不展示预览、不自动应用预设。
- **确认只能来自本机人工入口**：无头 / 非交互调用不能凭 `accepted_consents` 伪造
  用户接受；入参 ID 只与本机已记录的有效接受记录匹配，不匹配仍返回 `consent_required`。
- **确认前禁止联网**：不预取、不探测下载链接；不自行发明下载源，不允许任意 URL
  （对齐 `resources/epic-sources.json` 的 `policy`）。
- 授权资产原件不提交进仓库、不复制到 `out/`；测试只用临时目录中的小模拟文件。
- 对外报告不泄漏本机账号、私有绝对路径或凭据（`redact_paths` 默认开启，路径相对化）。

## 2. 确认项目录

| ID | 标题 | 发布者 | 必需 | 绑定 manifest 分组 / 分发 | 条款 |
| --- | --- | --- | --- | --- | --- |
| `epic-metahuman` | Epic Games · 角色基础数据 | Epic Games | 是 | `group=character`，`distribution=companion` | `notices/Unreal-Engine.txt` |
| `sora-05-face` | Humanoit · Sora 05 脸型 | Humanoit | 否 | `group=sora-05` | `notices/Humanoit-Content.md` |
| `shadow-blonde-hair` | Humanoit · Shadow Blonde 发型 | Humanoit | 否 | `group=shadow-blonde`（`.hair` + `.jpg` 成对校验） | `notices/Humanoit-Content.md` |

## 3. 库 API 摘要

### 3.1 配置 `AssetConfig`

```rust
pub struct AssetConfig {
    pub resources_dir: Option<PathBuf>,   // 仓库 resources/ 根（included 只读核对）
    pub notices_dir: Option<PathBuf>,       // 仓库 notices/ 根
    pub packages_root: Option<PathBuf>,     // Companion Packages 显式目录（最高优先级）
    pub epic_root: Option<PathBuf>,         // 授权 Epic 内容根（次优先级）
    pub state_dir: Option<PathBuf>,         // 确认状态目录（不进仓库）
    pub offline: bool,                      // 离线：准备阶段拒绝外部流程
    pub redact_paths: bool,                  // 报告路径脱敏 / 相对化（默认 true）
}
```

解析优先级：显式参数 > 环境变量 > 平台默认目录。

| 环境变量 | 作用 |
| --- | --- |
| `STUDIO_RESOURCES_DIR` | 覆盖 `resources/` 根 |
| `STUDIO_NOTICES_DIR` | 覆盖 `notices/` 根 |
| `HUMANOIT_PACKAGES_ROOT` | Companion Packages 目录 |
| `HUMANOIT_EPIC_ROOT` | 授权 Epic 内容根 |
| `STUDIO_STATE_DIR` | 覆盖本机状态目录（测试隔离用） |

Companion 默认目录：Windows `%USERPROFILE%\Humanoit\PrivateAssets\Companion\Packages`；
其他平台以 `$HOME/Humanoit/PrivateAssets/Companion/Packages` 对齐同一布局，另检索
`Companion/Cache` 候选。

### 3.2 检查 `check`

```rust
pub fn check(
    config: &AssetConfig,
    accepted_consents: &[String],
    store: &ConsentStore,
) -> Result<CheckReport, AssetError>
```

- `accepted_consents` 仅记录调用方本次声明的 ID；不构成确认。
- 核对语义对齐 `scripts/verify.py`：主记录与 `acceptedLegacy` 兼容记录均视为已验证；
  必需条目缺失 / 损坏进入 `missing_assets`，未确认项进入 `consent_required`。

`CheckReport`：

```rust
pub struct CheckReport {
    pub consents: Vec<ConsentStatus>,
    pub assets: Vec<AssetStatus>,
    pub outcome: CheckOutcome,
    pub totals: CheckTotals,
}

pub enum CheckOutcome {
    Ready,
    ConsentRequired { required: Vec<ConsentRequirement> },
    MissingAssets { missing: Vec<AssetRequirement> },
    Blocked { required: Vec<ConsentRequirement>, missing: Vec<AssetRequirement> },
}
```

`CheckReport::to_protocol_error()` 直接映射为协议 `ErrorBody`：
- `ConsentRequired` → `ErrorCode::ConsentRequired`（`details.required_consents`）；
- `MissingAssets` → `ErrorCode::MissingAssets`（`details.missing_assets`，含期望 / 实际
  大小与摘要、原因）；
- `Blocked` → `ConsentRequired`，同时携带两类细节。

`AssetState`：`Verified` / `VerifiedLegacy`（兼容版本）/ `Missing` / `Corrupted` /
`OptionalMissing`（可选项缺失，不阻塞）/ `LocalExport`（本机历史导出，不核对原件）/
`LocationUnknown`。

### 3.3 确认记录 `ConsentStore`

```rust
pub struct ConsentStore { /* records: BTreeMap<String, ConsentRecord> */ }

impl ConsentStore {
    pub fn load(config: &AssetConfig) -> Result<Self, AssetError>;
    pub fn save(&self, config: &AssetConfig) -> Result<(), AssetError>;
    pub fn record(&mut self, spec: &ConsentSpec, decision: ConsentDecision,
                  resource_version: &str, terms_digest: &str, recorded_by: &str);
    pub fn state_for(&self, id: &str, current_digest: &str) -> RecordState;
    pub fn is_valid_accepted(&self, id: &str, current_digest: &str) -> bool;
}

pub enum RecordState { Unknown, Accepted, Skipped, TermsChanged, RecordInvalid }
pub enum ConsentDecision { Accepted, Skipped }
```

记录字段：`id`、`user`（本机标识，不上报）、`resource_version`、`terms_digest`
（条款文件 SHA-256）、`terms_notice`、`decision`、`decided_at`（UTC RFC3339）、
`recorded_by`。条款摘要变化后旧记录为 `TermsChanged`，必须重新确认。

**状态文件位置规则**：`<state_dir>/consents.json`；`state_dir` 解析：
显式配置 > `STUDIO_STATE_DIR` > 平台用户配置目录：
- Windows：`%APPDATA%\AI-3D-Studio`
- macOS：`~/Library/Application Support/AI-3D-Studio`
- Linux：`$XDG_CONFIG_HOME/AI-3D-Studio`（缺省 `~/.config/AI-3D-Studio`）

状态文件不写入仓库。

### 3.4 准备 / 补齐 `prepare` / `ensure`

```rust
pub trait Provisioner: Send + Sync {
    fn provision(&self, entry: &ManifestEntry, staging_path: &Path,
                  ctx: &ProvisionContext) -> Result<(), ProvisionError>;
}

pub fn prepare(
    config: &AssetConfig,
    store: &ConsentStore,
    report: &CheckReport,
    provisioner: &dyn Provisioner,
    flights: &SingleFlight,
) -> Result<PrepareReport, AssetError>;

pub fn ensure(
    config: &AssetConfig,
    store: &ConsentStore,
    provisioner: &dyn Provisioner,
    flights: &SingleFlight,
) -> Result<(CheckReport, PrepareReport), AssetError>;
```

`PrepareReport`：`provisioned`（新补齐并校验通过）、`reused`（有效缓存复用，未重下
不重转）、`failed`（失败条目，旧版本保留）、`skipped_consent`（缺有效确认未进入准备）、
`provisioner_runs`（single-flight 合并后的实际执行次数）。

流程约束：
- 仅处理阻塞的必需条目；每项先校验本机确认有效，否则进入 `skipped_consent`；
- 离线模式直接返回 `OfflineUnavailable`；
- `SingleFlight` 按确认项 ID 合并并发请求，同一资源只执行一次；
- 原子 staging：写入 `<packages_root>/.staging/<id>/<rel>` → 校验大小 / 摘要（主记录
  或兼容记录）→ 校验通过后原子 `rename` 替换正式文件；失败清除暂存区，旧版本保留；
  中断后有效缓存不受影响；
- `DefaultProvisioner` 为占位实现：M1-03 不接入真实 Companion / 转换流程，任何补齐
  请求明确失败，不发起网络请求。真实流程由 M1-05 / 后续任务对接原版安装器。

### 3.5 人工确认入口

```rust
pub fn run_interactive_console(config: &AssetConfig) -> Result<InteractOutcome, AssetError>;
pub enum InteractOutcome { Applied { accepted: Vec<String>, skipped: Vec<String> }, SkippedAll }
```

- TTY 交互：逐项展示发布者 / 用途 / 版本 / 来源 / 条款 / 当前本机状态，`y` 接受、
  留空或 `n` 跳过；末尾「应用我的选择」写入本机记录，其他输入「暂时跳过」不落盘。
- 标准输入 / 输出任一不是 TTY → `AssetError::NotInteractive`，拒绝运行。

独立二进制（极薄壳，只调用上述函数）：
`crates/studio-host/src/bin/studio-asset-consent.rs`。退出码：0 成功 / 2 非 TTY 拒绝 /
1 其他错误。

### 3.6 状态视图（供 08）

```rust
pub fn status_view(config: &AssetConfig, store: &ConsentStore)
    -> Result<FirstRunStatus, AssetError>;
pub fn build_status(config: &AssetConfig, report: &CheckReport) -> FirstRunStatus;
```

样例：`tests/assets/first-run-status.json`（三项资源的 publisher、purpose、version、
source、terms、本地状态、required、confirmed、条目核对结果）。

## 4. 给 M1-05（host）的接线要点

1. `open` 进入 `checking_assets` 阶段：`ConsentStore::load` → `check(&config, &params.accepted_consents, &store)`。
2. `report.to_protocol_error()` 非空则直接返回协议错误，**不要**继续打开页面 / 挂载资源。
3. 通过后注入真实 `Provisioner`（原版 Companion / 可配置命令）与进程内
   `SingleFlight`，调用 `prepare` 或 `ensure`；有效缓存计入 `reused`，不重复下载 / 转换。
4. `accepted_consents` 只作为声明传入；是否有效以本机记录为准。
5. 路径 / 诊断写入协议细节前走 `AssetConfig::display_path` 脱敏。

## 5. 给 M1-08（观察窗口）的接线要点

1. 首次启动页 / 设置页直接消费 `status_view()` 的 `FirstRunStatus`：按 `resources[]`
   渲染发布者、用途、版本、来源、条款、本机状态与核对结果。
2. 未确认项展示单独勾选，默认全部留空；「应用我的选择」「暂时跳过」对应人工入口语义。
3. 窗口完成前，本机确认通过 `studio-asset-consent` TTY 入口写入；窗口不自带代签能力。
4. 条款摘要（`terms.digest`）变化时，`local_state` 为 `TermsChanged`，需重新确认。

## 6. 测试与运行

```bash
cargo test -p studio-host --test assets   # 资源模块集成测试
cargo test -p studio-host                # host 全部测试
cargo build --workspace                  # 全工作区构建
python3 scripts/verify.py                # 发布快照离线校验
```

测试目标在 `crates/studio-host/Cargo.toml` 以 `[[test]]` 显式声明到本目录
`assets.rs`（Cargo 默认不发现包外子目录）。

### 真实范围 vs 模拟文件

| 范围 | 状态 |
| --- | --- |
| 随附 Sora 05 / Shadow Blonde 原件只读核对 | 真实仓库文件，`real_repo_bundled_assets_pass_readonly_check` |
| 清单解析、大小 / 摘要 / 兼容版本判定、状态记录、条款失效、分类与协议映射 | 模拟文件，临时目录隔离 |
| 准备 / 补齐：single-flight 合并、缓存复用、离线拒绝、失败保留旧版、原子 staging | 模拟 Provisioner + 临时目录小文件 |
| 非 TTY 拒绝 | 真实 stdin/stdout 管道环境 |
| 真实 Companion 下载 / 转换流程 | **未测**（`DefaultProvisioner` 占位） |
| 真实 Epic 授权资产目录 / 授权底包 | **未测**（本机无授权缓存） |
| Windows 真实路径（`%USERPROFILE%` / `%APPDATA%`） | **未测**（开发环境为 Linux；路径规则已按平台分支实现） |
| TTY 交互黄金路径（人工逐项选择并落盘） | **未测**（仅非 TTY 拒绝路径在 CI 覆盖） |

## 7. 文件清单

```
crates/studio-host/Cargo.toml                     # 依赖 + [[test]] 目标声明
crates/studio-host/src/lib.rs                     # pub mod assets;
crates/studio-host/src/bin/studio-asset-consent.rs# TTY 确认入口极薄壳
crates/studio-host/src/assets/mod.rs              # 模块出口与重导出
crates/studio-host/src/assets/config.rs           # 路径 / 环境变量 / 脱敏
crates/studio-host/src/assets/manifest.rs         # manifest / epic-sources 类型解析
crates/studio-host/src/assets/digest.rs          # SHA-256 辅助
crates/studio-host/src/assets/consent.rs          # 确认目录、记录与匹配
crates/studio-host/src/assets/check.rs            # 只读检查与协议错误映射
crates/studio-host/src/assets/provision.rs       # Provisioner、single-flight、原子 staging
crates/studio-host/src/assets/interact.rs        # TTY 交互确认
crates/studio-host/src/assets/report.rs           # 首次启动状态视图
crates/studio-host/src/assets/time.rs            # UTC RFC3339 辅助
crates/studio-host/src/assets/error.rs            # 模块错误类型
tests/assets/assets.rs                            # 集成测试（模拟文件）
tests/assets/first-run-status.json                # 首次启动状态样例
tests/assets/ASSETS.md                             # 本文件
tests/assets/logs/                                 # 实测运行输出
```
