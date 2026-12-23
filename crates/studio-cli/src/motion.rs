//! `motion` 命令的动作时序解析。
//!
//! 三种输入形态（可叠加，顺序为：`--sequence` 展开的默认步 → `--step` 显式步；
//! `--steps-file` 提供时整体替换）：
//!
//! * `--sequence walk,run,jump,land`：动作名逗号序列，按内置默认时长 / 混合时长展开；
//! * `--step action:duration_ms[:blend_ms]`：重复传入的显式步；
//! * `--steps-file path.json`：`MotionStep[]` JSON 文件。
//!
//! 内置默认时长（毫秒）在下表固定，供 07 / 验收对照：
//!
//! | action | duration_ms | blend_ms |
//! | --- | --- | --- |
//! | walk | 1200 | 200 |
//! | run | 1800 | 200 |
//! | jump | 600 | 150 |
//! | land | 800 | 200 |
//! | idle | 1000 | 200 |
//! | turn_left | 600 | 200 |
//! | turn_right | 600 | 200 |

use std::path::Path;

use studio_protocol::payloads::MotionStep;

/// 协议允许的动作名（PROTOCOL.md §5.4）。
pub const KNOWN_ACTIONS: &[(&str, u64, u64)] = &[
    ("walk", 1200, 200),
    ("run", 1800, 200),
    ("jump", 600, 150),
    ("land", 800, 200),
    ("idle", 1000, 200),
    ("turn_left", 600, 200),
    ("turn_right", 600, 200),
];

fn default_for(action: &str) -> Option<(u64, u64)> {
    KNOWN_ACTIONS
        .iter()
        .find(|(name, _, _)| *name == action)
        .map(|(_, d, b)| (*d, *b))
}

/// 动作名是否为协议已知动作。
pub fn is_known_action(action: &str) -> bool {
    default_for(action).is_some()
}

/// 把动作名序列展开为带默认时长的步。
pub fn expand_sequence(names: &[String]) -> Result<Vec<MotionStep>, String> {
    let mut steps = Vec::with_capacity(names.len());
    for name in names {
        let name = name.trim();
        let Some((duration_ms, blend_ms)) = default_for(name) else {
            return Err(format!(
                "未知动作 {name:?}；允许：{}",
                KNOWN_ACTIONS
                    .iter()
                    .map(|(n, _, _)| *n)
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        };
        steps.push(MotionStep {
            action: name.to_string(),
            duration_ms,
            blend_ms: Some(blend_ms),
        });
    }
    Ok(steps)
}

/// 解析 `action:duration_ms[:blend_ms]` 形式的显式步。
pub fn parse_step_token(token: &str) -> Result<MotionStep, String> {
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return Err(format!(
            "步格式应为 action:duration_ms[:blend_ms]，收到 {token:?}"
        ));
    }
    let action = parts[0].trim().to_string();
    if !is_known_action(&action) {
        return Err(format!("未知动作 {action:?}"));
    }
    let duration_ms: u64 = parts[1]
        .trim()
        .parse()
        .map_err(|_| format!("duration_ms 不是正整数：{:?}", parts[1]))?;
    if duration_ms == 0 {
        return Err("duration_ms 必须为正整数".to_string());
    }
    let blend_ms: Option<u64> = match parts.get(2) {
        Some(raw) if !raw.trim().is_empty() => {
            let v: u64 = raw
                .trim()
                .parse()
                .map_err(|_| format!("blend_ms 不是非负整数：{raw:?}"))?;
            Some(v)
        }
        _ => None,
    };
    Ok(MotionStep {
        action,
        duration_ms,
        blend_ms,
    })
}

/// 从 JSON 文件读取 `MotionStep[]`。
pub fn load_steps_file(path: &Path) -> Result<Vec<MotionStep>, String> {
    let text =
        std::fs::read_to_string(path).map_err(|e| format!("读取动作文件 {path:?} 失败：{e}"))?;
    let steps: Vec<MotionStep> =
        serde_json::from_str(&text).map_err(|e| format!("动作文件不是 MotionStep[] JSON：{e}"))?;
    if steps.is_empty() {
        return Err("动作序列不能为空".to_string());
    }
    for step in &steps {
        if !is_known_action(&step.action) {
            return Err(format!("未知动作 {:?}", step.action));
        }
        if step.duration_ms == 0 {
            return Err(format!(
                "动作 {:?} 的 duration_ms 必须为正整数",
                step.action
            ));
        }
    }
    Ok(steps)
}

/// 汇总三种来源，生成最终序列。
pub fn build_sequence(
    sequence: &[String],
    explicit_steps: &[String],
    steps_file: Option<&Path>,
) -> Result<Vec<MotionStep>, String> {
    if let Some(path) = steps_file {
        return load_steps_file(path);
    }
    let mut steps = expand_sequence(sequence)?;
    for token in explicit_steps {
        steps.push(parse_step_token(token)?);
    }
    if steps.is_empty() {
        return Err("motion 序列不能为空：请提供 --sequence、--step 或 --steps-file".to_string());
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_sequence_with_defaults() {
        let steps = expand_sequence(&["walk".into(), "jump".into()]).unwrap();
        assert_eq!(steps[0].action, "walk");
        assert_eq!(steps[0].duration_ms, 1200);
        assert_eq!(steps[0].blend_ms, Some(200));
        assert_eq!(steps[1].duration_ms, 600);
        assert_eq!(steps[1].blend_ms, Some(150));
    }

    #[test]
    fn parses_explicit_step_with_blend() {
        let step = parse_step_token("run:2000:250").unwrap();
        assert_eq!(step.action, "run");
        assert_eq!(step.duration_ms, 2000);
        assert_eq!(step.blend_ms, Some(250));
    }

    #[test]
    fn rejects_zero_duration_and_unknown_action() {
        assert!(parse_step_token("walk:0").is_err());
        assert!(parse_step_token("fly:500").is_err());
        assert!(expand_sequence(&["fly".into()]).is_err());
    }

    #[test]
    fn file_overrides_sequence() {
        let dir = std::env::temp_dir().join("studio-cli-motion-test.json");
        std::fs::write(
            &dir,
            r#"[{"action":"idle","duration_ms":500,"blend_ms":100}]"#,
        )
        .unwrap();
        let steps = build_sequence(&["walk".into()], &[], Some(&dir)).unwrap();
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].action, "idle");
        let _ = std::fs::remove_file(&dir);
    }
}
