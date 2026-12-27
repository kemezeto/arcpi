use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use arcpi_contract::{
    AgentEvent, AgentKind, ApprovalKind, PermissionMode, PinState, ProfileId, SessionId, SpaceId,
};
use arcpi_core::{AgentProfileRecord, AppCore};

pub use crate::fm_files::{
    format_file_size, read_local_dir, read_local_dir_limited, read_text_preview, AuxiliaryPanel,
    FileSortField, GroupMode, LocalDirEntry, MockEntry, RightPanelMode, RightPanelState,
    RightPanelTab, SortDir, SortField, ViewMode,
};
use crate::fm_files::{real_entries_for_path, recursive_search_entries};
use crate::fm_mock::{default_host_projects, same_host_path};
use crate::input::TextFieldState;
pub use crate::trace_util::format_elapsed;
pub(crate) use crate::trace_util::{
    ensure_current_trace_group, map_tool_kind_and_label, refresh_trace_summary, summarize_inline,
    summarize_tool_input,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarSectionId {
    Home,
    Favorites,
    Bot,
    ThisPc,
    Wsl,
}
impl SidebarSectionId {
    pub fn label(self) -> &'static str {
        match self {
            Self::Home => "主页",
            Self::Favorites => "常用",
            Self::Bot => "bot",
            Self::ThisPc => "此电脑",
            Self::Wsl => "WSL",
        }
    }
}
#[derive(Debug, Clone)]
pub struct SidebarSectionConfig {
    pub id: SidebarSectionId,
    pub visible: bool,
    pub expanded: bool,
}
#[derive(Debug, Clone)]
pub struct FolderPrefs {
    pub view: ViewMode,
    pub sort_field: SortField,
    pub sort_dir: SortDir,
    pub group_mode: GroupMode,
    pub show_modified_col: bool,
    pub show_kind_col: bool,
    pub show_size_col: bool,
    pub modified_col_w: f32,
    pub kind_col_w: f32,
    pub size_col_w: f32,
}
impl Default for FolderPrefs {
    fn default() -> Self {
        Self {
            view: ViewMode::Details,
            sort_field: SortField::Name,
            sort_dir: SortDir::Asc,
            group_mode: GroupMode::None,
            show_modified_col: true,
            show_kind_col: true,
            show_size_col: true,
            modified_col_w: 140.0,
            kind_col_w: 130.0,
            size_col_w: 88.0,
        }
    }
}

/// 工作区目录的异步加载/错误/截断状态。
#[derive(Debug, Clone, Default)]
pub struct DirUiState {
    pub loading: bool,
    pub error: Option<String>,
    pub truncated: bool,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabStripPlace {
    /// 标签栏在标题栏下方独立成一行。
    OwnRow,
    /// 标签栏嵌入顶部 48px 标题栏中，释放垂直空间（默认）。
    #[default]
    TitleBar,
}
impl TabStripPlace {
    pub const ALL: [Self; 2] = [Self::TitleBar, Self::OwnRow];

    pub fn label(self) -> &'static str {
        match self {
            Self::TitleBar => "标题栏",
            Self::OwnRow => "独立一行",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::TitleBar => "标签页与窗口按钮同行，更省纵向空间",
            Self::OwnRow => "标签栏独立于标题栏下方，展示更多标题",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TabKind {
    #[default]
    Workspace,
    NewChat,
    Settings,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ApprovalMode {
    /// 默认手动审批（遵守 P8：严禁默认跳过审批）。
    #[default]
    AskBeforeEdit,
    AcceptEdits,
    PlanOnly,
    Auto,
    /// 仅作为用户显式选择的非默认危险选项展示，绝不默认启用。
    FullAccess,
}
impl ApprovalMode {
    pub const ALL: [Self; 5] = [
        Self::AskBeforeEdit,
        Self::AcceptEdits,
        Self::PlanOnly,
        Self::Auto,
        Self::FullAccess,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::AskBeforeEdit => "编辑前询问",
            Self::AcceptEdits => "接受编辑",
            Self::PlanOnly => "仅计划",
            Self::Auto => "自动",
            Self::FullAccess => "完全访问",
        }
    }

    pub fn shortcut_num(self) -> Option<&'static str> {
        match self {
            Self::AskBeforeEdit => Some("1"),
            Self::AcceptEdits => Some("2"),
            Self::PlanOnly => Some("3"),
            Self::Auto => None,
            Self::FullAccess => Some("5"),
        }
    }

    pub fn description(self, agent_name: &str) -> String {
        match self {
            Self::AskBeforeEdit => "修改文件、运行命令前先询问".to_owned(),
            Self::AcceptEdits => "可直接修改文件；运行命令前仍会询问".to_owned(),
            Self::PlanOnly => "只读取和做计划，不做任何修改".to_owned(),
            Self::Auto => format!("由 {agent_name} 决定是否授权"),
            Self::FullAccess => "从不询问。请在沙箱或工作树里使用".to_owned(),
        }
    }

    pub fn is_dangerous(self) -> bool {
        matches!(self, Self::FullAccess)
    }

    pub fn next_safe(self) -> Self {
        match self {
            Self::AskBeforeEdit => Self::AcceptEdits,
            Self::AcceptEdits => Self::PlanOnly,
            Self::PlanOnly => Self::Auto,
            Self::Auto | Self::FullAccess => Self::AskBeforeEdit,
        }
    }

    pub fn to_permission(self) -> PermissionMode {
        match self {
            Self::AskBeforeEdit => PermissionMode::Manual,
            Self::AcceptEdits => PermissionMode::AcceptEdits,
            Self::PlanOnly => PermissionMode::ReadOnly,
            Self::Auto => PermissionMode::Auto,
            Self::FullAccess => PermissionMode::FullAccess,
        }
    }

    pub fn from_permission(mode: PermissionMode) -> Self {
        match mode {
            PermissionMode::Manual => Self::AskBeforeEdit,
            PermissionMode::AcceptEdits => Self::AcceptEdits,
            PermissionMode::ReadOnly => Self::PlanOnly,
            PermissionMode::Auto => Self::Auto,
            PermissionMode::FullAccess => Self::FullAccess,
        }
    }
}
pub fn permission_mode_label(mode: PermissionMode) -> &'static str {
    ApprovalMode::from_permission(mode).label()
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EffortLevel {
    Low,
    #[default]
    Medium,
    High,
    Xhigh,
    Max,
}
impl EffortLevel {
    pub const ALL: [Self; 5] = [Self::Low, Self::Medium, Self::High, Self::Xhigh, Self::Max];

    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Xhigh => "Xhigh",
            Self::Max => "Max",
        }
    }

