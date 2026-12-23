//! 工作室布局状态：面板可见性、可分离窗口附着状态、Inspector 标签页与 AI 命令日志。
//!
//! Phase 2 未引入 `egui_dock`（版本/编译成本权衡），先用 egui 内置
//! `SidePanel` / `BottomPanel` + secondary viewport 实现等价布局；
//! 面板状态保存在本结构中，关闭独立窗口后重开可在 <1s 内恢复。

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

/// 布局与可分离窗口状态。
#[derive(Debug, Clone)]
pub struct StudioLayout {
    pub show_outliner: bool,
    pub show_inspector: bool,
    pub show_timeline: bool,
    /// 面板是否已从主窗口分离为独立 secondary viewport。
    pub outliner_detached: bool,
    pub inspector_detached: bool,
    pub timeline_detached: bool,
    pub inspector_tab: InspectorTab,
    /// AI 命令 / 事件日志（环形上限，避免长会话无限增长）。
    pub ai_log: Vec<String>,
}

impl Default for StudioLayout {
    fn default() -> Self {
        Self {
            show_outliner: true,
            show_inspector: true,
            show_timeline: true,
            outliner_detached: false,
            inspector_detached: false,
            timeline_detached: false,
            inspector_tab: InspectorTab::Material,
            ai_log: Vec::new(),
        }
    }
}

impl StudioLayout {
    /// 追加一条 AI / 事件日志（保留最近 200 条）。
    pub fn push_log(&mut self, message: String) {
        self.ai_log.push(message);
        if self.ai_log.len() > 200 {
            self.ai_log.drain(0..self.ai_log.len() - 200);
        }
    }

    /// 切换某个面板的分离状态。
    pub fn toggle_detached(&mut self, panel: Panel) {
        match panel {
            Panel::Outliner => self.outliner_detached = !self.outliner_detached,
            Panel::Inspector => self.inspector_detached = !self.inspector_detached,
            Panel::Timeline => self.timeline_detached = !self.timeline_detached,
        }
    }
}

/// 面板标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Outliner,
    Inspector,
    Timeline,
}
