//! 路径与运行配置解析：仓库资源根、Companion 候选目录、本机状态目录。
//!
//! 解析优先级：显式参数 > 环境变量 > 平台默认目录。所有路径都只在本机使用；
//! 对外报告按配置做相对化 / 脱敏，不泄漏本机账号与私有绝对路径。

use std::env;
use std::path::{Path, PathBuf};

/// 资源检查与准备流程的注入配置。
///
/// 生产环境由 M1-05 宿主根据安装位置填充；测试注入临时目录，避免触碰真实
/// Companion 缓存或用户配置目录。
#[derive(Debug, Clone)]
pub struct AssetConfig {
    /// 仓库 `resources/` 根（`included` 随附资源只读检查位置）。
    /// 缺省时按 `STUDIO_RESOURCES_DIR` 环境变量，再按源码树相对位置推导。
    pub resources_dir: Option<PathBuf>,
    /// 仓库 `notices/` 根（条款文本摘要 / 摘要校验位置）。
    /// 缺省时按 `STUDIO_NOTICES_DIR` 环境变量，再按源码树相对位置推导。
    pub notices_dir: Option<PathBuf>,
    /// Companion Packages 显式目录（最高优先级）。
    pub packages_root: Option<PathBuf>,
    /// 授权 Epic 内容根（可含 Runtime 的有效目录，次优先级）。
    pub epic_root: Option<PathBuf>,
    /// 本机状态目录（`consents.json` 所在目录，不进入仓库）。
    pub state_dir: Option<PathBuf>,
    /// 离线模式：准备阶段不调用外部流程；检查阶段本就不联网。
    pub offline: bool,
    /// 报告脱敏：把绝对路径相对化 / 隐藏账号与私有前缀。
    pub redact_paths: bool,
}

impl Default for AssetConfig {
    fn default() -> Self {
        Self {
            resources_dir: None,
            notices_dir: None,
            packages_root: None,
            epic_root: None,
            state_dir: None,
            offline: false,
            redact_paths: true,
        }
    }
}

impl AssetConfig {
    /// 构造测试用配置：全部根目录注入临时目录，状态目录隔离。
    pub fn for_test(
        resources_dir: PathBuf,
        notices_dir: PathBuf,
        packages_root: PathBuf,
        state_dir: PathBuf,
    ) -> Self {
        Self {
            resources_dir: Some(resources_dir),
            notices_dir: Some(notices_dir),
            packages_root: Some(packages_root),
            epic_root: None,
            state_dir: Some(state_dir),
            offline: true,
            redact_paths: true,
        }
    }

    /// 解析仓库 `resources/` 根。
    pub fn resources_dir(&self) -> Option<PathBuf> {
        self.resources_dir
            .clone()
            .or_else(|| env::var_os("STUDIO_RESOURCES_DIR").map(PathBuf::from))
            .or_else(|| repo_relative("resources"))
    }

    /// 解析仓库 `notices/` 根。
    pub fn notices_dir(&self) -> Option<PathBuf> {
        self.notices_dir
            .clone()
            .or_else(|| env::var_os("STUDIO_NOTICES_DIR").map(PathBuf::from))
            .or_else(|| repo_relative("notices"))
    }

    /// Companion / Epic 本机内容候选目录（按优先级排序，逐项搜索）。
    pub fn package_candidates(&self) -> Vec<PathBuf> {
        let mut candidates = Vec::new();
        if let Some(root) = &self.packages_root {
            candidates.push(root.clone());
        }
        if let Some(root) = env::var_os("HUMANOIT_PACKAGES_ROOT") {
            candidates.push(PathBuf::from(root));
        }
        if let Some(root) = &self.epic_root {
            candidates.push(root.clone());
        }
        if let Some(root) = env::var_os("HUMANOIT_EPIC_ROOT") {
            candidates.push(PathBuf::from(root));
        }
        // 平台默认 Companion 目录（Windows 默认 %USERPROFILE%\Humanoit\...；
        // 其他平台以 $HOME 对齐同一相对布局，便于开发与测试）。
        if let Some(home) = home_dir() {
            candidates.push(home.join("Humanoit/PrivateAssets/Companion/Packages"));
            candidates.push(home.join("Humanoit/PrivateAssets/Companion/Cache"));
        }
        candidates
    }

    /// 解析本机状态目录（确认记录所在目录，不写入仓库）。
    pub fn state_dir(&self) -> Option<PathBuf> {
        if let Some(dir) = &self.state_dir {
            return Some(dir.clone());
        }
        if let Some(dir) = env::var_os("STUDIO_STATE_DIR") {
            return Some(PathBuf::from(dir));
        }
        config_dir().map(|d| d.join("AI-3D-Studio"))
    }

    /// 确认记录文件路径。
    pub fn state_file(&self) -> Option<PathBuf> {
        self.state_dir().map(|d| d.join("consents.json"))
    }

    /// 报告路径脱敏 / 相对化。
    ///
    /// - `redact_paths = false`：返回原始路径字符串。
    /// - `true`：能相对化到已知根目录时返回相对路径；否则用 `<local>` 占位，
    ///   不携带账号名或私有绝对前缀。
    pub fn display_path(&self, path: &Path) -> String {
        if !self.redact_paths {
            return path.display().to_string();
        }
        for root in self.known_roots() {
            if let Ok(rel) = path.strip_prefix(&root) {
                if rel.as_os_str().is_empty() {
                    continue;
                }
                return rel.display().to_string();
            }
        }
        if let Some(home) = home_dir() {
            if let Ok(rel) = path.strip_prefix(&home) {
                return format!("~/{}", rel.display());
            }
        }
        "<local>".to_string()
    }

    fn known_roots(&self) -> Vec<PathBuf> {
        let mut roots = Vec::new();
        if let Some(r) = self.resources_dir() {
            roots.push(r);
        }
        if let Some(r) = self.notices_dir() {
            roots.push(r);
        }
        roots.extend(self.package_candidates());
        roots
    }
}

/// 当前用户主目录（跨平台）。
fn home_dir() -> Option<PathBuf> {
    env::var_os("USER_HOME")
        .or_else(|| env::var_os("HOME"))
        .or_else(|| env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

/// 跨平台用户配置目录（对齐 XDG / APPDATA / Application Support）。
fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("XDG_CONFIG_HOME") {
        if !dir.is_empty() {
            return Some(PathBuf::from(dir));
        }
    }
    if let Some(appdata) = env::var_os("APPDATA") {
        if !appdata.is_empty() {
            return Some(PathBuf::from(appdata));
        }
    }
    if let Some(home) = home_dir() {
        if cfg!(target_os = "macos") {
            return Some(home.join("Library/Application Support"));
        }
        return Some(home.join(".config"));
    }
    None
}

/// 从源码树位置推导仓库子目录（仅开发 / 源码编译时可用）。
fn repo_relative(rel: &str) -> Option<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo = manifest.ancestors().nth(2)?;
    let candidate = repo.join(rel);
    candidate.is_dir().then_some(candidate)
}