    pub fn cli_value(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub fn from_cli(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "xhigh" => Some(Self::Xhigh),
            "max" => Some(Self::Max),
            _ => None,
        }
    }
}
#[derive(Debug, Clone, Copy)]
pub struct ModelPreset {
    pub agent: &'static str,
    pub model_name: &'static str,
    pub desc: &'static str,
    pub speed: u8,
    pub quality: u8,
    pub cost: u8,
}
pub const AGENT_TABS: [(&str, &str); 3] = [
    ("Claude", "Claude Code"),
    ("Codex", "Codex CLI"),
    ("Pi", "Pi Agent"),
];
pub const MODEL_PRESETS: [ModelPreset; 7] = [
    ModelPreset {
        agent: "Claude",
        model_name: "claude-opus-5.5",
        desc: "Custom Opus model",
        speed: 2,
        quality: 5,
        cost: 4,
    },
    ModelPreset {
        agent: "Claude",
        model_name: "claude-sonnet-4.5",
        desc: "Balanced Sonnet model",
        speed: 4,
        quality: 4,
        cost: 3,
    },
    ModelPreset {
        agent: "Claude",
        model_name: "claude-haiku-4.5",
        desc: "Fast Haiku model",
        speed: 5,
        quality: 3,
        cost: 1,
    },
    ModelPreset {
        agent: "Codex",
        model_name: "gpt-5.3-codex",
        desc: "Default Codex model",
        speed: 4,
        quality: 5,
        cost: 3,
    },
    ModelPreset {
        agent: "Codex",
        model_name: "gpt-5.1-codex-mini",
        desc: "Fast Codex model",
        speed: 5,
        quality: 3,
        cost: 1,
    },
    ModelPreset {
        agent: "Pi",
        model_name: "pi-coder",
        desc: "Local RPC coder",
        speed: 4,
        quality: 4,
        cost: 2,
    },
    ModelPreset {
        agent: "Pi",
        model_name: "pi-reasoner",
        desc: "Deep reasoning preset",
        speed: 2,
        quality: 5,
        cost: 4,
    },
];
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    Thought,
    ReadFile,
    RunCommand,
    CallTool,
    EditFile,
    SearchFiles,
    WebFetch,
    Subagent,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TraceStatus {
    #[default]
    Completed,
    Running,
    Failed,
    Cancelled,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffLineKind {
    Context,
    Removed,
    Added,
}
#[derive(Debug, Clone)]
pub struct TraceStep {
    pub id: u64,
    pub kind: TraceKind,
    pub label: String,
    pub detail: String,
    pub duration: Option<String>,
    pub expanded: bool,
    pub body_expanded: bool,
    pub show_translation: bool,
    pub translated_detail: Option<String>,
    pub thought_body: Vec<String>,
    pub thought_translated: Vec<String>,
    pub command_text: Option<String>,
    pub lines: Vec<(Option<usize>, String, DiffLineKind)>,
    pub extra_lines_note: Option<String>,
    /// 工具调用/命令的完整输出（用于复制完整输出，避免只保留预览行）。
    pub output_text: Option<String>,
    /// 输出是否超过 50KB 预览阈值。
    pub output_truncated: bool,
    pub additions: usize,
    pub deletions: usize,
    pub status: TraceStatus,
    /// 步骤开始时间（仅实时运行期间存在，用于计算耗时）。
    pub started_at: Option<Instant>,
}
impl TraceStep {
    pub(crate) fn simple(
        id: u64,
        kind: TraceKind,
        label: &str,
        detail: &str,
        duration: Option<&str>,
    ) -> Self {
        Self {
            id,
            kind,
            label: label.to_owned(),
            detail: detail.to_owned(),
            duration: duration.map(str::to_owned),
            expanded: false,
            body_expanded: false,
            show_translation: false,
            translated_detail: None,
            thought_body: Vec::new(),
            thought_translated: Vec::new(),
            command_text: None,
            lines: Vec::new(),
            extra_lines_note: None,
            output_text: None,
            output_truncated: false,
            additions: 0,
            deletions: 0,
            status: TraceStatus::Completed,
            started_at: None,
        }
    }

    /// 标记步骤开始运行并记录起始时间（用于实时状态与耗时统计）。
    pub(crate) fn mark_running(&mut self) {
        self.status = TraceStatus::Running;
        self.started_at = Some(Instant::now());
    }

    /// 结束运行并写入最终状态；若记录了起始时间则同步计算耗时文本。
    pub(crate) fn finish(&mut self, status: TraceStatus) {
        self.status = status;
        if let Some(start) = self.started_at.take() {
            let ms = start.elapsed().as_millis() as u64;
            self.duration = Some(if ms < 1000 {
                format!("{ms}ms")
            } else {
                format!("{:.1}s", ms as f64 / 1000.0)
            });
        }
    }
}
#[derive(Debug, Clone)]
pub struct TraceGroup {
    pub id: u64,
    pub summary: String,
    pub expanded: bool,
    pub steps: Vec<TraceStep>,
}

/// 助手回复末尾单个已修改文件（三级展开的 L2 文件行 + L3 内联 Diff）。
#[derive(Debug, Clone)]
pub struct ChangedFileEntry {
    pub id: u64,
    pub path: String,
    pub additions: usize,
    pub deletions: usize,
    pub expanded: bool,
    pub lines: Vec<(Option<usize>, String, DiffLineKind)>,
    pub note: Option<String>,
}

/// 助手回复末尾的文件修改区（L1 汇总条 → L2 文件列表 → L3 内联 Diff）。
#[derive(Debug, Clone)]
pub struct FileChangeSet {
    pub id: u64,
    pub expanded: bool,
    pub reverted: bool,
    pub files: Vec<ChangedFileEntry>,
}
impl FileChangeSet {
    pub fn total_additions(&self) -> usize {
        self.files.iter().map(|f| f.additions).sum()
    }

    pub fn total_deletions(&self) -> usize {
        self.files.iter().map(|f| f.deletions).sum()
    }
}
#[derive(Debug, Clone)]
pub enum ChatMessageItem {
    User {
        text: String,
        source: String,
        timestamp: String,
    },
    Trace(TraceGroup),
    Assistant {
        parts: Vec<(bool, String)>, // (is_code, text)
        meta: String,
        changes: Option<FileChangeSet>,
    },
}
#[derive(Debug, Clone)]
pub struct NavCheckpoint {
    pub label: String,
    pub date: String,
    pub item_idx: usize,
}

/// 实时对话运行阶段（驱动「启动会话 → 处理中 → 正在回复」三段动画反馈）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LivePhase {
    #[default]
    Idle,
    /// 新开会话，正在拉起子进程与等待初始化
    StartingSession,
    /// 正在思考、检索或运行工具（尚未开始输出正文）
    Processing,
    /// 正在流式输出正文回复
    Replying,
}
impl LivePhase {
    pub fn label(self) -> &'static str {
        match self {
            Self::Idle => "",
            Self::StartingSession => "正在启动会话…",
            Self::Processing => "正在思考与处理…",
            Self::Replying => "正在回复…",
        }
    }
}
#[derive(Debug, Clone)]
pub struct PendingApproval {
    pub external_request_id: String,
    pub kind_label: String,
    pub summary: String,
    pub details: String,
    /// 原始审批详情 JSON（供结构化决策卡片解析 `questions` / `options`）。
    pub raw_details_json: String,
    /// 命令安全判定告警文案（仅高危或无法确定解析的命令非空；不替代人工审批）。
    pub safety_warning: Option<String>,
    /// 是否展开完整详情（默认折叠为单行摘要）。
    pub expanded: bool,
}

/// 从审批详情 JSON 中提取命令文本并做保守风险判定。
pub(crate) fn approval_safety_warning(kind: ApprovalKind, details_json: &str) -> Option<String> {
    if kind != ApprovalKind::CommandExec {
        return None;
    }
    let cmd = serde_json::from_str::<serde_json::Value>(details_json)
        .ok()
        .and_then(|v| {
            ["command", "cmd", "shell_command"]
                .iter()
                .find_map(|k| v.get(*k).and_then(|item| item.as_str()).map(str::to_owned))
        })?;
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let flavor = if lower.contains("remove-item")
        || lower.contains("stop-process")
        || lower.contains("restart-computer")
        || lower.contains("stop-computer")
        || lower.contains("pwsh")
        || lower.contains("powershell")
        || lower.contains('\\')
    {
        arcpi_core::ShellFlavor::PowerShell
    } else {
        arcpi_core::ShellFlavor::Posix
    };
    let verdict = arcpi_core::inspect_command(trimmed, flavor);
    if verdict.is_safe {
        None
    } else {
        verdict.reason
    }
}

/// 会话实时计量（对齐 Kettu `OutputSpeed` 与 `modelUsage.contextWindow` 口径；无真值时不伪造）。
#[derive(Debug, Clone, Default)]
pub struct SessionTelemetry {
    pub live_model: Option<String>,
    pub context_window: Option<u64>,
    pub last_input_tokens: u64,
    pub last_output_tokens: u64,
    pub last_cache_read: u64,
    pub last_cache_creation: u64,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cache_read: u64,
    pub total_cache_creation: u64,
    /// 最近最多 12 次有效采样 `(output_tokens, elapsed_ms)`（仅保留 `tokens >= 50 && ms >= 500`）。
    pub speed_readings: Vec<(u64, u64)>,
    pub turn_speed_tokens: u64,
    pub turn_speed_ms: u64,
    pub turn_speed_requests: u32,
    pub session_speed_tokens: u64,
    pub session_speed_ms: u64,
    pub session_speed_requests: u32,
    pub last_request_ms: u64,
    pub last_first_token_ms: Option<u64>,
    pub first_token_at: Option<Instant>,
    pub total_cost_microusd: Option<u64>,
    pub recent_requests: Vec<arcpi_contract::RequestMetric>,
    pub requests_drawer_open: bool,
}
impl SessionTelemetry {
    /// 用本地 `.jsonl` 会话日志回填历史计量与请求明细（保留已有的实时 `speed_readings`）。
    pub fn hydrate_from_transcript(&mut self, src: &arcpi_contract::TranscriptTelemetry) {
        if self.live_model.is_none() {
            self.live_model = src.last_model.clone();
        }
        if let Some(win) = src.context_window.filter(|w| *w > 0) {
            self.context_window = Some(win);
        }
        if src.total_cost_microusd.is_some() {
            self.total_cost_microusd = src.total_cost_microusd;
        }
        let src_total = src.total_input_tokens
            + src.total_output_tokens
            + src.total_cache_read_tokens
            + src.total_cache_creation_tokens;
        let cur_total = self.total_input_tokens
            + self.total_output_tokens
            + self.total_cache_read
            + self.total_cache_creation;
        if src_total >= cur_total {
            self.total_input_tokens = src.total_input_tokens;
            self.total_output_tokens = src.total_output_tokens;
            self.total_cache_read = src.total_cache_read_tokens;
            self.total_cache_creation = src.total_cache_creation_tokens;
            self.last_input_tokens = src.last_input_tokens;
            self.last_output_tokens = src.last_output_tokens;
            self.last_cache_read = src.last_cache_read_tokens;
            self.last_cache_creation = src.last_cache_creation_tokens;
        }
        if !src.recent_requests.is_empty() {
            self.recent_requests = src.recent_requests.clone();
        }
    }

