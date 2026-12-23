//! 工作室布局与面板状态（纯数据，不依赖 GUI 后端）。
//!
//! 面板的实际停靠 / 拖拽 / 弹出独立窗口由 [`egui_dock`] 的 `DockState<PanelTab>`
//! 驱动；本模块只保存面板业务状态：Inspector 页签、AI 命令记录环形缓冲、
//! 时间轴观测历史与选中行、物理热力图开关等。所有面板读取的均为这些真实状态，
//! 不展示硬编码占位数值。

use std::time::{SystemTime, UNIX_EPOCH};

/// Inspector 页签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectorTab {
    #[default]
    Material,
    Physics,
    Ai,
}

impl InspectorTab {
    pub fn label(self) -> &'static str {
        match self {
            InspectorTab::Material => "材质",
            InspectorTab::Physics => "物理",
            InspectorTab::Ai => "AI",
        }
    }

    pub fn all() -> &'static [InspectorTab] {
        &[
            InspectorTab::Material,
            InspectorTab::Physics,
            InspectorTab::Ai,
        ]
    }
}

/// 工作室停靠面板标识（与 `egui_dock` 标签一一对应）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PanelTab {
    Outliner,
    #[default]
    Viewport,
    Inspector,
    Timeline,
}

impl PanelTab {
    pub fn all() -> &'static [PanelTab] {
        &[
            PanelTab::Outliner,
            PanelTab::Viewport,
            PanelTab::Inspector,
            PanelTab::Timeline,
        ]
    }

    pub fn title(self) -> &'static str {
        match self {
            PanelTab::Outliner => "场景大纲",
            PanelTab::Viewport => "视口",
            PanelTab::Inspector => "Inspector",
            PanelTab::Timeline => "时间轴 / 命令日志",
        }
    }
}

/// 命令 / 事件记录分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandKind {
    /// 连接 / 重连 / 断开订阅。
    Connect,
    /// 会话状态快照更新。
    State,
    /// 帧事件（新画面引用）。
    Frame,
    /// 故障事件。
    Fault,
    /// 场景文件加载。
    Load,
    /// 无头预览渲染。
    Render,
    /// 物理状态变更。
    Physics,
    /// 观察窗口自身的用户操作。
    User,
}

impl CommandKind {
    pub fn label(self) -> &'static str {
        match self {
            CommandKind::Connect => "连接",
            CommandKind::State => "状态",
            CommandKind::Frame => "帧",
            CommandKind::Fault => "故障",
            CommandKind::Load => "加载",
            CommandKind::Render => "渲染",
            CommandKind::Physics => "物理",
            CommandKind::User => "操作",
        }
    }
}

/// 一条 AI 命令 / 事件记录（真实内存数据，环形上限避免长会话无限增长）。
#[derive(Debug, Clone)]
pub struct CommandRecord {
    pub seq: u64,
    pub at: String,
    pub kind: CommandKind,
    pub message: String,
}

/// 时间轴上的一行观测记录：来自订阅快照的动作 / 帧号 / 采集时间。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineRow {
    pub generation: u32,
    pub action: String,
    pub frame: Option<u64>,
    pub collected_at: String,
}

const RECORD_CAP: usize = 200;
const HISTORY_CAP: usize = 200;

/// 布局与面板业务状态。
#[derive(Debug, Clone)]
pub struct StudioLayout {
    pub inspector_tab: InspectorTab,
    /// AI 命令 / 事件记录（最新在尾部）。
    pub records: Vec<CommandRecord>,
    /// 单调递增的记录序号（环形丢弃后不复用）。
    record_seq: u64,
    /// 时间轴观测历史（最新在尾部）。
    pub history: Vec<TimelineRow>,
    /// 当前选中的历史行下标；`None` 表示跟随最新一行。
    pub selected_row: Option<usize>,
    /// 物理热力图开关（真实面板状态）。
    pub heatmap_enabled: bool,
}

impl Default for StudioLayout {
    fn default() -> Self {
        Self {
            inspector_tab: InspectorTab::Material,
            records: Vec::new(),
            record_seq: 0,
            history: Vec::new(),
            selected_row: None,
            heatmap_enabled: false,
        }
    }
}

fn now_stamp() -> String {
    let d = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{}.{:03}", d.as_secs(), d.subsec_millis())
}

