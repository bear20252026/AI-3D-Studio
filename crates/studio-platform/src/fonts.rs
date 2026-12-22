//! CJK 字体发现：按平台返回第一个存在的 CJK 字体文件路径。
//!
//! 候选顺序覆盖常见发行版 / 系统版本；未安装任何 CJK 字体时返回 `None`，
//! 上层窗口应回退到默认字体并在界面状态里标注“缺 CJK 字体”，而不是 panic。

use std::path::PathBuf;

/// 各平台 CJK 字体候选路径（按优先级排序）。
pub fn cjk_font_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
            "/usr/share/fonts/truetype/droid/DroidSansFallbackFull.ttf",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/Kaiti.ttf",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/Hiragino Sans GB.ttc",
            "/System/Library/Fonts/STHeiti Light.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ]
    }
    #[cfg(target_os = "windows")]
    {
        &[
            "C:\\Windows\\Fonts\\msyh.ttc",
            "C:\\Windows\\Fonts\\msyhbd.ttc",
            "C:\\Windows\\Fonts\\simhei.ttf",
            "C:\\Windows\\Fonts\\simsun.ttc",
        ]
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    {
        &[]
    }
}

/// 返回第一个存在的 CJK 字体文件路径；都不存在时返回 `None`。
pub fn find_cjk_font() -> Option<PathBuf> {
    cjk_font_candidates()
        .iter()
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn candidates_are_non_empty_on_supported_platforms() {
        #[cfg(any(target_os = "linux", target_os = "macos", target_os = "windows"))]
        assert!(!cjk_font_candidates().is_empty());
        // 找到的路径若存在则必须是文件；不存在时 find 返回 None，不报错。
        let _ = find_cjk_font();
    }
}