    /// 将累计统计重新同步到 `ChatThread` 的展示字段（恢复持久化后复用）。
    pub fn apply_to_thread(&self, thread: &mut ChatThread) {
        thread.telemetry = self.clone();
        thread.telemetry.first_token_at = None;
        if self.turn_speed_requests > 0 && self.turn_speed_ms > 0 {
            let rate = (self.turn_speed_tokens as f64 * 1000.0) / self.turn_speed_ms as f64;
            thread.tok_per_sec = rate.round() as u32;
        } else if self.session_speed_requests > 0 && self.session_speed_ms > 0 {
            let rate = (self.session_speed_tokens as f64 * 1000.0) / self.session_speed_ms as f64;
            thread.tok_per_sec = rate.round() as u32;
        }
        if !self.speed_readings.is_empty() {
            let rates: Vec<f64> = self
                .speed_readings
                .iter()
                .map(|(t, ms)| (*t as f64 * 1000.0) / (*ms as f64).max(1.0))
                .collect();
            let max_r = rates.iter().copied().fold(1.0_f64, f64::max);
            thread.speed_bars = rates
                .into_iter()
                .map(|r| ((r / max_r) * 9.0).round().clamp(1.0, 9.0) as u8)
                .collect();
        }
        let used_ctx = self
            .last_input_tokens
            .saturating_add(self.last_cache_read)
            .saturating_add(self.last_cache_creation);
        if let Some(win) = self.context_window.filter(|w| *w > 0) {
            thread.context_pct = ((used_ctx.saturating_mul(100)) / win).min(100) as u8;
            thread.context_used_label = format!(
                "{} / {}",
                format_compact_tokens(used_ctx),
                format_compact_tokens(win)
            );
        }
    }
}

/// 以紧凑中文单位格式化 token 计数（如 `19.9万`、`100万`、`1234`）。
pub fn format_compact_tokens(n: u64) -> String {
    if n >= 100_000_000 {
        format!("{:.2}亿", n as f64 / 100_000_000.0)
    } else if n >= 10_000 {
        let v = n as f64 / 10_000.0;
        if (v - v.round()).abs() < 0.05 {
            format!("{:.0}万", v.round())
        } else {
            format!("{v:.1}万")
        }
    } else {
        n.to_string()
    }
}
#[derive(Debug, Clone)]
pub struct ChatThread {
    /// 会话所属 Agent 的展示名（Claude Code / Codex / Pi），用于进程与事件文案。
    pub agent_label: String,
    pub items: Vec<ChatMessageItem>,
    /// 消息/展开状态版本号，渲染缓存据此重建。
    pub view_revision: u64,
    pub tok_per_sec: u32,
    pub context_pct: u8,
    pub context_used_label: String,
    pub speed_bars: Vec<u8>,
    pub nav_open: bool,
    pub nav_active_idx: usize,
    pub nav_hover_tick: Option<usize>,
    pub nav_items: Vec<NavCheckpoint>,
    /// 长会话分页渲染窗口（保留最近 N 条显示项）。
    pub render_limit: usize,
    /// 已手动展开的超长助手消息索引集合（按 items 索引）。
    pub expanded_long_messages: HashSet<usize>,
    pub git_repo_path: Option<String>,
    pub git_branch: Option<String>,
    pub git_upstream: Option<String>,
    pub git_has_remote: bool,
    pub git_ahead: usize,
    pub git_behind: usize,
    pub git_last_commit_subject: Option<String>,
    pub git_changes: Vec<arcpi_core::GitChangeEntry>,
    pub git_branches: Vec<(String, String)>,
    pub git_recent_commits: Vec<arcpi_core::GitCommitSummary>,
    pub git_stashes: Vec<arcpi_core::GitStashEntry>,
    pub git_probed: bool,
    pub git_revision: u64,
    pub git_search: TextFieldState,
    pub git_search_focused: bool,
    pub context_detail_open: bool,
    pub is_live: bool,
    pub is_streaming: bool,
    pub live_phase: LivePhase,
    pub live_status_hint: String,
    pub stream_started_at: Option<Instant>,
    pub external_session_id: Option<String>,
    /// 本次启动使用 resume_external_id 且尚未收到 SessionStarted（用于识别恢复点失效）。
    pub pending_resume: bool,
    pub pending_approvals: Vec<PendingApproval>,
    pub queued_prompts: Vec<crate::prompt_queue::QueuedPrompt>,
    pub last_error: Option<String>,
    /// 当启动失败原因为 `ProfileExecNotFound` 时记录缺失 CLI 上下文，供对话页展示安装引导条。
    pub missing_cli: Option<MissingCliContext>,
    /// 回合结束空闲后 Agent 推送的下一条对话提示语（空输入框按 `Tab` 填入）。
    pub prompt_suggestion: Option<String>,
    /// 对应 SQLite `sessions.id`；`Some` 表示真实 Claude Code 会话（可落库与恢复）。
    pub db_session_id: Option<SessionId>,
    /// 会话启动快照：Profile / 模型 / 权限模式（恢复时保持一致）。
    pub launch_profile_id: Option<ProfileId>,
    pub launch_model: Option<String>,
    pub launch_permission: Option<PermissionMode>,
    pub launch_effort: Option<String>,
    pub launch_fast_mode: Option<bool>,
    pub launch_ultracode: Option<bool>,
    /// 下一次启动是否以 resume_external_id 为源执行原生 fork。
    pub launch_fork_session: bool,
    /// Claude 会话实时配置（来自 initialize / control_response / system status）。
    pub model_catalog: Vec<arcpi_contract::AgentModelInfo>,
    /// Agent 实时暴露的斜杠命令 / 模板 / 技能。
    pub commands: Vec<arcpi_contract::AgentCommandInfo>,
    pub config_model: Option<String>,
    pub config_permission: Option<PermissionMode>,
    pub fast_mode_state: Option<String>,
    pub claude_code_version: Option<String>,
    pub telemetry: SessionTelemetry,
}
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionLaunchSnapshot {
    pub profile_id: Option<ProfileId>,
    pub model: Option<String>,
    pub permission: Option<PermissionMode>,
    pub effort: Option<String>,
    pub fast_mode: Option<bool>,
    pub ultracode: Option<bool>,
    pub fork_session: bool,
}
impl ChatThread {
    pub fn touch_view(&mut self) {
        self.view_revision = self.view_revision.wrapping_add(1);
    }