impl StudioLayout {
    /// 追加一条分类记录；超过上限丢弃最旧条目。
    pub fn push_record(&mut self, kind: CommandKind, message: String) {
        self.record_seq += 1;
        let seq = self.record_seq;
        self.records.push(CommandRecord {
            seq,
            at: now_stamp(),
            kind,
            message,
        });
        if self.records.len() > RECORD_CAP {
            self.records.drain(0..self.records.len() - RECORD_CAP);
        }
    }

    /// 兼容旧调用：记为一条用户操作记录。
    pub fn push_log(&mut self, message: String) {
        self.push_record(CommandKind::User, message);
    }

    /// 追加一行时间轴观测；与上一行完全相同则去重，避免重复快照刷屏。
    pub fn push_history(&mut self, row: TimelineRow) {
        if let Some(last) = self.history.last() {
            if last.generation == row.generation
                && last.action == row.action
                && last.frame == row.frame
                && last.collected_at == row.collected_at
            {
                return;
            }
        }
        self.history.push(row);
        if self.history.len() > HISTORY_CAP {
            self.history.drain(0..self.history.len() - HISTORY_CAP);
        }
        self.selected_row = Some(self.history.len() - 1);
    }

    /// 选中某一历史行；越界下标忽略。
    pub fn select_row(&mut self, idx: usize) {
        if idx < self.history.len() {
            self.selected_row = Some(idx);
        }
    }

    /// 清空观测历史与选中状态。
    pub fn clear_history(&mut self) {
        self.history.clear();
        self.selected_row = None;
    }

    /// 按分类统计记录条数。
    pub fn records_by_kind(&self, kind: CommandKind) -> usize {
        self.records.iter().filter(|r| r.kind == kind).count()
    }

    /// 最新一行观测记录（若有）。
    pub fn latest_row(&self) -> Option<&TimelineRow> {
        self.history.last()
    }

    /// 当前播放头指向的行：手动选中优先，否则跟随最新。
    pub fn playhead_row(&self) -> Option<&TimelineRow> {
        match self.selected_row {
            Some(idx) => self.history.get(idx),
            None => self.history.last(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_are_numbered_and_capped() {
        let mut layout = StudioLayout::default();
        for i in 0..250 {
            layout.push_record(CommandKind::State, format!("ev-{i}"));
        }
        assert_eq!(layout.records.len(), RECORD_CAP);
        assert_eq!(layout.records.first().unwrap().seq, 51);
        assert_eq!(layout.records.last().unwrap().seq, 250);
        assert_eq!(layout.records_by_kind(CommandKind::State), RECORD_CAP);
        assert_eq!(layout.records_by_kind(CommandKind::Fault), 0);
    }

    #[test]
    fn history_dedups_consecutive_and_caps() {
        let mut layout = StudioLayout::default();
        let row = |gen: u32, action: &str, frame: Option<u64>| TimelineRow {
            generation: gen,
            action: action.to_string(),
            frame,
            collected_at: "2026-12-21T00:00:00Z".to_string(),
        };
        layout.push_history(row(1, "idle", Some(1)));
        layout.push_history(row(1, "idle", Some(1)));
        assert_eq!(layout.history.len(), 1, "连续相同快照应去重");
        layout.push_history(row(2, "walk", Some(4)));
        assert_eq!(layout.history.len(), 2);
        assert_eq!(layout.selected_row, Some(1));
        for i in 3..=210 {
            layout.push_history(row(i, "walk", Some(i as u64)));
        }
        assert_eq!(layout.history.len(), HISTORY_CAP);
        assert_eq!(layout.latest_row().unwrap().generation, 210);
    }

    #[test]
    fn select_row_rejects_out_of_range() {
        let mut layout = StudioLayout::default();
        layout.push_history(TimelineRow {
            generation: 1,
            action: "idle".into(),
            frame: None,
            collected_at: "t".into(),
        });
        layout.select_row(5);
        assert_eq!(layout.selected_row, Some(0));
        layout.select_row(0);
        assert_eq!(layout.selected_row, Some(0));
        assert!(layout.playhead_row().is_some());
    }

    #[test]
    fn panel_tabs_cover_four_panels() {
        assert_eq!(PanelTab::all().len(), 4);
        for tab in PanelTab::all() {
            assert!(!tab.title().is_empty());
        }
    }
}
