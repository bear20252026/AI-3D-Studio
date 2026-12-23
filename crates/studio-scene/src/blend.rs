//! 无头 Blender `.blend → .glb` 桥接（可选外部进程）。
//!
//! 本模块**不把 Blender（GPL）代码拷贝进 Rust crate**；它只在宿主机器已安装 Blender 时，
//! 以子进程方式调用 `blender --background ... --python <driver.py>`，由 Blender 自带的
//! Python 与 `bpy` 完成导出。找不到 Blender 时返回 [`BlenderError::NotFound`]，由上层
//! 给出明确的“未安装/未检测到 Blender”提示，而不是静默失败。
//!
//! 驱动脚本源码位于仓库 `tools/blender/export_glb.py`，编译期以字符串嵌入并在运行期
//! 写入临时脚本文件；脚本仅调用 Blender 公开导出算子，不含复制自 Blender 源码的逻辑。

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::SceneError;
use crate::model::{LoadPhase, LoadProgress};

/// 嵌入的无头导出驱动脚本（见 `tools/blender/export_glb.py`）。
const EXPORT_SCRIPT: &str = include_str!("../../../tools/blender/export_glb.py");

#[derive(Debug, Clone)]
pub enum BlenderError {
    NotFound(String),
    Launch(String),
    ExportFailed(String),
}

impl std::fmt::Display for BlenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BlenderError::NotFound(m) => write!(f, "blender_not_found: {m}"),
            BlenderError::Launch(m) => write!(f, "blender_launch: {m}"),
            BlenderError::ExportFailed(m) => write!(f, "blender_export: {m}"),
        }
    }
}

impl std::error::Error for BlenderError {}

impl From<BlenderError> for SceneError {
    fn from(e: BlenderError) -> Self {
        let code = match &e {
            BlenderError::NotFound(_) => "blender_not_found",
            BlenderError::Launch(_) => "blender_launch",
            BlenderError::ExportFailed(_) => "blender_export",
        };
        SceneError::new(code, e.to_string())
    }
}

/// 在 PATH 与常见安装位置查找 Blender 可执行文件。
pub fn find_blender() -> Option<PathBuf> {
    let candidates = ["blender", "blender.exe", "Blender"];
    for name in candidates {
        if let Ok(path) = which(name) {
            return Some(path);
        }
    }
    let common = [
        "/usr/bin/blender",
        "/usr/local/bin/blender",
        "/Applications/Blender.app/Contents/MacOS/Blender",
        "C:/Program Files/Blender Foundation/Blender/blender.exe",
    ];
    for c in common {
        let p = PathBuf::from(c);
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn which(name: &str) -> Result<PathBuf, ()> {
    let path = std::env::var_os("PATH").ok_or(())?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Err(())
}

/// 将 `.blend` 无头导出为 `.glb`；返回生成的 GLB 路径。
///
/// `out_dir` 为输出目录；产物名为 `<blend 文件名>.glb`。
pub fn convert_blend_to_glb(
    blend_path: &Path,
    out_dir: &Path,
    progress: &mut dyn FnMut(LoadProgress),
) -> Result<PathBuf, SceneError> {
    progress(LoadProgress::new(
        LoadPhase::ReadSource,
        10,
        "检查 .blend 与 Blender 环境",
    ));
    if !blend_path.is_file() {
        return Err(SceneError::new(
            "io",
            format!("找不到 .blend 文件: {}", blend_path.display()),
        ));
    }
    let blender = find_blender().ok_or_else(|| {
        SceneError::new(
            "blender_not_found",
            "未在 PATH 或常见目录检测到 Blender；安装 Blender 后可将 .blend 无头导出为 .glb。",
        )
    })?;

    std::fs::create_dir_all(out_dir)
        .map_err(|e| SceneError::new("io", format!("创建输出目录失败: {e}")))?;
    let stem = blend_path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let out_glb = out_dir.join(format!("{stem}.glb"));

    // 驱动脚本写入临时目录（不写回仓库、不写回原 .blend 旁）。
    let tmp_dir = std::env::temp_dir().join("studio-scene-blend");
    std::fs::create_dir_all(&tmp_dir).map_err(|e| SceneError::new("io", e.to_string()))?;
    let script_path = tmp_dir.join(format!("export-{}.py", std::process::id()));
    std::fs::write(&script_path, EXPORT_SCRIPT)
        .map_err(|e| SceneError::new("io", e.to_string()))?;

    progress(LoadProgress::new(
        LoadPhase::Finalize,
        60,
        "无头调用 Blender 导出 GLB",
    ));
    let output = Command::new(&blender)
        .arg("--background")
        .arg(blend_path)
        .arg("--python")
        .arg(&script_path)
        .arg("--")
        .arg(&out_glb)
        .output()
        .map_err(|e| SceneError::new("blender_launch", format!("启动 Blender 失败: {e}")))?;

    let _ = std::fs::remove_file(&script_path);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    if !output.status.success() {
        return Err(SceneError::new(
            "blender_export",
            format!(
                "Blender 退出码 {:?}；stdout: {stdout}；stderr: {stderr}",
                output.status.code()
            ),
        ));
    }
    if !out_glb.is_file() {
        return Err(SceneError::new(
            "blender_export",
            format!("Blender 结束但未生成 GLB；stdout: {stdout}；stderr: {stderr}"),
        ));
    }
    progress(LoadProgress::new(
        LoadPhase::Done,
        100,
        "BLEND → GLB 导出完成",
    ));
    Ok(out_glb)
}