    pub fn sample_for(prompt: &str) -> Self {
        let user_text = if prompt.trim().is_empty() {
            "开始实现吧".to_owned()
        } else {
            prompt.trim().to_owned()
        };

        let mut thought = TraceStep::simple(
            1,
            TraceKind::Thought,
            "思考",
            "Implement Hindi.",
            Some("1.1s"),
        );
        thought.expanded = true;
        thought.thought_body = vec![
            "Implement Hindi. Need plan via set_plan (2+ steps). Tasks:".to_owned(),
            "1. Frontend: hi.ts translations ~680 keys, i18n/index.ts multi-language, Settings language picker 3 options, document title, isEnglish checks.".to_owned(),
            "2. Backend: MessageTranslator multi-language support hi-IN, translate messages.".to_owned(),
            "3. Layout audit Hindi in browser.".to_owned(),
            "4. Build/verify.".to_owned(),
            "Let me inspect files: en.ts full, index.ts already read, SettingsView, places using isEnglish/locale.".to_owned(),
        ];
        thought.thought_translated = vec![
            "实现印地语支持。先制定分步计划（2 步以上）：".to_owned(),
            "1. 前端：补全 hi.ts 约 680 条译文，接入多语言配置与设置页语言选择器。".to_owned(),
            "2. 后端：扩展 MessageTranslator 支持 hi-IN 并同步翻译错误消息。".to_owned(),
            "3. 浏览器核对印地语排版溢出情况。".to_owned(),
            "4. 构建并完成全量验证。".to_owned(),
            "先检查现有文件：完整读取 en.ts、index.ts、SettingsView 及语言判断位置。".to_owned(),
        ];

        let mut read_step = TraceStep::simple(
            2,
            TraceKind::ReadFile,
            "读取了",
            "wms-mobile/src/i18n/en.ts",
            None,
        );
        read_step.expanded = false;
        read_step.lines = vec![
            (
                Some(1),
                "export const en: Record<string, string> = {".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(2),
                "  \"请求失败\": \"Request failed\",".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(3),
                "  \"网络异常\": \"Network error\",".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(4),
                "  \"返回\": \"Back\",".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(5),
                "  \"主导航\": \"Main navigation\",".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(6),
                "  \"工作台\": \"Workbench\",".to_owned(),
                DiffLineKind::Context,
            ),
            (
                Some(7),
                "  \"任务\": \"Tasks\",".to_owned(),
                DiffLineKind::Context,
            ),
        ];
        read_step.extra_lines_note = Some("再显示 681 行".to_owned());

        let mut run_step = TraceStep::simple(
            3,
            TraceKind::RunCommand,
            "运行了",
            "grep -rn \"MessageTranslator\\|isEnglish\\|\\.localize\\|translator\" wms-s...",
            Some("297ms"),
        );
        run_step.command_text = Some(
            "grep -rn \"MessageTranslator\\|isEnglish\\|\\.localize\\|translator\" wms-springboot/src/main/java --include=*.java | grep -v \"MessageTranslator.java:\"".to_owned(),
        );
        run_step.lines = vec![
            (None, "wms-springboot/src/main/java/com/wms/common/MessageI18nAdvice.java:20:  private final".to_owned(), DiffLineKind::Context),
            (None, "wms-springboot/src/main/java/com/wms/common/MessageI18nAdvice.java:32:  if (locale == null)".to_owned(), DiffLineKind::Context),
            (None, "wms-springboot/src/main/java/com/wms/security/SecurityConfig.java:3:import com.wms.common".to_owned(), DiffLineKind::Context),
            (None, "wms-springboot/src/main/java/com/wms/security/DynamicSecurityFilter.java:31:  private final".to_owned(), DiffLineKind::Context),
        ];

        let mut edit_step = TraceStep::simple(
            4,
            TraceKind::EditFile,
            "编辑了",
            "wms-mobile/src/views/SettingsView.vue",
            None,
        );
        edit_step.additions = 7;
        edit_step.deletions = 5;
        edit_step.lines = vec![
            (Some(1), "const languageLabel = computed(() => (locale.value === 'en-US' ? 'English' : '中文'))".to_owned(), DiffLineKind::Removed),
            (Some(2), "const languageActions = computed(() => [".to_owned(), DiffLineKind::Removed),
            (Some(3), "  { name: '中文', subname: locale.value === 'zh-CN' ? t('当前') : '' },".to_owned(), DiffLineKind::Removed),
            (Some(4), "  { name: 'English', subname: locale.value === 'en-US' ? t('当前') : '' }".to_owned(), DiffLineKind::Removed),
            (Some(5), "])".to_owned(), DiffLineKind::Removed),
            (Some(1), "const languageLabel = computed(() => LOCALE_OPTIONS.find((item) => item.value === locale.value)?.label || '中文')".to_owned(), DiffLineKind::Added),
            (Some(2), "const languageActions = computed(() =>".to_owned(), DiffLineKind::Added),
            (Some(3), "  LOCALE_OPTIONS.map((item) => ({".to_owned(), DiffLineKind::Added),
            (Some(4), "    name: item.label,".to_owned(), DiffLineKind::Added),
            (Some(5), "    subname: locale.value === item.value ? t('当前') : ''".to_owned(), DiffLineKind::Added),
            (Some(6), "  }))".to_owned(), DiffLineKind::Added),
            (Some(7), ")".to_owned(), DiffLineKind::Added),
        ];

        let tool_step = TraceStep::simple(
            5,
            TraceKind::CallTool,
            "调用工具",
            "workspace_search · 查找语言选择器引用",
            Some("148ms"),
        );
        let search_step = TraceStep::simple(
            6,
            TraceKind::SearchFiles,
            "搜索了",
            "LOCALE_OPTIONS / isEnglish (匹配 14 处)",
            Some("92ms"),
        );
        let web_step = TraceStep::simple(
            7,
            TraceKind::WebFetch,
            "联网检索",
            "vant hi-IN locale pack documentation",
            Some("610ms"),
        );

        Self {
            agent_label: "Claude Code".to_owned(),
            view_revision: 0,
            items: vec![
                ChatMessageItem::User {
                    text: user_text,
                    source: "DESKTOP-C0OPL7K".to_owned(),
                    timestamp: "20 小时前".to_owned(),
                },
                ChatMessageItem::Trace(TraceGroup {
                    id: 1,
                    summary: "思考 1 次 · 读取 1 个文件 · 运行 1 条命令 · 编辑 1 个文件 · 调用工具 1 次"
                        .to_owned(),
                    expanded: true,
                    steps: vec![
                        thought,
                        read_step,
                        run_step,
                        edit_step,
                        tool_step,
                        search_step,
                        web_step,
                    ],
                }),
                ChatMessageItem::Assistant {
                    parts: vec![
                        (false, "接下来会先修改前端的语言层：在 ".to_owned()),
                        (true, "src/i18n/index.ts".to_owned()),
                        (false, " 与 ".to_owned()),
                        (true, "SettingsView.vue".to_owned()),
                        (false, " 中引入多语言字典和切换选项，点击上方任意步骤卡片可展开查看详情（支持 ".to_owned()),
                        (true, "原文 / 译文".to_owned()),
                        (false, " 与 Diff 预览）。".to_owned()),
                    ],
                    meta: "20 小时前 · 用时 41 秒 · 103.6万 token".to_owned(),
                    changes: Some(FileChangeSet {
                        id: 1,
                        expanded: false,
                        reverted: false,
                        files: vec![
                            ChangedFileEntry {
                                id: 101,
                                path: "wms-mobile/src/styles/base.css".to_owned(),
                                additions: 1,
                                deletions: 0,
                                expanded: false,
                                lines: vec![
                                    (
                                        Some(1),
                                        ".setting-group .van-cell {".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (
                                        Some(2),
                                        "  padding: 13px 14px;".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (
                                        Some(3),
                                        "  align-items: center;".to_owned(),
                                        DiffLineKind::Added,
                                    ),
                                    (
                                        Some(4),
                                        "  font-size: 14px;".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (
                                        Some(5),
                                        "  background: var(--surface);".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (Some(6), "}".to_owned(), DiffLineKind::Context),
                                ],
                                note: Some("No newline at end of file".to_owned()),
                            },
                            ChangedFileEntry {
                                id: 102,
                                path: "wms-mobile/src/i18n/index.ts".to_owned(),
                                additions: 4,
                                deletions: 1,
                                expanded: false,
                                lines: vec![
                                    (
                                        Some(1),
                                        "import { zhCN } from './zh-CN';".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (
                                        Some(2),
                                        "import { en } from './en';".to_owned(),
                                        DiffLineKind::Context,
                                    ),
                                    (
                                        Some(3),
                                        "import { hi } from './hi';".to_owned(),
                                        DiffLineKind::Added,
                                    ),
                                    (Some(4), String::new(), DiffLineKind::Context),
                                    (
                                        Some(5),
                                        "export const messages = { zhCN, en };".to_owned(),
                                        DiffLineKind::Removed,
                                    ),
                                    (
                                        Some(5),
                                        "export const messages = {".to_owned(),
                                        DiffLineKind::Added,
                                    ),
                                    (
                                        Some(6),
                                        "  zhCN, en, hi,".to_owned(),
                                        DiffLineKind::Added,
                                    ),
                                    (Some(7), "};".to_owned(), DiffLineKind::Added),
                                ],
                                note: None,
                            },
                        ],
                    }),
                },
            ],
            tok_per_sec: 23,
            context_pct: 20,
            context_used_label: "19.9万 / 100万".to_owned(),
            speed_bars: vec![2, 2, 1, 2, 2, 1, 8, 1, 1, 1, 1, 1],
            nav_open: false,
            nav_active_idx: 0,
            nav_hover_tick: None,
            nav_items: vec![NavCheckpoint {
                label: prompt.trim().chars().take(24).collect::<String>(),
                date: "刚刚".to_owned(),
                item_idx: 0,
            }],
            render_limit: 80,
            expanded_long_messages: HashSet::new(),
            git_repo_path: None,
            git_branch: None,
            git_upstream: None,
            git_has_remote: false,
            git_ahead: 0,
            git_behind: 0,
            git_last_commit_subject: None,
            git_changes: Vec::new(),
            git_branches: Vec::new(),
            git_recent_commits: Vec::new(),
            git_stashes: Vec::new(),
            git_probed: false,
            git_revision: 0,
            git_search: TextFieldState::new("查找或新建分支"),
            git_search_focused: false,
            context_detail_open: false,
            is_live: false,
            is_streaming: false,
            live_phase: LivePhase::Idle,
            live_status_hint: String::new(),
            stream_started_at: None,
            external_session_id: None,
            pending_resume: false,
            pending_approvals: Vec::new(),
            queued_prompts: Vec::new(),
            last_error: None,
            missing_cli: None,
            prompt_suggestion: None,
            db_session_id: None,
            launch_profile_id: None,
            launch_model: None,
            launch_permission: None,
            launch_effort: None,
            launch_fast_mode: None,
            launch_ultracode: None,
            launch_fork_session: false,
            model_catalog: Vec::new(),
            commands: Vec::new(),
            config_model: None,
            config_permission: None,
            fast_mode_state: None,
            claude_code_version: None,
            telemetry: SessionTelemetry::default(),
        }
    }

    /// 创建接入真实 Agent 进程的空白流式会话线程。
    pub fn live_for(prompt: &str) -> Self {
        let user_text = prompt.trim().to_owned();
        let mut thread = Self {
            agent_label: "Claude Code".to_owned(),
            view_revision: 0,
            items: vec![ChatMessageItem::User {
                text: user_text,
                source: "本机".to_owned(),
                timestamp: "刚刚".to_owned(),
            }],
            tok_per_sec: 0,
            context_pct: 0,
            context_used_label: "等待响应".to_owned(),
            speed_bars: vec![1; 12],
            nav_open: false,
            nav_active_idx: 0,
            nav_hover_tick: None,
            nav_items: Vec::new(),
            render_limit: 80,
            expanded_long_messages: HashSet::new(),
            git_repo_path: None,
            git_branch: None,
            git_upstream: None,
            git_has_remote: false,
            git_ahead: 0,
            git_behind: 0,
            git_last_commit_subject: None,
            git_changes: Vec::new(),
            git_branches: Vec::new(),
            git_recent_commits: Vec::new(),
            git_stashes: Vec::new(),
            git_probed: false,
            git_revision: 0,
            git_search: TextFieldState::new("查找或新建分支"),
            git_search_focused: false,
            context_detail_open: false,
            is_live: true,
            is_streaming: true,
            live_phase: LivePhase::StartingSession,
            live_status_hint: "初始化本地进程与工具环境".to_owned(),
            stream_started_at: Some(Instant::now()),
            external_session_id: None,
            pending_resume: false,
            pending_approvals: Vec::new(),
            queued_prompts: Vec::new(),
            last_error: None,
            missing_cli: None,
            prompt_suggestion: None,
            db_session_id: None,
            launch_profile_id: None,
            launch_model: None,
            launch_permission: None,
            launch_effort: None,
            launch_fast_mode: None,
            launch_ultracode: None,
            launch_fork_session: false,
            model_catalog: Vec::new(),
            commands: Vec::new(),
            config_model: None,
            config_permission: None,
            fast_mode_state: None,
            claude_code_version: None,
            telemetry: SessionTelemetry::default(),
        };
        thread.sync_nav_items();
        thread
    }

    pub fn set_agent_label(&mut self, agent: &str) {
        let trimmed = agent.trim();
        if trimmed.is_empty() {
            return;
        }
        self.agent_label = match trimmed.to_ascii_lowercase().as_str() {
            "claude" | "claude code" => "Claude Code".to_owned(),
            "codex" => "Codex".to_owned(),
            "pi" => "Pi".to_owned(),
            _ => trimmed.to_owned(),
        };
    }

    pub fn agent_cli_executable(&self) -> &'static str {
        let lower = self.agent_label.to_ascii_lowercase();
        if lower.contains("codex") {
            "codex"
        } else if lower.contains("pi") {
            "pi"
        } else {
            "claude"
        }
    }

    /// 根据真实消息流同步生成可点击跳转的导航节点列表。
    pub fn sync_nav_items(&mut self) {
        let turns: Vec<NavCheckpoint> = self
            .items
            .iter()
            .enumerate()
            .filter_map(|(idx, item)| match item {
                ChatMessageItem::User {
                    text, timestamp, ..
                } => Some(NavCheckpoint {
                    label: text.chars().take(26).collect(),
                    date: timestamp.clone(),
                    item_idx: idx,
                }),
                _ => None,
            })
            .collect();
        if !turns.is_empty() {
            self.nav_items = turns;
            if self.nav_active_idx >= self.nav_items.len() {
                self.nav_active_idx = self.nav_items.len() - 1;
            }
        }
    }

    /// 快速刷新 Git 状态：更新分支/上游/ab/变更，同一仓库保留已懒加载的分支列表与提交历史。
    pub fn apply_git_fast_info(&mut self, dir: &str, info: Option<arcpi_core::GitRepoInfo>) {
        self.git_probed = true;
        self.git_revision = self.git_revision.wrapping_add(1);
        match info {
            Some(repo) => {
                let same_repo = self.git_repo_path.as_deref() == Some(dir);
                self.git_repo_path = Some(dir.to_owned());
                self.git_branch = Some(repo.branch);
                self.git_upstream = repo.upstream;
                self.git_has_remote = repo.has_remote;
                self.git_ahead = repo.ahead;
                self.git_behind = repo.behind;
                self.git_changes = repo.changes;
                if !same_repo {
                    self.git_branches.clear();
                    self.git_recent_commits.clear();
                    self.git_stashes.clear();
                    self.git_last_commit_subject = None;
                }
            }
            None => {
                self.git_repo_path = None;
                self.git_branch = None;
                self.git_upstream = None;
                self.git_has_remote = false;
                self.git_ahead = 0;
                self.git_behind = 0;
                self.git_last_commit_subject = None;
                self.git_changes.clear();
                self.git_branches.clear();
                self.git_recent_commits.clear();
                self.git_stashes.clear();
            }
        }
    }

    /// 从真实本地 Git 仓库探测结果刷新分支信息（非 Git 目录自动隐藏按钮）。
    pub fn apply_git_info(&mut self, dir: &str, info: Option<arcpi_core::GitRepoInfo>) {
        self.git_probed = true;
        self.git_revision = self.git_revision.wrapping_add(1);
        match info {
            Some(repo) => {
                self.git_repo_path = Some(dir.to_owned());
                self.git_branch = Some(repo.branch);
                self.git_upstream = repo.upstream;
                self.git_has_remote = repo.has_remote;
                self.git_ahead = repo.ahead;
                self.git_behind = repo.behind;
                self.git_last_commit_subject = repo.last_commit_subject;
                self.git_changes = repo.changes;
                self.git_branches = repo
                    .branches
                    .into_iter()
                    .map(|b| (b.name, b.relative_time))
                    .collect();
                self.git_recent_commits = repo.recent_commits;
                self.git_stashes = repo.stashes;
            }
            None => {
                self.git_repo_path = None;
                self.git_branch = None;
                self.git_upstream = None;
                self.git_has_remote = false;
                self.git_ahead = 0;
                self.git_behind = 0;
                self.git_last_commit_subject = None;
                self.git_changes.clear();
                self.git_branches.clear();
                self.git_recent_commits.clear();
                self.git_stashes.clear();
            }
        }
    }
}
#[derive(Debug, Clone)]
pub struct NewChatDraft {
    pub input: TextFieldState,
    pub focused: bool,
    pub host: HostKind,
    pub project_id: Option<u64>,
    pub project_search: TextFieldState,
    pub project_search_focused: bool,
    pub approval: ApprovalMode,
    pub agent: String,
    pub model_name: String,
    /// 用户是否在模型菜单中显式选择了模型（优先级：本次选择 > Profile 默认 > 内置默认）。
    pub model_explicit: bool,
    /// 新建会话指定的 Agent Profile（None 表示按 Agent 类型自动选择）。
    pub profile_id: Option<ProfileId>,
    pub effort: EffortLevel,
    pub fast_mode: bool,
    pub ultracode: bool,
}
impl Default for NewChatDraft {
    fn default() -> Self {
        Self {
            input: TextFieldState::new_multiline("描述一个任务..."),
            focused: false,
            host: HostKind::ThisPc,
            project_id: None,
            project_search: TextFieldState::new("搜索项目..."),
            project_search_focused: false,
            approval: ApprovalMode::AskBeforeEdit,
            agent: "Claude".to_owned(),
            model_name: "default".to_owned(),
            model_explicit: false,
            profile_id: None,
            effort: EffortLevel::Medium,
            fast_mode: false,
            ultracode: false,
        }
    }
}
impl NewChatDraft {
    pub fn model_button_label(&self) -> String {
        if self.model_name == "default" {
            format!("默认模型 {}", self.effort.label())
        } else {
            format!("{} {}", self.model_name, self.effort.label())
        }
    }

    pub fn active_model_desc(&self) -> &'static str {
        if self.model_name == "default" {
            return "使用 CLI 默认模型";
        }
        MODEL_PRESETS
            .iter()
            .find(|p| p.agent == self.agent && p.model_name == self.model_name)
            .map(|p| p.desc)
            .unwrap_or("CLI 实时模型")
    }
}
#[derive(Debug, Clone)]
pub struct PaneTab {
    pub id: u64,
    pub kind: TabKind,
    pub path: String,
    pub agent: Option<String>,
    pub history: Vec<String>,
    pub history_idx: usize,
    pub selected: Option<String>,
    /// 对话线程键：真实 Claude 会话使用 `SessionId` 字符串避免同名标题碰撞；Mock/文件标签回退 `path`。
    pub thread_key: Option<String>,
}
impl PaneTab {
    pub fn new(id: u64, path: impl Into<String>) -> Self {
        let p = path.into();
        Self {
            id,
            kind: TabKind::Workspace,
            history: vec![p.clone()],
            history_idx: 0,
            path: p,
            agent: None,
            selected: None,
            thread_key: None,
        }
    }

    pub fn new_settings(id: u64) -> Self {
        Self {
            id,
            kind: TabKind::Settings,
            path: "设置".to_owned(),
            agent: None,
            history: vec!["设置".to_owned()],
            history_idx: 0,
            selected: None,
            thread_key: None,
        }
    }

    pub fn new_chat(id: u64) -> Self {
        Self {
            id,
            kind: TabKind::NewChat,
            path: "新对话".to_owned(),
            agent: None,
            history: vec!["新对话".to_owned()],
            history_idx: 0,
            selected: None,
            thread_key: None,
        }
    }

    pub fn is_chat_tab(&self) -> bool {
        self.kind == TabKind::NewChat || (self.kind == TabKind::Workspace && self.agent.is_some())
    }

    pub fn new_session(id: u64, project_name: &str, session_title: &str, agent: &str) -> Self {
        let path = format!("{project_name}/{session_title}");
        Self {
            id,
            kind: TabKind::Workspace,
            history: vec![path.clone()],
            history_idx: 0,
            path,
            agent: Some(agent.to_owned()),
            selected: None,
            thread_key: None,
        }
    }

    pub fn with_thread_key(mut self, key: impl Into<String>) -> Self {
        self.thread_key = Some(key.into());
        self
    }

    /// 对话线程在 `FmState.chat_threads` 中的键。
    pub fn chat_key(&self) -> &str {
        self.thread_key.as_deref().unwrap_or(&self.path)
    }

    pub fn display_title(&self) -> String {
        if self.kind == TabKind::Settings {
            return "设置".to_owned();
        }
        if self.kind == TabKind::NewChat {
            return "新对话".to_owned();
        }
        if self.agent.is_some() {
            if let Some((_, title)) = self.path.rsplit_once('/') {
                if !title.is_empty() {
                    return title.to_owned();
                }
            }
        }
        if self.path == "D:\\" || self.path == "C:\\" {
            return self.path.clone();
        }
        self.path
            .trim_end_matches('\\')
            .rsplit('\\')
            .next()
            .unwrap_or(&self.path)
            .to_owned()
    }

    pub fn navigate(&mut self, target: String) {
        if self.path == target {
            return;
        }
        self.history.truncate(self.history_idx + 1);
        self.history.push(target.clone());
        self.history_idx = self.history.len() - 1;
        self.path = target;
        self.selected = None;
    }

    pub fn can_back(&self) -> bool {
        self.history_idx > 0
    }

    pub fn can_forward(&self) -> bool {
        self.history_idx + 1 < self.history.len()
    }

    pub fn go_back(&mut self) -> bool {
        if !self.can_back() {
            return false;
        }
        self.history_idx -= 1;
        self.path = self.history[self.history_idx].clone();
        self.selected = None;
        true
    }

    pub fn go_forward(&mut self) -> bool {
        if !self.can_forward() {
            return false;
        }
        self.history_idx += 1;
        self.path = self.history[self.history_idx].clone();
        self.selected = None;
        true
    }

    pub fn go_up(&mut self) -> bool {
        if self.path == "D:\\" || self.path == "C:\\" || self.path == "此电脑" {
            if self.path != "此电脑" {
                self.navigate("此电脑".to_owned());
                return true;
            }
            return false;
        }
        if let Some(parent) = parent_of(&self.path) {
            self.navigate(parent);
            return true;
        }
        false
    }
}
pub fn parent_of(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('\\');
    if !trimmed.contains('\\') {
        return None;
    }
    let (parent, _) = trimmed.rsplit_once('\\')?;
    if parent.ends_with(':') {
        Some(format!("{parent}\\"))
    } else {
        Some(parent.to_owned())
    }
}
#[derive(Debug, Clone)]
pub enum UndoAction {
    RestoreArchivedProject {
        project_id: u64,
    },
    RestoreDeletedProject {
        project: HostProject,
    },
    RestoreArchivedSession {
        project_id: u64,
        session_id: u64,
    },
    RestoreDeletedSession {
        project_id: u64,
        session: ProjectSession,
    },
}
#[derive(Debug, Clone)]
pub struct OperationLog {
    pub id: u64,
    pub label: String,
    pub detail: String,
    pub timestamp: String,
}
#[derive(Debug, Clone)]
pub struct ToastNotice {
    pub message: String,
    pub can_undo: bool,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteTarget {
    Navigate(String),
    Command(&'static str),
    OpenSession { project_id: u64, session_id: u64 },
    NewChatInProject { project_id: u64 },
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteCandidate {
    pub label: String,
    pub hint: &'static str,
    pub target: PaletteTarget,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostKind {
    ThisPc,
    Wsl,
}
impl HostKind {
    /// 根据项目根路径推断宿主类型：本机 WSL UNC 路径归入 `Wsl`，其余归入 `ThisPc`。
    pub fn for_project_path(path: &str) -> Self {
        if arcpi_contract::wsl_target_for_path(path).is_some() {
            Self::Wsl
        } else {
            Self::ThisPc
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ThisPc => "此电脑",
            Self::Wsl => "WSL",
        }
    }

    pub fn section_id(self) -> SidebarSectionId {
        match self {
            Self::ThisPc => SidebarSectionId::ThisPc,
            Self::Wsl => SidebarSectionId::Wsl,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ProjectSortMode {
    Recent,
    #[default]
    Manual,
}
impl ProjectSortMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "按时间排序",
            Self::Manual => "手动拖动排序",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SessionSortMode {
    #[default]
    RecentActive,
    CreatedTime,
    Name,
    Custom,
}
impl SessionSortMode {
    pub const ALL: [Self; 4] = [
        Self::RecentActive,
        Self::CreatedTime,
        Self::Name,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::RecentActive => "最近活跃",
            Self::CreatedTime => "创建时间",
            Self::Name => "名称",
            Self::Custom => "自定义排序",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectSession {
    pub id: u64,
    pub title: String,
    pub agent: String,
    pub created_rank: u64,
    pub active_rank: u64,
    pub pinned: bool,
    pub archived: bool,
    /// 对应 SQLite `sessions.id`；`None` 表示仅存在于 UI Mock 数据。
    pub db_session_id: Option<SessionId>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostProject {
    pub id: u64,
    pub host: HostKind,
    pub name: String,
    pub path: String,
    pub updated_rank: u64,
    pub pinned_local: bool,
    pub pinned_global: bool,
    pub archived: bool,
    pub expanded: bool,
    pub session_sort: SessionSortMode,
    pub show_archived_sessions: bool,
    /// 对应 SQLite `spaces.id`（仅此电脑真实目录项目）；`None` 为 UI 演示项目。
    pub db_space_id: Option<SpaceId>,
    pub sessions: Vec<ProjectSession>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsCategory {
    #[default]
    General,
    Appearance,
    Chat,
    Notifications,
    Shortcuts,
    Account,
    Browser,
    Remote,
    Agents,
    ModelApi,
    Memory,
    Bots,
    DevTools,
    Permissions,
    Usage,
    Storage,
    Updates,
    About,
}
impl SettingsCategory {
    pub const GROUPS: [&'static [Self]; 3] = [
        &[
            Self::General,
            Self::Appearance,
            Self::Chat,
            Self::Notifications,
            Self::Shortcuts,
            Self::Account,
            Self::Browser,
        ],
        &[
            Self::Remote,
            Self::Agents,
            Self::ModelApi,
            Self::Memory,
            Self::Bots,
            Self::DevTools,
            Self::Permissions,
            Self::Usage,
            Self::Storage,
        ],
        &[Self::Updates, Self::About],
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "通用",
            Self::Appearance => "外观",
            Self::Chat => "对话",
            Self::Notifications => "通知",
            Self::Shortcuts => "快捷键",
            Self::Account => "账号",
            Self::Browser => "浏览器",
            Self::Remote => "远程控制",
            Self::Agents => "智能体",
            Self::ModelApi => "模型API",
            Self::Memory => "记忆",
            Self::Bots => "Bots",
            Self::DevTools => "开发工具",
            Self::Permissions => "权限",
            Self::Usage => "用量",
            Self::Storage => "存储",
            Self::Updates => "更新",
            Self::About => "关于",
        }
    }

    /// 尚未接入真实能力的占位分类，在设置侧栏中隐藏以减少噪音。
    pub fn is_placeholder(self) -> bool {
        matches!(self, Self::Memory | Self::Bots)
    }

    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "通用 语言 启动 后台 托盘 重置",
            Self::Appearance => "外观 主题 暗色 浅色 柔灰 字号 侧栏",
            Self::Chat => "对话 流式 markdown 换行",
            Self::Notifications => "通知 审批 声音 提示",
            Self::Shortcuts => "快捷键 键位 ctrl",
            Self::Account => "账号 登录 同步",
            Self::Browser => "浏览器 链接 预览",
            Self::Remote => "远程控制 安卓 android 配对 手机 remote wsl ssh 主机",
            Self::Agents => "智能体 claude codex pi cli",
            Self::ModelApi => "模型 api key 端点",
            Self::Memory => "记忆 上下文 知识",
            Self::Bots => "bots 机器人 自动化",
            Self::DevTools => "开发工具 日志 终端 调试",
            Self::Permissions => "权限 审批 安全 manual",
            Self::Usage => "用量 token 配额 统计",
            Self::Storage => "存储 sqlite 数据库 缓存",
            Self::Updates => "更新 版本 检查",
            Self::About => "关于 arcpi 许可 agpl-3.0 agpl",
        }
    }

    pub fn all() -> Vec<Self> {
        Self::GROUPS.into_iter().flatten().copied().collect()
    }
}
#[derive(Debug, Clone)]
pub struct SettingsState {
    pub active: SettingsCategory,
    pub search: TextFieldState,
    pub search_focused: bool,
    pub tab_strip_place: TabStripPlace,
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub keep_running_in_bg: bool,
    pub stream_markdown: bool,
    pub enter_to_send: bool,
    pub notify_on_approval: bool,
    pub notify_on_complete: bool,
    pub browser_open_external: bool,
    pub remote_wsl_auto_detect: bool,
    /// 是否启用 Android 远程访问（持久化偏好；启动时按此尝试启动远程服务）。
    pub remote_enabled: bool,
    /// 是否允许远程服务监听局域网/虚拟网卡地址（默认仅 127.0.0.1）。
    pub remote_allow_lan: bool,
    /// 远程服务监听端口（默认 `4567`，范围 `1024..=65535`）。
    pub remote_port: u16,
    /// 局域网模式下绑定的指定 IPv4（`None` 表示全部网卡 `0.0.0.0`）。
    pub remote_bind_ip: Option<String>,
    /// 自托管加密中继地址（`http://host:4568`）。
    pub remote_relay_url: Option<String>,
    /// 自托管加密中继访问密钥（导出设置时自动脱敏）。
    pub remote_relay_key: Option<String>,
    /// 远程访问服务/配对/设备的瞬态展示状态（不持久化）。
    pub remote: crate::remote_ui::RemoteAccessUiState,
    pub remember_memory_across_sessions: bool,
    pub auto_check_updates: bool,
    pub reduce_motion: bool,
    /// 右侧终端使用的 shell：`cmd` / `powershell` / `pwsh` / `wsl:<distro>`。
    pub terminal_shell: String,
    /// 右侧终端字号（px，10.0..=22.0；Ctrl+= / Ctrl+- / Ctrl+0 调整）。
    pub terminal_font_size: f32,
    /// P0/P1 扩展设置项。
    pub ext: crate::settings_extras::ExtendedSettings,
    /// 最近一次本地存储空间扫描缓存（瞬态，不持久化）。
    pub storage_scan: Option<crate::settings_extras::StorageScanReport>,
    /// 最近一次探测到的系统 Git CLI 版本文本（瞬态）。
    pub git_cli_status: Option<String>,
    /// 全部重置按钮的二次确认武装状态（瞬态）。
    pub confirm_reset_all: bool,
    /// 已归档会话删除二次确认目标 `(project_id, session_id)`（瞬态）。
    pub confirm_delete_archived: Option<(u64, u64)>,
    /// Git Diff 预览是否展开全部行（瞬态）。
    pub git_diff_expanded: bool,
    /// 最近一次点击复制的控件 ID 与时间，用于 1.5s 对勾态反馈（瞬态）。
    pub copied_feedback: Option<(String, Instant)>,
}
impl Default for SettingsState {
    fn default() -> Self {
        Self {
            active: SettingsCategory::General,
            search: TextFieldState::new("查找设置"),
            search_focused: false,
            tab_strip_place: TabStripPlace::TitleBar,
            launch_on_startup: true,
            show_tray_icon: true,
            keep_running_in_bg: true,
            stream_markdown: true,
            enter_to_send: true,
            notify_on_approval: true,
            notify_on_complete: true,
            browser_open_external: true,
            remote_wsl_auto_detect: true,
            remote_enabled: false,
            remote_allow_lan: false,
            remote_port: 4567,
            remote_bind_ip: None,
            remote_relay_url: None,
            remote_relay_key: None,
            remote: crate::remote_ui::RemoteAccessUiState::default(),
            remember_memory_across_sessions: true,
            auto_check_updates: true,
            reduce_motion: false,
            terminal_shell: "powershell".to_owned(),
            terminal_font_size: 13.0,
            ext: crate::settings_extras::ExtendedSettings::default(),
            storage_scan: None,
            git_cli_status: None,
            confirm_reset_all: false,
            confirm_delete_archived: None,
            git_diff_expanded: false,
            copied_feedback: None,
        }
    }
}
impl SettingsState {
    pub fn matches_query(&self, cat: SettingsCategory) -> bool {
        let q = self.search.value.trim().to_lowercase();
        if q.is_empty() {
            return true;
        }
        cat.label().to_lowercase().contains(&q) || cat.keywords().to_lowercase().contains(&q)
    }

    pub fn filtered_groups(&self) -> Vec<Vec<SettingsCategory>> {
        SettingsCategory::GROUPS
            .into_iter()
            .map(|group| {
                group
                    .iter()
                    .copied()
                    .filter(|c| self.matches_query(*c))
                    .collect::<Vec<_>>()
            })
            .filter(|g| !g.is_empty())
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MentionTarget {
    NewChat,
    Chat,
}

#[derive(Debug, Clone)]
pub enum FmOverlay {
    SortMenu,
    ViewMenu,
    WorkspaceMenu,
    SearchOptions,
    LayoutMenu,
    NewChatAttachMenu,
    NewChatApprovalMenu,
    NewChatModelMenu,
    SidebarSearchPopup,
    NewChatProfileMenu,
    NewChatHostMenu,
    NewChatProjectMenu,
    ChatGitMenu,
    ChatSpeedMenu,
    ChatContextMenu,
    ChatMoreMenu,
    RightPanelNewTabMenu,
    TopTabMenu {
        idx: usize,
    },
    FavoriteSessionMenu {
        chat_key: String,
    },
    RightPanelTabMenu {
        idx: usize,
    },
    RightPanelTabListMenu,
    RightPanelFileMenu {
        path: String,
        name: String,
        is_dir: bool,
    },
    RightPanelFilesMenu {
        tab_id: u64,
    },
    RightPanelTerminalShellMenu {
        tab_id: u64,
    },
    RightPanelTerminalMenu {
        tab_id: u64,
    },
    HostSortMenu {
        host: HostKind,
    },
    ProjectMenu {
        project_id: u64,
        sort_submenu_open: bool,
    },
    SessionMenu {
        project_id: u64,
        session_id: u64,
    },
    RenameSessionModal {
        project_id: u64,
        session_id: u64,
        input: TextFieldState,
    },
    RenameRightPanelTabModal {
        idx: usize,
        input: TextFieldState,
    },
    AddProjectModal {
        host: HostKind,
        input: TextFieldState,
    },
    RenameProjectModal {
        project_id: u64,
        input: TextFieldState,
    },
    CommandPalette {
        input: TextFieldState,
        selected: usize,
    },
    QuickPreview {
        entry: MockEntry,
        preview: Option<String>,
    },
    FileEntryMenu {
        entry: MockEntry,
        x: f32,
        y: f32,
    },
    NewFolderModal {
        input: TextFieldState,
    },
    ConfirmSessionAction {
        project_id: u64,
        session_id: u64,
        action: SessionConfirmAction,
    },
    ConfirmGitAction {
        repo_path: String,
        title: String,
        detail: String,
        confirm_label: String,
        action: GitConfirmKind,
    },
    ProfileEditorModal(Box<ProfileEditorState>),
    AgentInstallModal(AgentInstallModalState),
    PathMentionMenu {
        target: MentionTarget,
        query: String,
        entries: Vec<String>,
        selected: usize,
        start_byte: usize,
    },
    ForwardToSessionMenu {
        text: String,
    },
    ApprovalTextInput {
        tab_key: String,
        approval_id: String,
        question_idx: usize,
        title: String,
        secret: bool,
        input: TextFieldState,
    },
    ShortcutsHelp,
}

/// Agent 模板编辑弹窗状态。
#[derive(Debug, Clone)]
pub struct ProfileEditorState {
    pub profile_id: Option<ProfileId>,
    pub kind: AgentKind,
    pub name: TextFieldState,
    pub executable: TextFieldState,
    pub model: TextFieldState,
    pub extra_args: TextFieldState,
    pub permission_mode: PermissionMode,
    pub focus: usize,
    pub error: Option<String>,
}

/// 安装前置依赖的异步探测状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstallDepStatus {
    Checking,
    Available(String),
    Missing,
}

/// 对话启动遇到 `ProfileExecNotFound` 时保存的引导上下文。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingCliContext {
    pub kind: AgentKind,
    pub profile_id: Option<ProfileId>,
    pub wsl_distro: Option<String>,
    pub error: String,
}

/// Agent 安装确认弹窗状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentInstallModalState {
    pub kind: AgentKind,
    pub profile_id: Option<ProfileId>,
    pub wsl_distro: Option<String>,
    pub selected_route_id: String,
}

/// 运行中会话需要二次确认的归档/删除操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionConfirmAction {
    Archive,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitConfirmKind {
    DiscardFile { rel_path: String, untracked: bool },
    DiscardGroup { files: Vec<(String, bool)> },
    DropStash { stash_ref: String },
}

/// 仿文件管理器 Mock 状态机（独立于 arcpi-core，方便后期替换为 Agent 会话数据源）。
pub struct FmState {
    pub next_id: u64,
    pub sidebar_collapsed: bool,
    pub sidebar_search: TextFieldState,
    pub sidebar_search_focused: bool,
    pub sidebar_search_selected: usize,
    pub sidebar_filter: crate::sidebar_model::SidebarFilter,
    pub sidebar_nav_index: usize,
    pub sidebar_keyboard_active: bool,
    pub sidebar_sections: Vec<SidebarSectionConfig>,
    pub host_projects: Vec<HostProject>,
    pub this_pc_sort: ProjectSortMode,
    pub wsl_sort: ProjectSortMode,
    pub wsl_distros: Vec<arcpi_contract::WslDistroInfo>,
    pub wsl_distros_loading: bool,
    pub wsl_distros_error: Option<String>,
    pub wsl_selected_distro: Option<String>,
    pub wsl_browser: crate::wsl_browser_ui::WslBrowserState,
    /// 各 WSL 发行版独立的 CLI 探测结果（`distro -> { "claude"|"codex"|"pi" -> 版本或"未安装" }`），与 Windows 本机 `profiles` 隔离。
    pub wsl_agent_versions:
        std::collections::BTreeMap<String, std::collections::BTreeMap<String, String>>,
    /// 正在执行 CLI 探测的 WSL 发行版名称集合。
    pub wsl_probing_distros: std::collections::HashSet<String>,
    pub project_rank_seq: u64,
    pub tabs: Vec<PaneTab>,
    pub active_tab_idx: usize,
    pub last_chat_tab_id: Option<u64>,
    /// 左右并排显示的标签 id（从左到右）；长度 ≥ 2 时进入分屏模式。
    pub tiled_panes: Vec<u64>,
    /// 与 `tiled_panes` 等长的宽度权重。
    pub pane_ratios: Vec<f32>,
    /// 当前最大化（专注）的标签 id；仅分屏模式下有效。
    pub maximized_pane: Option<u64>,
    pub dual_pane_enabled: bool,
    pub secondary_path: String,
    pub secondary_history: Vec<String>,
    pub secondary_history_idx: usize,
    pub secondary_selected: Option<String>,
    pub focused_secondary: bool,
    pub aux_panel: AuxiliaryPanel,
    pub right_panel: RightPanelState,
    /// 按会话 `chat_key` 隔离缓存的右侧边栏状态（切换标签时 O(1) 交换）。
    pub right_panels: HashMap<String, RightPanelState>,
    pub show_hidden: bool,
    pub search_query: TextFieldState,
    pub search_focused: bool,
    /// 主工作区可编辑地址栏。
    pub path_input: TextFieldState,
    pub path_input_focused: bool,
    pub search_include_subfolders: bool,
    pub search_folders_only: bool,
    pub folder_prefs: HashMap<String, FolderPrefs>,
    pub undo_stack: Vec<UndoAction>,
    pub operations: Vec<OperationLog>,
    pub toast: Option<ToastNotice>,
    pub overlay: Option<FmOverlay>,
    pub menu_anchor: Option<(f32, f32)>,
    pub settings_open: bool,
    pub settings: SettingsState,
    pub new_chat: NewChatDraft,
    pub chat_threads: HashMap<String, ChatThread>,
    pub chat_reply_input: TextFieldState,
    pub chat_reply_focused: bool,
    pub chat_input_history: crate::composer_extras::InputHistoryState,
    pub composer_attachments: Vec<crate::composer_extras::ComposerAttachment>,
    pub composer_height: f32,
    pub composer_drag: Option<(f32, f32)>,
    /// 右侧拓展栏终端输入框是否持有焦点。
    pub right_terminal_focused: bool,
    /// 正在异步检测的 Agent 模板。
    pub probing_profile: Option<ProfileId>,
    /// 启动期首次静默 CLI 探测是否已完成（避免启动瞬间误闪空态引导卡）。
    pub initial_probe_done: bool,
    /// 本会话用户是否已关闭新用户安装引导卡。
    pub install_guide_dismissed: bool,
    /// 安装弹窗前置依赖的异步探测结果（键如 `"local:powershell"` / `"wsl:Ubuntu:curl"`）。
    pub install_dep_probes: std::collections::BTreeMap<String, InstallDepStatus>,
    /// 是否正在执行「全部检测」。
    pub probing_all_profiles: bool,
    /// 「全部检测」尚未返回的 Profile ID 集合。
    pub probing_batch_ids: HashSet<ProfileId>,
    /// 分屏/会话切换时按会话线程键保存的输入草稿。
    pub chat_drafts: HashMap<String, TextFieldState>,
    dir_cache: Rc<RefCell<HashMap<String, CachedDir>>>,
    pub dir_ui: RefCell<HashMap<String, DirUiState>>,
    pub search_cache: RefCell<HashMap<String, (String, Vec<MockEntry>)>>,
    pub search_pending: RefCell<HashSet<String>>,
    pub new_folder_counter: usize,
    /// 从 SQLite `agent_profiles` 恢复的真实 Agent 模板。
    pub profiles: Vec<AgentProfileRecord>,
    /// 最近一次 Claude Code `initialize` 返回的模型目录（新会话模型选择器复用）。
    pub claude_models: Vec<arcpi_contract::AgentModelInfo>,
    /// 最近一次 Codex `model/list` 返回的模型目录。
    pub codex_models: Vec<arcpi_contract::AgentModelInfo>,
    /// 最近一次 Pi `get_available_models` 返回的模型目录。
    pub pi_models: Vec<arcpi_contract::AgentModelInfo>,
    /// 按线程键保存的启动快照（Profile/模型/权限），随 ui_state 持久化。
    pub launch_snapshots: HashMap<String, SessionLaunchSnapshot>,
    /// 按线程键保存的真实会话计量（模型/速度/上下文），随 ui_state 持久化。
    pub telemetry_snapshots: HashMap<String, SessionTelemetry>,
    /// 会话内切换 Agent 后待继承的上一 Agent 显示名（线程键 -> 来源 Agent），下一次发送时注入交接上下文。
    pub pending_agent_handoff: HashMap<String, String>,
    /// 审批自由文本/密钥输入回答：approval_id -> (question_idx -> answer)。
    pub approval_text_answers: HashMap<String, HashMap<usize, String>>,
    /// 模型弹窗键盘导航高亮索引（`↑↓` 移动，`Enter` 选择）。
    pub model_menu_highlight: Option<usize>,
    /// 模型弹窗搜索筛选关键字。
    pub model_menu_query: String,
    /// 各会话显示块的真实渲染高度探针（线程键 -> 显示块索引 -> 高度 px）。
    pub chat_item_heights: RefCell<HashMap<String, crate::chat_window::ChatHeightProbe>>,
    /// 线程级渲染缓存（显示块、高度 Fenwick 前缀结构）。
    pub chat_view_caches:
        RefCell<HashMap<String, Rc<RefCell<crate::chat_window::ChatWindowIndex>>>>,
    /// 助手正文文本块布局探针（块 ID -> 窗口矩形）。
    pub chat_text_block_probes: RefCell<HashMap<String, crate::chat_window::ChatTextBlockProbe>>,
    /// 当前正文文本选区（单块内字符级选择）。
    pub chat_text_selection: Option<crate::text_selection::ChatTextSelection>,
    /// `/` 斜杠命令补全菜单当前高亮索引（瞬态）。
    pub slash_menu_selected: usize,
    /// 用户显式 Esc 或确认后抑制重复弹出的 `/` 起始字节位置（瞬态）。
    pub slash_menu_dismissed_start: Option<usize>,
    /// 固定到左侧栏「常用」区块的会话标签页（随 `ui_state` 持久化）。
    pub pinned_favorite_sessions: Vec<crate::pinned_favorites::PinnedFavoriteSession>,
}

#[derive(Clone)]
struct CachedDir {
    entries: Vec<MockEntry>,
    loaded_at: Instant,
}

const DIR_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(2);

impl Default for FmState {
    fn default() -> Self {
        Self::new()
    }
}

mod chat_ops;
mod popover;
pub(crate) mod workspace_ops;
pub use popover::*;

#[cfg(test)]
mod tests;
