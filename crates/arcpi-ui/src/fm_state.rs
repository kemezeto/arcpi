use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Instant;

use arcpi_contract::{
    AgentEvent, AgentKind, ApprovalKind, PermissionMode, PinState, ProfileId, SessionId, SpaceId,
};
use arcpi_core::{AgentProfileRecord, AppCore};

pub use crate::fm_files::{
    format_file_size, read_local_dir, read_text_preview, AuxiliaryPanel, GroupMode, LocalDirEntry,
    MockEntry, RightPanelMode, RightPanelState, RightPanelTab, SortDir, SortField, ViewMode,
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
        }
    }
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

#[derive(Debug, Clone)]
pub struct ChatThread {
    /// 会话所属 Agent 的展示名（Claude Code / Codex / Pi），用于进程与事件文案。
    pub agent_label: String,
    pub items: Vec<ChatMessageItem>,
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
    pub git_ahead: usize,
    pub git_behind: usize,
    pub git_changes: Vec<arcpi_core::GitChangeEntry>,
    pub git_branches: Vec<(String, String)>,
    pub git_probed: bool,
    pub git_search: TextFieldState,
    pub git_search_focused: bool,
    pub context_detail_open: bool,
    pub is_live: bool,
    pub is_streaming: bool,
    pub live_phase: LivePhase,
    pub live_status_hint: String,
    pub stream_started_at: Option<Instant>,
    pub external_session_id: Option<String>,
    pub pending_approvals: Vec<PendingApproval>,
    pub queued_prompts: Vec<crate::prompt_queue::QueuedPrompt>,
    pub last_error: Option<String>,
    /// 对应 SQLite `sessions.id`；`Some` 表示真实 Claude Code 会话（可落库与恢复）。
    pub db_session_id: Option<SessionId>,
    /// 会话启动快照：Profile / 模型 / 权限模式（恢复时保持一致）。
    pub launch_profile_id: Option<ProfileId>,
    pub launch_model: Option<String>,
    pub launch_permission: Option<PermissionMode>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionLaunchSnapshot {
    pub profile_id: Option<ProfileId>,
    pub model: Option<String>,
    pub permission: Option<PermissionMode>,
}

impl ChatThread {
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
            git_ahead: 0,
            git_behind: 0,
            git_changes: Vec::new(),
            git_branches: Vec::new(),
            git_probed: false,
            git_search: TextFieldState::new("查找或新建分支"),
            git_search_focused: false,
            context_detail_open: false,
            is_live: false,
            is_streaming: false,
            live_phase: LivePhase::Idle,
            live_status_hint: String::new(),
            stream_started_at: None,
            external_session_id: None,
            pending_approvals: Vec::new(),
            queued_prompts: Vec::new(),
            last_error: None,
            db_session_id: None,
            launch_profile_id: None,
            launch_model: None,
            launch_permission: None,
        }
    }

    /// 创建接入真实 Agent 进程的空白流式会话线程。
    pub fn live_for(prompt: &str) -> Self {
        let user_text = prompt.trim().to_owned();
        let mut thread = Self {
            agent_label: "Claude Code".to_owned(),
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
            git_ahead: 0,
            git_behind: 0,
            git_changes: Vec::new(),
            git_branches: Vec::new(),
            git_probed: false,
            git_search: TextFieldState::new("查找或新建分支"),
            git_search_focused: false,
            context_detail_open: false,
            is_live: true,
            is_streaming: true,
            live_phase: LivePhase::StartingSession,
            live_status_hint: "初始化本地进程与工具环境".to_owned(),
            stream_started_at: Some(Instant::now()),
            external_session_id: None,
            pending_approvals: Vec::new(),
            queued_prompts: Vec::new(),
            last_error: None,
            db_session_id: None,
            launch_profile_id: None,
            launch_model: None,
            launch_permission: None,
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

    /// 从真实本地 Git 仓库探测结果刷新分支信息（非 Git 目录自动隐藏按钮）。
    pub fn apply_git_info(&mut self, dir: &str, info: Option<arcpi_core::GitRepoInfo>) {
        self.git_probed = true;
        match info {
            Some(repo) => {
                self.git_repo_path = Some(dir.to_owned());
                self.git_branch = Some(repo.branch);
                self.git_ahead = repo.ahead;
                self.git_behind = repo.behind;
                self.git_changes = repo.changes;
                self.git_branches = repo
                    .branches
                    .into_iter()
                    .map(|b| (b.name, b.relative_time))
                    .collect();
            }
            None => {
                self.git_repo_path = None;
                self.git_branch = None;
                self.git_ahead = 0;
                self.git_behind = 0;
                self.git_changes.clear();
                self.git_branches.clear();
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
            model_name: "claude-opus-5.5".to_owned(),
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
        format!("{} {}", self.model_name, self.effort.label())
    }

    pub fn active_model_desc(&self) -> &'static str {
        MODEL_PRESETS
            .iter()
            .find(|p| p.agent == self.agent && p.model_name == self.model_name)
            .map(|p| p.desc)
            .unwrap_or("Custom model")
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

    pub fn keywords(self) -> &'static str {
        match self {
            Self::General => "通用 语言 启动 后台 托盘 重置",
            Self::Appearance => "外观 主题 暗色 浅色 柔灰 字号 侧栏",
            Self::Chat => "对话 流式 markdown 换行",
            Self::Notifications => "通知 审批 声音 提示",
            Self::Shortcuts => "快捷键 键位 ctrl",
            Self::Account => "账号 登录 同步",
            Self::Browser => "浏览器 链接 预览",
            Self::Remote => "远程控制 wsl ssh 主机",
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
    pub remember_memory_across_sessions: bool,
    pub auto_check_updates: bool,
    pub reduce_motion: bool,
    /// 右侧终端使用的 shell：`cmd` 或 `powershell`。
    pub terminal_shell: String,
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
            remember_memory_across_sessions: true,
            auto_check_updates: true,
            reduce_motion: false,
            terminal_shell: "cmd".to_owned(),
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

    pub fn general_modified_count(&self) -> usize {
        let mut n = 0;
        if self.launch_on_startup {
            n += 1;
        }
        if !self.show_tray_icon {
            n += 1;
        }
        if !self.keep_running_in_bg {
            n += 1;
        }
        n
    }

    pub fn appearance_modified_count(&self) -> usize {
        usize::from(self.tab_strip_place != TabStripPlace::default())
            + usize::from(self.reduce_motion)
    }

    pub fn reset_category(&mut self, cat: SettingsCategory) {
        let def = Self::default();
        match cat {
            SettingsCategory::General => {
                self.launch_on_startup = false;
                self.show_tray_icon = def.show_tray_icon;
                self.keep_running_in_bg = def.keep_running_in_bg;
            }
            SettingsCategory::Appearance => {
                self.tab_strip_place = def.tab_strip_place;
                self.reduce_motion = def.reduce_motion;
            }
            SettingsCategory::Chat => {
                self.stream_markdown = def.stream_markdown;
                self.enter_to_send = def.enter_to_send;
            }
            SettingsCategory::Notifications => {
                self.notify_on_approval = def.notify_on_approval;
                self.notify_on_complete = def.notify_on_complete;
            }
            SettingsCategory::Browser => self.browser_open_external = def.browser_open_external,
            SettingsCategory::Remote => self.remote_wsl_auto_detect = def.remote_wsl_auto_detect,
            SettingsCategory::Memory => {
                self.remember_memory_across_sessions = def.remember_memory_across_sessions;
            }
            SettingsCategory::Updates => self.auto_check_updates = def.auto_check_updates,
            SettingsCategory::DevTools => self.terminal_shell = def.terminal_shell,
            _ => {}
        }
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
    SearchOptions,
    LayoutMenu,
    NewChatAttachMenu,
    NewChatApprovalMenu,
    NewChatModelMenu,
    NewChatProfileMenu,
    NewChatHostMenu,
    NewChatProjectMenu,
    ChatGitMenu,
    ChatSpeedMenu,
    ChatContextMenu,
    RightPanelNewTabMenu,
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
    ProfileEditorModal(Box<ProfileEditorState>),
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

/// 运行中会话需要二次确认的归档/删除操作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionConfirmAction {
    Archive,
    Delete,
}

/// 仿文件管理器 Mock 状态机（独立于 arcpi-core，方便后期替换为 Agent 会话数据源）。
pub struct FmState {
    pub next_id: u64,
    pub sidebar_collapsed: bool,
    pub sidebar_sections: Vec<SidebarSectionConfig>,
    pub host_projects: Vec<HostProject>,
    pub this_pc_sort: ProjectSortMode,
    pub wsl_sort: ProjectSortMode,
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
    pub secondary_selected: Option<String>,
    pub focused_secondary: bool,
    pub aux_panel: AuxiliaryPanel,
    pub right_panel: RightPanelState,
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
    /// 右侧拓展栏终端输入框是否持有焦点。
    pub right_terminal_focused: bool,
    /// 正在异步检测的 Agent 模板。
    pub probing_profile: Option<ProfileId>,
    /// 分屏/会话切换时按会话线程键保存的输入草稿。
    pub chat_drafts: HashMap<String, TextFieldState>,
    dir_cache: Rc<RefCell<HashMap<String, CachedDir>>>,
    pub new_folder_counter: usize,
    /// 从 SQLite `agent_profiles` 恢复的真实 Agent 模板。
    pub profiles: Vec<AgentProfileRecord>,
    /// 按线程键保存的启动快照（Profile/模型/权限），随 ui_state 持久化。
    pub launch_snapshots: HashMap<String, SessionLaunchSnapshot>,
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

impl FmState {
    pub fn new() -> Self {
        let mut prefs = HashMap::new();
        prefs.insert("D:\\".to_owned(), FolderPrefs::default());

        let tabs = vec![PaneTab::new(1, "D:\\")];
        let mut state = Self {
            next_id: 2,
            sidebar_collapsed: false,
            sidebar_sections: vec![
                SidebarSectionConfig {
                    id: SidebarSectionId::Home,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Favorites,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Bot,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::ThisPc,
                    visible: true,
                    expanded: false,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Wsl,
                    visible: true,
                    expanded: false,
                },
            ],
            host_projects: if cfg!(test) {
                default_host_projects()
            } else {
                Vec::new()
            },
            this_pc_sort: ProjectSortMode::Manual,
            wsl_sort: ProjectSortMode::Manual,
            project_rank_seq: 400,
            tabs,
            active_tab_idx: 0,
            last_chat_tab_id: None,
            tiled_panes: Vec::new(),
            pane_ratios: Vec::new(),
            maximized_pane: None,
            dual_pane_enabled: false,
            secondary_path: "项目1".to_owned(),
            secondary_selected: None,
            focused_secondary: false,
            aux_panel: AuxiliaryPanel::None,
            right_panel: RightPanelState::default(),
            show_hidden: false,
            search_query: TextFieldState::new(""),
            search_focused: false,
            path_input: TextFieldState::new("输入本地目录路径，如 D:\\projects"),
            path_input_focused: false,
            search_include_subfolders: false,
            search_folders_only: false,
            folder_prefs: prefs,
            undo_stack: Vec::new(),
            operations: vec![OperationLog {
                id: 1,
                label: "已就绪".to_owned(),
                detail: "演示数据已载入".to_owned(),
                timestamp: "刚刚".to_owned(),
            }],
            toast: None,
            overlay: None,
            menu_anchor: None,
            settings_open: false,
            settings: SettingsState::default(),
            new_chat: NewChatDraft::default(),
            chat_threads: HashMap::new(),
            chat_reply_input: TextFieldState::new_multiline("回复..."),
            chat_reply_focused: false,
            right_terminal_focused: false,
            probing_profile: None,
            chat_drafts: HashMap::new(),
            dir_cache: Rc::new(RefCell::new(HashMap::new())),
            new_folder_counter: 1,
            profiles: Vec::new(),
            launch_snapshots: HashMap::new(),
        };
        // 默认选中 D:\ 的首条以演示预览面板
        if let Some(first) = state.visible_entries_for("D:\\").first() {
            let name = first.name.clone();
            state.tabs[0].selected = Some(name);
        }
        state
    }

    pub fn active_tab(&self) -> &PaneTab {
        &self.tabs[self.active_tab_idx.min(self.tabs.len() - 1)]
    }

    pub fn active_tab_mut(&mut self) -> &mut PaneTab {
        let idx = self.active_tab_idx.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn current_path(&self) -> String {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path.clone()
        } else {
            self.active_tab().path.clone()
        }
    }

    pub fn prefs_for(&self, path: &str) -> FolderPrefs {
        self.folder_prefs.get(path).cloned().unwrap_or_default()
    }

    pub fn prefs_mut(&mut self, path: &str) -> &mut FolderPrefs {
        self.folder_prefs.entry(path.to_owned()).or_default()
    }

    fn sync_settings_flag(&mut self) {
        self.settings_open = self.active_tab().kind == TabKind::Settings;
        if !self.settings_open {
            self.settings.search_focused = false;
        }
        let cur = self.active_tab();
        if cur.is_chat_tab() {
            self.last_chat_tab_id = Some(cur.id);
        }
    }

    /// 回到上一次打开的对话界面；若当前没有对话标签，则新建本地且未选项目的对话。
    pub fn show_last_chat_or_new(&mut self) {
        let target_idx = self
            .last_chat_tab_id
            .and_then(|id| self.tabs.iter().position(|t| t.id == id && t.is_chat_tab()))
            .or_else(|| self.tabs.iter().rposition(PaneTab::is_chat_tab));

        if let Some(idx) = target_idx {
            let old_key = self.active_tab().chat_key().to_owned();
            self.active_tab_idx = idx;
            self.switch_chat_draft(Some(&old_key), idx);
            self.focused_secondary = false;
            self.overlay = None;
            self.menu_anchor = None;
            self.search_focused = false;
            self.sync_settings_flag();
        } else {
            self.open_new_chat_tab(None);
        }
    }

    pub fn tab_index_by_id(&self, tab_id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == tab_id)
    }

    pub fn is_split_active(&self) -> bool {
        self.tiled_panes.len() >= 2
    }

    pub fn clear_split(&mut self) {
        self.tiled_panes.clear();
        self.pane_ratios.clear();
        self.maximized_pane = None;
    }

    pub fn normalize_pane_ratios(&mut self) {
        while self.pane_ratios.len() < self.tiled_panes.len() {
            self.pane_ratios.push(1.0);
        }
        self.pane_ratios.truncate(self.tiled_panes.len());
        for weight in &mut self.pane_ratios {
            if !weight.is_finite() || *weight <= 0.0 {
                *weight = 1.0;
            }
        }
        let sum: f32 = self.pane_ratios.iter().sum();
        if sum > 0.0 {
            for weight in &mut self.pane_ratios {
                *weight /= sum;
            }
        }
    }

    /// 清理已不存在标签的分屏槽位；不足 2 栏时退出分屏。
    pub fn prune_split_panes(&mut self) {
        let old_panes = self.tiled_panes.clone();
        let old_ratios = self.pane_ratios.clone();
        let mut panes = Vec::new();
        let mut ratios = Vec::new();
        for (idx, tab_id) in old_panes.iter().enumerate() {
            if self.tabs.iter().any(|tab| tab.id == *tab_id) {
                panes.push(*tab_id);
                ratios.push(old_ratios.get(idx).copied().unwrap_or(1.0));
            }
        }
        if panes.len() < 2 {
            self.clear_split();
            return;
        }
        self.tiled_panes = panes;
        self.pane_ratios = ratios;
        self.normalize_pane_ratios();
        if let Some(max_id) = self.maximized_pane {
            if !self.tiled_panes.contains(&max_id) {
                self.maximized_pane = None;
            }
        }
    }

    fn switch_chat_draft(&mut self, old_key: Option<&str>, new_tab_idx: usize) {
        let new_key = self
            .tabs
            .get(new_tab_idx)
            .map(|tab| tab.chat_key().to_owned())
            .unwrap_or_default();
        let new_is_chat = self
            .tabs
            .get(new_tab_idx)
            .is_some_and(|tab| tab.kind == TabKind::Workspace && tab.agent.is_some());
        let same_key = old_key == Some(new_key.as_str());
        if let Some(old_key) = old_key {
            if !same_key {
                let draft = std::mem::replace(
                    &mut self.chat_reply_input,
                    TextFieldState::new_multiline("回复..."),
                );
                self.chat_drafts.insert(old_key.to_owned(), draft);
            }
        }
        if new_is_chat {
            if !same_key {
                self.chat_reply_input = self
                    .chat_drafts
                    .remove(&new_key)
                    .unwrap_or_else(|| TextFieldState::new_multiline("回复..."));
            }
        } else if !same_key {
            self.chat_reply_input = TextFieldState::new_multiline("回复...");
        }
    }

    pub fn focus_pane_tab(&mut self, tab_id: u64) {
        if let Some(idx) = self.tab_index_by_id(tab_id) {
            let old_key = self.active_tab().chat_key().to_owned();
            self.active_tab_idx = idx;
            self.switch_chat_draft(Some(&old_key), idx);
            self.focused_secondary = false;
            self.sync_settings_flag();
        }
    }

    /// Ctrl+1..4 聚焦分屏第 `slot` 栏（0-based）；未分屏时返回 false。
    pub fn focus_pane_slot(&mut self, slot: usize) -> bool {
        if !self.is_split_active() {
            return false;
        }
        let Some(tab_id) = self.tiled_panes.get(slot).copied() else {
            return false;
        };
        self.focus_pane_tab(tab_id);
        true
    }

    /// 将标签加入左右分屏：未分屏时与当前标签组成 2 栏；最多 4 栏，超出时提示并替换当前聚焦栏。
    pub fn add_pane_tab(&mut self, tab_id: u64) -> bool {
        self.prune_split_panes();
        if self.tiled_panes.contains(&tab_id) {
            self.focus_pane_tab(tab_id);
            return true;
        }
        if !self.is_split_active() {
            let current = self.active_tab().id;
            if current == tab_id {
                return true;
            }
            self.tiled_panes = vec![current, tab_id];
            self.pane_ratios = vec![1.0, 1.0];
            self.normalize_pane_ratios();
            self.maximized_pane = None;
            self.focus_pane_tab(tab_id);
            return true;
        }
        if self.tiled_panes.len() >= 4 {
            self.toast = Some(ToastNotice {
                message: "最多支持 4 栏并排".to_owned(),
                can_undo: false,
            });
            if self.tab_index_by_id(tab_id).is_some() {
                let active_id = self.active_tab().id;
                let slot = self
                    .tiled_panes
                    .iter()
                    .position(|id| *id == active_id)
                    .unwrap_or(0);
                self.tiled_panes[slot] = tab_id;
                self.focus_pane_tab(tab_id);
            }
            return false;
        }
        self.tiled_panes.push(tab_id);
        self.pane_ratios.push(1.0);
        self.normalize_pane_ratios();
        self.maximized_pane = None;
        self.focus_pane_tab(tab_id);
        true
    }

    pub fn start_split_with(&mut self, left_tab_id: u64, right_tab_id: u64) {
        if left_tab_id == right_tab_id {
            self.focus_pane_tab(right_tab_id);
            return;
        }
        if self.tab_index_by_id(left_tab_id).is_none()
            || self.tab_index_by_id(right_tab_id).is_none()
        {
            return;
        }
        if self.is_split_active() {
            self.add_pane_tab(right_tab_id);
            return;
        }
        self.tiled_panes = vec![left_tab_id, right_tab_id];
        self.pane_ratios = vec![1.0, 1.0];
        self.normalize_pane_ratios();
        self.maximized_pane = None;
        self.focus_pane_tab(right_tab_id);
    }

    pub fn close_pane_tab(&mut self, tab_id: u64) {
        if let Some(pos) = self.tiled_panes.iter().position(|id| *id == tab_id) {
            self.tiled_panes.remove(pos);
            if pos < self.pane_ratios.len() {
                self.pane_ratios.remove(pos);
            }
            if self.maximized_pane == Some(tab_id) {
                self.maximized_pane = None;
            }
            if self.tiled_panes.len() < 2 {
                self.clear_split();
            } else {
                self.normalize_pane_ratios();
                if !self.tiled_panes.contains(&self.active_tab().id) {
                    if let Some(first) = self.tiled_panes.first().copied() {
                        self.focus_pane_tab(first);
                    }
                }
            }
        }
    }

    pub fn toggle_maximized_pane(&mut self, tab_id: u64) {
        if !self.tiled_panes.contains(&tab_id) {
            return;
        }
        if self.maximized_pane == Some(tab_id) {
            self.maximized_pane = None;
        } else {
            self.maximized_pane = Some(tab_id);
            self.focus_pane_tab(tab_id);
        }
    }

    /// 当前可渲染的分屏标签索引（从左到右）；未分屏时为空。
    pub fn tiled_pane_indices(&self) -> Vec<(usize, u64)> {
        if !self.is_split_active() {
            return Vec::new();
        }
        self.tiled_panes
            .iter()
            .filter_map(|id| self.tab_index_by_id(*id).map(|idx| (idx, *id)))
            .collect()
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let tab_id = self.tabs[idx].id;
        if self.is_split_active() && self.tiled_panes.contains(&tab_id) {
            self.focus_pane_tab(tab_id);
            return;
        }
        let old_key = self.active_tab().chat_key().to_owned();
        self.clear_split();
        self.active_tab_idx = idx;
        self.switch_chat_draft(Some(&old_key), idx);
        self.focused_secondary = false;
        self.sync_settings_flag();
    }

    pub fn open_settings_page(&mut self) {
        let old_key = self.active_tab().chat_key().to_owned();
        if let Some(idx) = self.tabs.iter().position(|t| t.kind == TabKind::Settings) {
            self.active_tab_idx = idx;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs.push(PaneTab::new_settings(id));
            self.active_tab_idx = self.tabs.len() - 1;
        }
        self.clear_split();
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.settings_open = true;
        self.overlay = None;
        self.menu_anchor = None;
        self.search_focused = false;
    }

    /// 在新的或已有的工作区标签中打开真实本地目录（不替换当前对话标签）。
    pub fn open_folder_tab(&mut self, path: impl Into<String>) {
        let path = path.into();
        if let Some(idx) = self.tabs.iter().position(|tab| {
            tab.kind == TabKind::Workspace && tab.agent.is_none() && tab.path == path
        }) {
            self.select_tab(idx);
            return;
        }
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new(id, path));
        self.active_tab_idx = self.tabs.len() - 1;
        self.clear_split();
        self.focused_secondary = false;
        self.settings_open = false;
        self.settings.search_focused = false;
        self.search_focused = false;
        self.overlay = None;
        self.menu_anchor = None;
        self.sync_settings_flag();
    }

    pub fn open_new_chat_tab(&mut self, project_id: Option<u64>) {
        let old_key = self.active_tab().chat_key().to_owned();
        match project_id {
            Some(pid) => {
                if let Some(proj) = self.host_project_by_id(pid).cloned() {
                    self.new_chat.host = proj.host;
                    self.new_chat.project_id = Some(pid);
                }
            }
            None => {
                self.new_chat.host = HostKind::ThisPc;
                self.new_chat.project_id = None;
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new_chat(id));
        self.active_tab_idx = self.tabs.len() - 1;
        self.switch_chat_draft(Some(&old_key), self.active_tab_idx);
        self.last_chat_tab_id = Some(id);
        self.clear_split();
        self.focused_secondary = false;
        self.settings_open = false;
        self.settings.search_focused = false;
        self.search_focused = false;
        self.new_chat.focused = self.new_chat.project_id.is_some();
        self.overlay = None;
        self.menu_anchor = None;
    }

    pub fn submit_new_chat_draft(&mut self) -> Option<(u64, u64)> {
        let prompt = self.new_chat.input.value.trim().to_owned();
        if prompt.is_empty() {
            return None;
        }
        let target_pid = self
            .new_chat
            .project_id
            .filter(|pid| self.host_project_by_id(*pid).is_some_and(|p| !p.archived))?;
        let title: String = prompt.chars().take(24).collect();
        let agent = self.new_chat.agent.clone();
        let sid = self.create_session_in_project(target_pid, &agent)?;
        self.rename_session(target_pid, sid, title.clone());
        let proj = self.host_project_by_id(target_pid)?.clone();
        let proj_name = proj.name;
        let thread_key = format!("{proj_name}/{title}");
        let mut thread = ChatThread::sample_for(&prompt);
        thread.sync_nav_items();
        self.chat_threads.insert(thread_key, thread);
        self.new_chat.input.clear();
        self.new_chat.focused = false;
        self.chat_reply_focused = true;

        let active_idx = self.active_tab_idx.min(self.tabs.len() - 1);
        if self.tabs[active_idx].kind == TabKind::NewChat {
            let tab_id = self.tabs[active_idx].id;
            self.tabs[active_idx] = PaneTab::new_session(tab_id, &proj_name, &title, &agent);
        } else {
            self.open_session_tab(&proj_name, &title, &agent);
        }
        self.sync_settings_flag();
        self.toast = Some(ToastNotice {
            message: format!("已创建会话「{title}」（{agent} · 未连接真实 Agent 进程）"),
            can_undo: false,
        });
        Some((target_pid, sid))
    }

    pub fn ensure_chat_thread(&self, key: &str) -> ChatThread {
        self.chat_threads
            .get(key)
            .cloned()
            .unwrap_or_else(|| ChatThread::sample_for("开始实现吧"))
    }

    /// 针对真实 Claude 会话创建标签页并写入首条用户消息（不填充 Mock 样例）。
    pub fn create_live_chat_session(
        &mut self,
        project_id: u64,
        agent: &str,
        prompt: &str,
        db_session_id: SessionId,
    ) -> Option<(u64, u64, String)> {
        let trimmed = prompt.trim().to_owned();
        if trimmed.is_empty() {
            return None;
        }
        let proj = self.host_project_by_id(project_id)?.clone();
        if proj.archived {
            return None;
        }
        let sid = self.create_session_in_project(project_id, agent)?;
        if let Some(project) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(session) = project.sessions.iter_mut().find(|s| s.id == sid) {
                session.db_session_id = Some(db_session_id.clone());
            }
        }
        let title: String = trimmed.chars().take(24).collect();
        self.rename_session(project_id, sid, title.clone());
        let tab_key = db_session_id.as_str().to_owned();
        let mut thread = ChatThread::live_for(&trimmed);
        thread.set_agent_label(agent);
        thread.db_session_id = Some(db_session_id);
        self.chat_threads.insert(tab_key.clone(), thread);
        self.new_chat.input.clear();
        self.new_chat.focused = false;
        self.chat_reply_focused = true;

        let active_idx = self.active_tab_idx.min(self.tabs.len() - 1);
        if self.tabs[active_idx].kind == TabKind::NewChat {
            let tab_id = self.tabs[active_idx].id;
            self.tabs[active_idx] = PaneTab::new_session(tab_id, &proj.name, &title, agent)
                .with_thread_key(tab_key.clone());
        } else {
            self.open_live_session_tab(&proj.name, &title, agent, &tab_key);
        }
        self.sync_settings_flag();
        Some((project_id, sid, tab_key))
    }

    /// 打开或聚焦真实会话标签（以 `SessionId` 作为线程键）。
    pub fn open_live_session_tab(
        &mut self,
        project_name: &str,
        session_title: &str,
        agent: &str,
        thread_key: &str,
    ) {
        let old_key = self.active_tab().chat_key().to_owned();
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::Workspace && t.chat_key() == thread_key)
        {
            let tab_id = self.tabs[idx].id;
            if self.is_split_active() && self.tiled_panes.contains(&tab_id) {
                self.focus_pane_tab(tab_id);
            } else {
                self.clear_split();
                self.active_tab_idx = idx;
            }
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs.push(
                PaneTab::new_session(id, project_name, session_title, agent)
                    .with_thread_key(thread_key.to_owned()),
            );
            self.active_tab_idx = self.tabs.len() - 1;
            self.clear_split();
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.search_query.clear();
        self.sync_settings_flag();
    }

    /// 侧栏会话高亮使用的线程键。
    pub fn session_chat_key(
        project_name: &str,
        session_title: &str,
        db_session_id: Option<&SessionId>,
    ) -> String {
        match db_session_id {
            Some(id) => id.as_str().to_owned(),
            None => format!("{project_name}/{session_title}"),
        }
    }

    /// 返回当前线程对应的真实 SQLite 会话 ID；Mock 线程返回 `None`。
    pub fn active_thread_db_session(&self, key: &str) -> Option<SessionId> {
        self.chat_threads
            .get(key)
            .and_then(|t| t.db_session_id.clone())
    }

    /// 根据对话线程键解析所属项目目录（支持真实会话 `SessionId` 键与 Mock `项目名/标题` 键）。
    pub fn project_path_for_chat_key(&self, key: &str) -> Option<String> {
        for project in &self.host_projects {
            if project.sessions.iter().any(|session| {
                session
                    .db_session_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == key)
            }) {
                return Some(project.path.clone());
            }
        }
        let (project_name, _) = key.rsplit_once('/')?;
        self.host_projects
            .iter()
            .find(|p| p.host == HostKind::ThisPc && !p.archived && p.name == project_name)
            .map(|p| p.path.clone())
    }

    /// 按 SQLite 会话 ID 查找侧栏中的（项目名、标题、Agent 展示名）。
    pub fn find_project_session_by_db_id(
        &self,
        db_session_id: &SessionId,
    ) -> Option<(String, String, String)> {
        for project in &self.host_projects {
            if let Some(session) = project
                .sessions
                .iter()
                .find(|s| s.db_session_id.as_ref() == Some(db_session_id))
            {
                return Some((
                    project.name.clone(),
                    session.title.clone(),
                    session.agent.clone(),
                ));
            }
        }
        None
    }

    /// 对话标签对应的真实会话 ID（Mock/文件标签返回 `None`）。
    pub fn tab_db_session_id(&self, tab: &PaneTab) -> Option<SessionId> {
        self.chat_threads
            .get(tab.chat_key())
            .and_then(|t| t.db_session_id.clone())
    }

    /// 当前活跃标签所属项目的 Space ID。
    pub fn active_space_id(&self) -> Option<SpaceId> {
        let tab = self.active_tab();
        let project_name = if tab.is_chat_tab() {
            tab.path.rsplit_once('/').map(|(name, _)| name)
        } else {
            None
        };
        project_name
            .and_then(|name| {
                self.host_projects
                    .iter()
                    .find(|p| p.host == HostKind::ThisPc && p.name == name)
            })
            .or_else(|| {
                self.new_chat
                    .project_id
                    .and_then(|pid| self.host_projects.iter().find(|p| p.id == pid))
            })
            .and_then(|p| p.db_space_id.clone())
    }

    /// 查找项目 + 会话对应的真实 SQLite 会话 ID。
    pub fn session_db_id_in_project(&self, project_id: u64, session_id: u64) -> Option<SessionId> {
        self.host_projects
            .iter()
            .find(|p| p.id == project_id)?
            .sessions
            .iter()
            .find(|s| s.id == session_id)?
            .db_session_id
            .clone()
    }

    /// 启动时从 Core 恢复 Space / 会话列表到侧栏（保留既有 Mock 演示项目）。
    pub fn restore_sessions_from_core(&mut self, core: &AppCore) {
        let spaces = core.list_spaces(200).unwrap_or_default();
        self.profiles = core.list_profiles(50).unwrap_or_default();
        let mut next_project_id = self.host_projects.iter().map(|p| p.id).max().unwrap_or(100) + 1;
        let mut next_session_id = self
            .host_projects
            .iter()
            .flat_map(|p| p.sessions.iter().map(|s| s.id))
            .max()
            .unwrap_or(6000)
            + 1;

        for space in spaces {
            let project_idx = self.host_projects.iter().position(|p| {
                p.host == HostKind::ThisPc && same_host_path(&p.path, &space.root_dir)
            });
            let project_idx = match project_idx {
                Some(idx) => idx,
                None => {
                    let project = HostProject {
                        id: next_project_id,
                        host: HostKind::ThisPc,
                        name: space.name.chars().take(32).collect(),
                        path: space.root_dir.clone(),
                        updated_rank: self.project_rank_seq + 1,
                        pinned_local: false,
                        pinned_global: false,
                        archived: false,
                        expanded: false,
                        session_sort: SessionSortMode::RecentActive,
                        show_archived_sessions: false,
                        db_space_id: Some(space.id.clone()),
                        sessions: Vec::new(),
                    };
                    next_project_id += 1;
                    self.project_rank_seq += 1;
                    self.host_projects.push(project);
                    self.host_projects.len() - 1
                }
            };
            self.host_projects[project_idx].db_space_id = Some(space.id.clone());

            let mut records = core
                .list_active_sessions(&space.id, 500)
                .unwrap_or_default();
            records.extend(
                core.list_archived_sessions(&space.id, 500)
                    .unwrap_or_default(),
            );

            let project = &mut self.host_projects[project_idx];
            for record in records {
                let agent = match record.agent_kind {
                    AgentKind::Claude => "Claude Code",
                    AgentKind::Codex => "Codex",
                    AgentKind::Pi => "Pi",
                }
                .to_owned();
                let archived = record.archived_at.is_some();
                let pinned = record.pin_state == PinState::Pinned;
                if let Some(existing) = project
                    .sessions
                    .iter_mut()
                    .find(|s| s.db_session_id.as_ref() == Some(&record.id))
                {
                    existing.title = record.title;
                    existing.agent = agent;
                    existing.pinned = pinned;
                    existing.archived = archived;
                    existing.active_rank = record.updated_at.max(0) as u64;
                    continue;
                }
                project.sessions.push(ProjectSession {
                    id: next_session_id,
                    title: record.title,
                    agent,
                    created_rank: record.created_at.max(0) as u64,
                    active_rank: record.updated_at.max(0) as u64,
                    pinned,
                    archived,
                    db_session_id: Some(record.id),
                });
                next_session_id += 1;
            }
        }
    }

    /// 打开真实 Claude 会话标签并从 SQLite 恢复历史消息与工具调用。
    pub fn open_session_tab_with_core(
        &mut self,
        project_name: &str,
        session_title: &str,
        agent: &str,
        db_session_id: &SessionId,
        core: &AppCore,
    ) -> arcpi_contract::AppResult<()> {
        let target = db_session_id.as_str().to_owned();
        self.open_live_session_tab(project_name, session_title, agent, &target);

        if !self.chat_threads.contains_key(&target) {
            let thread = crate::live_session::restore_thread_from_core(
                core,
                db_session_id,
                &mut self.next_id,
            )?;
            self.chat_threads.insert(target.clone(), thread);
        } else if let Some(thread) = self.chat_threads.get_mut(&target) {
            if thread.db_session_id.is_none() {
                thread.db_session_id = Some(db_session_id.clone());
            }
        }
        self.apply_launch_snapshot_to_thread(&target);
        Ok(())
    }

    /// 在已有的真实会话线程中追加一轮用户消息并进入流式等待态。
    pub fn start_live_user_turn(&mut self, key: &str, prompt: &str) {
        let text = prompt.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(&text));
        thread.items.push(ChatMessageItem::User {
            text,
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        });
        thread.is_live = true;
        thread.is_streaming = true;
        thread.live_phase = LivePhase::Processing;
        thread.live_status_hint = "正在思考与分析指令…".to_owned();
        thread.stream_started_at = Some(Instant::now());
        thread.last_error = None;
        thread.sync_nav_items();
    }

    /// 将真实 Agent 事件流增量应用到对应会话线程。
    pub fn apply_agent_event(&mut self, key: &str, event: &AgentEvent) {
        let next_step_id = self.next_id;
        self.next_id += 1;
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));

        match event {
            AgentEvent::SessionStarted {
                external_session_id,
                ..
            } => {
                thread.external_session_id = Some(external_session_id.clone());
                thread.is_live = true;
                thread.is_streaming = true;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "会话已就绪，正在处理指令…".to_owned();
                }
            }
            AgentEvent::ThinkingDelta { text } => {
                thread.is_streaming = true;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "正在深度思考…".to_owned();
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                if let Some(step) = group
                    .steps
                    .iter_mut()
                    .rev()
                    .find(|s| s.kind == TraceKind::Thought)
                {
                    if step.thought_body.is_empty() {
                        step.thought_body.push(text.clone());
                    } else if let Some(last) = step.thought_body.last_mut() {
                        last.push_str(text);
                    }
                    step.detail = summarize_inline(&step.thought_body.join(" "));
                } else {
                    let mut step = TraceStep::simple(
                        next_step_id,
                        TraceKind::Thought,
                        "思考",
                        &summarize_inline(text),
                        None,
                    );
                    step.thought_body = vec![text.clone()];
                    group.steps.push(step);
                }
                refresh_trace_summary(group);
            }
            AgentEvent::MessageDelta { text } => {
                thread.is_streaming = true;
                thread.live_phase = LivePhase::Replying;
                thread.live_status_hint = "正在流式输出回复…".to_owned();
                if let Some(ChatMessageItem::Assistant { parts, .. }) = thread.items.last_mut() {
                    if let Some((false, existing)) = parts.last_mut() {
                        existing.push_str(text);
                    } else {
                        parts.push((false, text.clone()));
                    }
                } else {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, text.clone())],
                        meta: format!("{} · 流式生成中…", thread.agent_label),
                        changes: None,
                    });
                }
            }
            AgentEvent::ToolCallStarted {
                call_id,
                name,
                input_json,
            } => {
                thread.is_streaming = true;
                let (kind, label) = map_tool_kind_and_label(name);
                let detail = summarize_tool_input(name, input_json);
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                }
                thread.live_status_hint = format!("正在执行 · {label} {detail}");
                let mut step = TraceStep::simple(next_step_id, kind, label, &detail, None);
                if !call_id.is_empty() {
                    step.command_text = Some(format!("[{call_id}] {detail}"));
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                group.steps.push(step);
                refresh_trace_summary(group);
            }
            AgentEvent::ToolCallFinished {
                call_id,
                output_text,
                is_error,
                inline_diff,
            } => {
                let tag = format!("[{call_id}]");
                let mut matched = false;
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|s| {
                            s.command_text
                                .as_deref()
                                .is_some_and(|c| c.starts_with(&tag))
                        }) {
                            if *is_error {
                                step.extra_lines_note = Some("执行返回错误".to_owned());
                            }
                            if !output_text.trim().is_empty() {
                                let truncated = output_text.len() > 50 * 1024;
                                step.output_text = Some(output_text.to_string());
                                step.output_truncated = truncated;
                                if truncated && step.extra_lines_note.is_none() {
                                    step.extra_lines_note = Some(format!(
                                        "输出较长（{} 字节），仅展示预览，可复制完整输出",
                                        output_text.len()
                                    ));
                                }
                            }
                            if let Some(diff) = inline_diff {
                                for line in diff.lines().take(24) {
                                    let kind = if line.starts_with('+') {
                                        step.additions += 1;
                                        DiffLineKind::Added
                                    } else if line.starts_with('-') {
                                        step.deletions += 1;
                                        DiffLineKind::Removed
                                    } else {
                                        DiffLineKind::Context
                                    };
                                    step.lines.push((None, line.to_owned(), kind));
                                }
                            } else if !output_text.trim().is_empty() && step.lines.is_empty() {
                                for line in output_text.lines().take(12) {
                                    step.lines
                                        .push((None, line.to_owned(), DiffLineKind::Context));
                                }
                            }
                            matched = true;
                            break;
                        }
                    }
                    if matches!(item, ChatMessageItem::User { .. }) {
                        break;
                    }
                }
                if !matched && *is_error && !output_text.trim().is_empty() {
                    thread.last_error = Some(summarize_inline(output_text));
                }
            }
            AgentEvent::ApprovalRequested {
                external_request_id,
                kind,
                summary,
                details_json,
                ..
            } => {
                if !thread
                    .pending_approvals
                    .iter()
                    .any(|p| p.external_request_id == *external_request_id)
                {
                    let kind_label = match kind {
                        ApprovalKind::CommandExec => "命令执行",
                        ApprovalKind::FileChange => "文件修改",
                        ApprovalKind::Permission => "工具调用",
                        ApprovalKind::UserInput => "用户输入",
                    }
                    .to_owned();
                    let safety_warning = approval_safety_warning(*kind, details_json);
                    thread.pending_approvals.push(PendingApproval {
                        external_request_id: external_request_id.clone(),
                        kind_label,
                        summary: summary.clone(),
                        details: summarize_inline(details_json),
                        safety_warning,
                        expanded: false,
                    });
                }
            }
            AgentEvent::TurnCompleted { usage } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                let meta = match usage {
                    Some(u) => {
                        let inp = u.input_tokens.unwrap_or(0);
                        let out = u.output_tokens.unwrap_or(0);
                        let total = inp + out;
                        thread.context_used_label = format!("本轮 {total} token");
                        format!("刚刚 · 输入 {inp} / 输出 {out} token")
                    }
                    None => "刚刚 · 已完成".to_owned(),
                };
                if let Some(ChatMessageItem::Assistant { meta: m, .. }) = thread.items.last_mut() {
                    *m = meta;
                }
            }
            AgentEvent::ProtocolWarning { reason, .. } => {
                thread.last_error = Some(summarize_inline(reason));
                if !matches!(thread.items.last(), Some(ChatMessageItem::Assistant { .. })) {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, format!("提示：{reason}"))],
                        meta: format!("{} · 警告", thread.agent_label),
                        changes: None,
                    });
                }
            }
            AgentEvent::ProcessExited {
                exit_code,
                stderr_summary,
            } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                // 遵守 C4：进程退出时只清理未决审批，严禁自动放行
                thread.pending_approvals.clear();
                let raw_err = stderr_summary.as_deref().unwrap_or("").trim();
                let needs_auth_hint = {
                    let lower = raw_err.to_ascii_lowercase();
                    lower.contains("not logged in")
                        || lower.contains("auth")
                        || lower.contains("login")
                        || lower.contains("401")
                        || lower.contains("api key")
                };
                if !raw_err.is_empty() || exit_code.is_some_and(|c| c != 0) {
                    let agent = thread.agent_label.clone();
                    let cli = thread.agent_cli_executable();
                    let msg = if needs_auth_hint {
                        if agent.to_ascii_lowercase().contains("claude") {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 登录或设置 `ANTHROPIC_API_KEY` 后重试。")
                        } else {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 完成登录后重试。")
                        }
                    } else if !raw_err.is_empty() {
                        format!("{agent} 进程已退出：{raw_err}")
                    } else {
                        format!("{agent} 进程异常退出（退出码：{exit_code:?}）")
                    };
                    thread.last_error = Some(msg.clone());
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, msg)],
                        meta: format!("{} · 进程已退出", thread.agent_label),
                        changes: None,
                    });
                }
            }
        }
    }

    /// 切换某条未决审批的详情展开状态。
    pub fn toggle_pending_approval_details(&mut self, key: &str, external_request_id: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if let Some(req) = thread
                .pending_approvals
                .iter_mut()
                .find(|p| p.external_request_id == external_request_id)
            {
                req.expanded = !req.expanded;
            }
        }
    }

    /// 原子移除一条未决审批，防止双击重复回传决策（遵守 C3）。
    pub fn resolve_pending_approval(
        &mut self,
        key: &str,
        external_request_id: &str,
    ) -> Option<PendingApproval> {
        let thread = self.chat_threads.get_mut(key)?;
        let pos = thread
            .pending_approvals
            .iter()
            .position(|p| p.external_request_id == external_request_id)?;
        Some(thread.pending_approvals.remove(pos))
    }

    pub fn record_live_error(&mut self, key: &str, message: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));
        thread.is_streaming = false;
        thread.live_phase = LivePhase::Idle;
        thread.live_status_hint.clear();
        thread.stream_started_at = None;
        thread.pending_approvals.clear();
        thread.last_error = Some(message.clone());
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![(false, message)],
            meta: format!("{} · 启动失败", thread.agent_label),
            changes: None,
        });
    }

    /// 零拷贝读取左侧导航条所需的标量指标，避免在 `render()` 每帧深拷贝整条对话。
    pub fn chat_nav_metrics(&self, key: &str) -> (usize, usize, Option<usize>, bool) {
        if let Some(t) = self.chat_threads.get(key) {
            (
                t.nav_active_idx,
                t.nav_items.len(),
                t.nav_hover_tick,
                t.nav_open,
            )
        } else {
            (0, 1, None, false)
        }
    }

    /// 若会话关联的项目尚未探测过本地 Git，则返回 `(thread_key, project_path)` 供异步后台探测。
    pub fn pending_git_probe_for_active(&self) -> Option<(String, String)> {
        let tab = self.active_tab();
        if tab.kind != TabKind::Workspace || tab.agent.is_none() {
            return None;
        }
        let key = tab.chat_key().to_owned();
        let already_probed = self.chat_threads.get(&key).is_some_and(|t| t.git_probed);
        if already_probed {
            return None;
        }
        let proj_name = tab.path.split('/').next()?;
        let proj = self.host_projects.iter().find(|p| p.name == proj_name)?;
        Some((key, proj.path.clone()))
    }

    pub fn toggle_trace_group(&mut self, key: &str, trace_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == trace_id {
                    group.expanded = !group.expanded;
                }
            }
        }
    }

    pub fn toggle_trace_step(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.expanded = !step.expanded;
                    }
                }
            }
        }
    }

    pub fn set_trace_step_translation(
        &mut self,
        key: &str,
        group_id: u64,
        step_id: u64,
        translated: bool,
    ) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.show_translation = translated;
                    }
                }
            }
        }
    }

    pub fn toggle_trace_step_body(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.body_expanded = !step.body_expanded;
                    }
                }
            }
        }
    }

    pub fn toggle_chat_nav(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_open = !thread.nav_open;
        if !thread.nav_open {
            thread.nav_hover_tick = None;
        }
    }

    pub fn set_chat_nav_hover(&mut self, key: &str, tick: Option<usize>, open: bool) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_hover_tick = tick;
        thread.nav_open = open;
    }

    pub fn select_chat_nav_item(&mut self, key: &str, idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_active_idx = idx;
        thread.nav_open = false;
        thread.nav_hover_tick = None;
    }

    pub fn set_session_launch_snapshot(&mut self, key: &str, snapshot: SessionLaunchSnapshot) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.launch_profile_id = snapshot.profile_id.clone();
            thread.launch_model = snapshot.model.clone();
            thread.launch_permission = snapshot.permission;
        }
        self.launch_snapshots.insert(key.to_owned(), snapshot);
    }

    pub fn apply_launch_snapshot_to_thread(&mut self, key: &str) {
        let Some(snapshot) = self.launch_snapshots.get(key).cloned() else {
            return;
        };
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.launch_profile_id = snapshot.profile_id;
            thread.launch_model = snapshot.model;
            thread.launch_permission = snapshot.permission;
        }
    }

    pub fn grow_chat_render_limit(&mut self, key: &str, add: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.render_limit.saturating_add(add).max(80);
        }
    }

    pub fn expand_chat_render_all(&mut self, key: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.items.len().saturating_add(8);
        }
    }

    pub fn toggle_long_message(&mut self, key: &str, item_idx: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if !thread.expanded_long_messages.remove(&item_idx) {
                thread.expanded_long_messages.insert(item_idx);
            }
        }
    }

    pub fn set_chat_git_branch(&mut self, key: &str, branch: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.git_branch = Some(branch);
        thread.git_search.clear();
        thread.git_search_focused = false;
    }

    pub fn toggle_chat_context_detail(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.context_detail_open = !thread.context_detail_open;
    }

    pub fn toggle_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.expanded = !set.expanded;
        }
    }

    pub fn toggle_changed_file(&mut self, key: &str, msg_idx: usize, file_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            if let Some(file) = set.files.iter_mut().find(|f| f.id == file_id) {
                file.expanded = !file.expanded;
            }
        }
    }

    pub fn expand_all_changed_files(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            let all_open = set.expanded && set.files.iter().all(|f| f.expanded);
            if all_open {
                for f in &mut set.files {
                    f.expanded = false;
                }
            } else {
                set.expanded = true;
                for f in &mut set.files {
                    f.expanded = true;
                }
            }
        }
    }

    pub fn toggle_revert_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.reverted = !set.reverted;
        }
    }

    /// 当前对话关联的项目目录：优先按激活会话标签的线程键解析所属项目，
    /// 新建对话页或未匹配时回退到新对话草稿所选项目。
    pub fn active_project_path(&self) -> Option<String> {
        let tab = self.active_tab();
        if tab.is_chat_tab() {
            if let Some(path) = self.project_path_for_chat_key(tab.chat_key()) {
                return Some(path);
            }
        }
        self.new_chat
            .project_id
            .and_then(|pid| self.host_project_by_id(pid))
            .map(|p| p.path.clone())
    }

    /// 切换右侧拓展面板：同模式已打开且激活时收起（保留标签），否则切换/新建对应标签。
    pub fn toggle_right_panel_mode(&mut self, mode: RightPanelMode) {
        if self.right_panel.open
            && !self.right_panel.tabs.is_empty()
            && self.right_panel.active_mode() == mode
        {
            self.right_panel.open = false;
            return;
        }
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        if let Some(idx) = self.right_panel.tabs.iter().position(|t| t.mode == mode) {
            self.right_panel.active_tab_idx = idx;
        } else if mode != RightPanelMode::Launcher
            && self.right_panel.active_mode() == RightPanelMode::Launcher
        {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.mode = mode;
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = None;
            }
        } else {
            self.right_panel.alloc_tab(mode);
        }
        if mode == RightPanelMode::Files
            && self
                .right_panel
                .active_tab()
                .is_some_and(|t| t.browse_path.is_none())
        {
            let root = self.active_project_path();
            self.refresh_right_panel_files(root);
        }
    }

    /// 面板顶栏 `+` 按钮：复用已有空启动页标签，否则新建一个启动页标签并激活。
    pub fn open_right_panel_launcher(&mut self) {
        self.right_panel.open = true;
        if let Some(idx) = self
            .right_panel
            .tabs
            .iter()
            .position(|t| t.mode == RightPanelMode::Launcher)
        {
            self.right_panel.active_tab_idx = idx;
        } else {
            self.right_panel.alloc_tab(RightPanelMode::Launcher);
        }
    }

    /// 从启动页打开功能：`Launcher` 原地替换；非多开模式复用已有标签并移除多余启动页。
    pub fn set_right_panel_mode(&mut self, mode: RightPanelMode) {
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        let prev_idx = self.right_panel.active_tab_idx;
        let prev_was_launcher = self.right_panel.active_mode() == RightPanelMode::Launcher;

        if !mode.allows_multiple() {
            if let Some(existing_idx) = self.right_panel.tabs.iter().position(|t| t.mode == mode) {
                self.right_panel.active_tab_idx = existing_idx;
                if prev_was_launcher && prev_idx != existing_idx {
                    self.right_panel.tabs.remove(prev_idx);
                    if prev_idx < self.right_panel.active_tab_idx {
                        self.right_panel.active_tab_idx -= 1;
                    }
                }
                return;
            }
        }

        if prev_was_launcher {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.mode = mode;
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = None;
            }
        } else {
            self.right_panel.alloc_tab(mode);
        }

        if mode == RightPanelMode::Files
            && self
                .right_panel
                .active_tab()
                .is_some_and(|t| t.browse_path.is_none())
        {
            let root = self.active_project_path();
            self.refresh_right_panel_files(root);
        }
    }

    pub fn select_right_panel_tab(&mut self, idx: usize) {
        if idx < self.right_panel.tabs.len() {
            self.right_panel.active_tab_idx = idx;
        }
    }

    /// 关闭指定拓展栏标签；关闭最后一个标签时自动收起面板。
    pub fn close_right_panel_tab(&mut self, idx: usize) {
        if idx >= self.right_panel.tabs.len() {
            return;
        }
        self.right_panel.tabs.remove(idx);
        if self.right_panel.tabs.is_empty() {
            self.right_panel.open = false;
            self.right_panel.active_tab_idx = 0;
        } else if idx < self.right_panel.active_tab_idx {
            self.right_panel.active_tab_idx -= 1;
        } else if self.right_panel.active_tab_idx >= self.right_panel.tabs.len() {
            self.right_panel.active_tab_idx = self.right_panel.tabs.len() - 1;
        }
    }

    pub fn close_right_panel(&mut self) {
        self.right_panel.open = false;
    }

    pub fn toggle_right_panel_expand(&mut self) {
        self.right_panel.custom_width = None;
        self.right_panel.expanded = !self.right_panel.expanded;
    }

    pub fn refresh_right_panel_files(&mut self, target_dir: Option<String>) {
        self.right_panel.ensure_non_empty();
        let cur_dir = self
            .right_panel
            .active_tab()
            .and_then(|t| t.browse_path.clone());
        let Some(dir_str) = target_dir
            .or(cur_dir)
            .or_else(|| self.active_project_path())
        else {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = Some("当前未关联本地项目目录".to_owned());
            }
            return;
        };
        let path = std::path::Path::new(&dir_str);
        let result = read_local_dir(path);
        if let Some(tab) = self.right_panel.active_tab_mut() {
            match result {
                Ok(entries) => {
                    tab.browse_path = Some(dir_str);
                    tab.entries = entries;
                    tab.load_error = None;
                }
                Err(err) => {
                    tab.browse_path = Some(dir_str);
                    tab.entries.clear();
                    tab.load_error = Some(err);
                }
            }
        }
    }

    pub fn navigate_right_panel_parent(&mut self) {
        let Some(cur) = self
            .right_panel
            .active_tab()
            .and_then(|t| t.browse_path.clone())
        else {
            return;
        };
        let path = std::path::Path::new(&cur);
        if let Some(parent) = path.parent() {
            let parent_str = parent.to_string_lossy().to_string();
            if !parent_str.is_empty() && parent_str != cur {
                self.refresh_right_panel_files(Some(parent_str));
            }
        }
    }

    /// 切换或新建真实本地 Git 分支（通过 `arcpi_core::checkout_or_create_branch` 安全执行）。
    pub fn switch_or_create_chat_branch(&mut self, key: &str, raw_name: &str, create: bool) {
        let repo_path = self
            .chat_threads
            .get(key)
            .and_then(|t| t.git_repo_path.clone());
        let Some(dir_str) = repo_path else {
            self.set_chat_git_branch(key, raw_name.trim().to_owned());
            return;
        };
        let dir = std::path::Path::new(&dir_str);
        match arcpi_core::checkout_or_create_branch(dir, raw_name, create) {
            Ok(()) => {
                let info = arcpi_core::detect_git_repo(dir);
                if let Some(t) = self.chat_threads.get_mut(key) {
                    t.apply_git_info(&dir_str, info);
                    t.git_search.clear();
                    t.git_search_focused = false;
                }
                let action = if create {
                    "已创建并切换分支"
                } else {
                    "已切换分支"
                };
                self.toast = Some(ToastNotice {
                    message: format!("{action}「{}」", raw_name.trim()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.toast = Some(ToastNotice {
                    message: err.message,
                    can_undo: false,
                });
            }
        }
    }

    pub fn submit_chat_reply(&mut self) -> bool {
        let text = self.chat_reply_input.value.trim().to_owned();
        if text.is_empty() || self.active_tab().agent.is_none() {
            return false;
        }
        let key = self.active_tab().chat_key().to_owned();
        let trace_id = self.next_id;
        self.next_id += 2;
        let thread = self
            .chat_threads
            .entry(key)
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.items.push(ChatMessageItem::User {
            text: text.clone(),
            source: "DESKTOP-C0OPL7K".to_owned(),
            timestamp: "刚刚".to_owned(),
        });
        thread.items.push(ChatMessageItem::Trace(TraceGroup {
            id: trace_id,
            summary: "思考 1 次 · 运行了 1 条命令".to_owned(),
            expanded: false,
            steps: vec![
                TraceStep::simple(
                    trace_id + 100,
                    TraceKind::Thought,
                    "思考",
                    &format!("Processed follow-up: {text}"),
                    Some("0.8s"),
                ),
                TraceStep::simple(
                    trace_id + 101,
                    TraceKind::RunCommand,
                    "运行了",
                    "cargo check --workspace --offline",
                    Some("420ms"),
                ),
            ],
        }));
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![
                (false, "已收到指令：".to_owned()),
                (true, text),
                (false, "（当前未接入真实 Agent 进程）。".to_owned()),
            ],
            meta: "刚刚 · 用时 1.2 秒 · 1.4k token".to_owned(),
            changes: None,
        });
        thread.context_pct = (thread.context_pct + 2).min(95);
        thread.sync_nav_items();
        thread.nav_active_idx = thread.nav_items.len().saturating_sub(1);
        self.chat_reply_input.clear();
        true
    }

    pub fn open_session_tab(&mut self, project_name: &str, session_title: &str, agent: &str) {
        let old_key = self.active_tab().chat_key().to_owned();
        let target = format!("{project_name}/{session_title}");
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::Workspace && t.chat_key() == target)
        {
            let tab_id = self.tabs[idx].id;
            if self.is_split_active() && self.tiled_panes.contains(&tab_id) {
                self.focus_pane_tab(tab_id);
            } else {
                self.clear_split();
                self.active_tab_idx = idx;
            }
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs
                .push(PaneTab::new_session(id, project_name, session_title, agent));
            self.active_tab_idx = self.tabs.len() - 1;
            self.clear_split();
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.search_query.clear();
        self.sync_settings_flag();

        // 打开会话标签时仅做内存初始化，绝不在 UI 主线程同步 spawn git.exe
        self.chat_threads.entry(target).or_insert_with(|| {
            let mut thread = ChatThread::sample_for("开始实现吧");
            thread.sync_nav_items();
            thread
        });
    }

    pub fn navigate_current(&mut self, target: impl Into<String>) {
        let old_key = self.active_tab().chat_key().to_owned();
        let t = target.into();
        if matches!(self.active_tab().kind, TabKind::Settings | TabKind::NewChat) {
            if let Some(idx) = self
                .tabs
                .iter()
                .rposition(|tab| tab.kind == TabKind::Workspace)
            {
                self.active_tab_idx = idx;
            } else {
                let id = self.next_id;
                self.next_id += 1;
                self.tabs.push(PaneTab::new(id, t.clone()));
                self.active_tab_idx = self.tabs.len() - 1;
            }
        }
        self.settings_open = false;
        self.settings.search_focused = false;
        self.new_chat.focused = false;
        let cache_key = t.clone();
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path = t;
            self.secondary_selected = None;
        } else {
            let tab = self.active_tab_mut();
            tab.agent = None;
            tab.navigate(t);
        }
        self.search_query.clear();
        self.invalidate_dir_cache(Some(cache_key.as_str()));
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
    }

    pub fn open_new_tab(&mut self, path: impl Into<String>) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new(id, path));
        self.active_tab_idx = self.tabs.len() - 1;
        self.focused_secondary = false;
        self.sync_settings_flag();
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        let old_key = self.active_tab().chat_key().to_owned();
        let removed = self.tabs.remove(idx);
        let removed_id = removed.id;
        self.chat_drafts.remove(removed.chat_key());
        self.close_pane_tab(removed_id);
        if self.active_tab_idx >= self.tabs.len() {
            self.active_tab_idx = self.tabs.len() - 1;
        } else if idx < self.active_tab_idx {
            self.active_tab_idx -= 1;
        }
        if self.is_split_active() && !self.tiled_panes.contains(&self.active_tab().id) {
            if let Some(first) = self.tiled_panes.first().copied() {
                self.focus_pane_tab(first);
            }
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.sync_settings_flag();
    }

    pub fn set_tab_strip_place(&mut self, place: TabStripPlace) {
        self.settings.tab_strip_place = place;
        if place == TabStripPlace::TitleBar {
            self.search_focused = false;
        }
    }

    pub fn move_sidebar_section(&mut self, idx: usize, delta: isize) {
        let target = idx as isize + delta;
        if target < 0 || target as usize >= self.sidebar_sections.len() {
            return;
        }
        self.sidebar_sections.swap(idx, target as usize);
    }

    pub fn host_sort_mode(&self, host: HostKind) -> ProjectSortMode {
        match host {
            HostKind::ThisPc => self.this_pc_sort,
            HostKind::Wsl => self.wsl_sort,
        }
    }

    pub fn set_host_sort_mode(&mut self, host: HostKind, mode: ProjectSortMode) {
        match host {
            HostKind::ThisPc => self.this_pc_sort = mode,
            HostKind::Wsl => self.wsl_sort = mode,
        }
    }

    pub fn visible_host_projects(&self, host: HostKind) -> Vec<HostProject> {
        let mut items: Vec<HostProject> = self
            .host_projects
            .iter()
            .filter(|p| p.host == host && !p.archived)
            .cloned()
            .collect();
        let mode = self.host_sort_mode(host);
        items.sort_by(|a, b| {
            let pin_ord = b.pinned_local.cmp(&a.pinned_local);
            if pin_ord != std::cmp::Ordering::Equal {
                return pin_ord;
            }
            match mode {
                ProjectSortMode::Recent => b.updated_rank.cmp(&a.updated_rank),
                ProjectSortMode::Manual => std::cmp::Ordering::Equal,
            }
        });
        items
    }

    pub fn global_pinned_projects(&self) -> Vec<HostProject> {
        self.host_projects
            .iter()
            .filter(|p| p.pinned_global && !p.archived)
            .cloned()
            .collect()
    }

    pub fn host_project_by_id(&self, id: u64) -> Option<&HostProject> {
        self.host_projects.iter().find(|p| p.id == id)
    }

    pub fn toggle_host_project_expand(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.expanded = !p.expanded;
        }
    }

    pub fn toggle_project_pin_local(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.pinned_local = !p.pinned_local;
            let action = if p.pinned_local {
                "已置顶到顶部"
            } else {
                "已取消项目置顶"
            };
            let name = p.name.clone();
            self.record_op(action, name.clone());
            self.toast = Some(ToastNotice {
                message: format!("{action}「{name}」"),
                can_undo: false,
            });
        }
    }

    pub fn toggle_project_pin_global(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.pinned_global = !p.pinned_global;
            let action = if p.pinned_global {
                "已全局置顶至常用"
            } else {
                "已从常用取消置顶"
            };
            let name = p.name.clone();
            self.record_op(action, name.clone());
            self.toast = Some(ToastNotice {
                message: format!("{action}「{name}」"),
                can_undo: false,
            });
        }
    }

    pub fn add_host_project(&mut self, host: HostKind, raw_input: String) -> Option<u64> {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        // 若已存在同主机同路径项目则直接恢复显示并复用，避免重复条目
        let existing_id = self
            .host_projects
            .iter()
            .find(|p| p.host == host && p.path.eq_ignore_ascii_case(trimmed))
            .map(|p| p.id);
        if let Some(eid) = existing_id {
            if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == eid) {
                p.archived = false;
                let name = p.name.clone();
                if let Some(sec) = self
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == host.section_id())
                {
                    sec.expanded = true;
                }
                self.toast = Some(ToastNotice {
                    message: format!("项目「{name}」已存在，已定位到列表中"),
                    can_undo: false,
                });
            }
            return Some(eid);
        }
        let name = trimmed
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed)
            .to_owned();
        let id = 1000 + self.next_id;
        self.next_id += 1;
        self.project_rank_seq += 1;
        let rank = self.project_rank_seq;
        let project = HostProject {
            id,
            host,
            name: name.clone(),
            path: trimmed.to_owned(),
            updated_rank: rank,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            sessions: Vec::new(),
        };
        self.host_projects.push(project);
        if let Some(sec) = self
            .sidebar_sections
            .iter_mut()
            .find(|s| s.id == host.section_id())
        {
            sec.expanded = true;
        }
        self.record_op("打开项目", format!("{} · {}", host.label(), name));
        self.toast = Some(ToastNotice {
            message: format!("已添加项目「{name}」"),
            can_undo: false,
        });
        Some(id)
    }

    pub fn rename_host_project(&mut self, id: u64, new_name: String) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            let old = p.name.clone();
            p.name = trimmed.to_owned();
            self.record_op("重命名项目", format!("{old} → {trimmed}"));
            self.toast = Some(ToastNotice {
                message: format!("已重命名为「{trimmed}」"),
                can_undo: false,
            });
            return true;
        }
        false
    }

    pub fn archive_host_project(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.archived = true;
            let name = p.name.clone();
            self.undo_stack
                .push(UndoAction::RestoreArchivedProject { project_id: id });
            self.record_op("归档项目", name.clone());
            self.toast = Some(ToastNotice {
                message: format!("已归档「{name}」"),
                can_undo: true,
            });
        }
    }

    pub fn delete_host_project(&mut self, id: u64) {
        if let Some(pos) = self.host_projects.iter().position(|p| p.id == id) {
            let removed = self.host_projects.remove(pos);
            let name = removed.name.clone();
            self.undo_stack
                .push(UndoAction::RestoreDeletedProject { project: removed });
            self.record_op("删除项目", name.clone());
            self.toast = Some(ToastNotice {
                message: format!("已删除「{name}」"),
                can_undo: true,
            });
        }
    }

    /// 手动拖动排序：将 `dragged_id` 移动到 `target_id` 所在位置，并自动切为 `Manual` 模式。
    pub fn reorder_host_project(&mut self, host: HostKind, dragged_id: u64, target_id: u64) {
        if dragged_id == target_id {
            return;
        }
        let Some(from_idx) = self
            .host_projects
            .iter()
            .position(|p| p.id == dragged_id && p.host == host)
        else {
            return;
        };
        let Some(to_idx) = self
            .host_projects
            .iter()
            .position(|p| p.id == target_id && p.host == host)
        else {
            return;
        };
        let item = self.host_projects.remove(from_idx);
        self.host_projects.insert(to_idx, item);
        self.set_host_sort_mode(host, ProjectSortMode::Manual);
    }

    pub fn visible_sessions_for(project: &HostProject) -> Vec<ProjectSession> {
        let mut items: Vec<ProjectSession> = project
            .sessions
            .iter()
            .filter(|s| project.show_archived_sessions || !s.archived)
            .cloned()
            .collect();
        items.sort_by(|a, b| {
            let pin_ord = b.pinned.cmp(&a.pinned);
            if pin_ord != std::cmp::Ordering::Equal {
                return pin_ord;
            }
            match project.session_sort {
                SessionSortMode::RecentActive => b.active_rank.cmp(&a.active_rank),
                SessionSortMode::CreatedTime => b.created_rank.cmp(&a.created_rank),
                SessionSortMode::Name => a.title.to_lowercase().cmp(&b.title.to_lowercase()),
                SessionSortMode::Custom => std::cmp::Ordering::Equal,
            }
        });
        items
    }

    pub fn create_session_in_project(&mut self, project_id: u64, agent: &str) -> Option<u64> {
        let sid = 6000 + self.next_id;
        self.next_id += 1;
        self.project_rank_seq += 1;
        let rank = self.project_rank_seq;
        let project = self.host_projects.iter_mut().find(|p| p.id == project_id)?;
        let idx = project.sessions.len() + 1;
        let title = format!("新会话 {idx}");
        let proj_name = project.name.clone();
        project.expanded = true;
        project.sessions.insert(
            0,
            ProjectSession {
                id: sid,
                title: title.clone(),
                agent: agent.to_owned(),
                created_rank: rank,
                active_rank: rank,
                pinned: false,
                archived: false,
                db_session_id: None,
            },
        );
        self.navigate_current(format!("{proj_name}/{title}"));
        self.record_op("新建会话", format!("{proj_name} · {title}"));
        Some(sid)
    }

    pub fn set_project_session_sort(&mut self, project_id: u64, mode: SessionSortMode) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            p.session_sort = mode;
        }
    }

    pub fn toggle_project_show_archived(&mut self, project_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            p.show_archived_sessions = !p.show_archived_sessions;
        }
    }

    pub fn toggle_session_pin(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                s.pinned = !s.pinned;
                let title = s.title.clone();
                let label = if s.pinned {
                    "已置顶会话"
                } else {
                    "已取消置顶会话"
                };
                self.record_op(label, title.clone());
                self.toast = Some(ToastNotice {
                    message: format!("{label}「{title}」"),
                    can_undo: false,
                });
            }
        }
    }

    pub fn rename_session(&mut self, project_id: u64, session_id: u64, new_title: String) -> bool {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                let old = s.title.clone();
                s.title = trimmed.to_owned();
                self.record_op("重命名会话", format!("{old} → {trimmed}"));
                return true;
            }
        }
        false
    }

    pub fn toggle_session_archive(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                s.archived = !s.archived;
                let title = s.title.clone();
                if s.archived {
                    self.undo_stack.push(UndoAction::RestoreArchivedSession {
                        project_id,
                        session_id,
                    });
                    self.record_op("归档会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已归档会话「{title}」"),
                        can_undo: true,
                    });
                } else {
                    self.record_op("恢复归档会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已取消归档「{title}」"),
                        can_undo: false,
                    });
                }
            }
        }
    }

    pub fn delete_session(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(pos) = p.sessions.iter().position(|s| s.id == session_id) {
                let removed = p.sessions.remove(pos);
                let title = removed.title.clone();
                self.undo_stack.push(UndoAction::RestoreDeletedSession {
                    project_id,
                    session: removed,
                });
                self.record_op("删除会话", title.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已删除会话「{title}」"),
                    can_undo: true,
                });
            }
        }
    }

    /// 读取真实目录（带 2 秒内存缓存，避免每帧同步扫描磁盘）。
    fn cached_real_entries(&self, path: &str) -> Option<Vec<MockEntry>> {
        if let Some(cached) = self.dir_cache.borrow().get(path) {
            if cached.loaded_at.elapsed() < DIR_CACHE_TTL {
                return Some(cached.entries.clone());
            }
        }
        let entries = real_entries_for_path(path)?;
        self.dir_cache.borrow_mut().insert(
            path.to_owned(),
            CachedDir {
                entries: entries.clone(),
                loaded_at: Instant::now(),
            },
        );
        Some(entries)
    }

    pub fn invalidate_dir_cache(&mut self, path: Option<&str>) {
        match path {
            Some(path) => {
                self.dir_cache.borrow_mut().remove(path);
            }
            None => {
                self.dir_cache.borrow_mut().clear();
            }
        }
    }

    pub fn visible_entries_for(&self, path: &str) -> Vec<MockEntry> {
        let prefs = self.prefs_for(path);
        let q = self.search_query.value.trim().to_lowercase();
        let recursive =
            !q.is_empty() && self.search_include_subfolders && std::path::Path::new(path).is_dir();
        if recursive {
            let mut found = Vec::new();
            recursive_search_entries(
                std::path::Path::new(path),
                &q,
                self.show_hidden,
                self.search_folders_only,
                0,
                400,
                &mut found,
            );
            found.sort_by(|a, b| {
                let dir_ord = b.is_dir.cmp(&a.is_dir);
                if dir_ord != std::cmp::Ordering::Equal {
                    return dir_ord;
                }
                let ord = match prefs.sort_field {
                    SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                    SortField::Kind => a.kind_label.cmp(&b.kind_label),
                    SortField::Size => a.size_bytes.cmp(&b.size_bytes),
                };
                match prefs.sort_dir {
                    SortDir::Asc => ord,
                    SortDir::Desc => ord.reverse(),
                }
            });
            return found;
        }
        let base = self.cached_real_entries(path).unwrap_or_default();
        let mut out: Vec<MockEntry> = base
            .iter()
            .filter(|e| {
                let path_ok = if !q.is_empty() && self.search_include_subfolders {
                    true
                } else {
                    e.parent_path == path
                };
                if !path_ok {
                    return false;
                }
                if !self.show_hidden && e.hidden {
                    return false;
                }
                if self.search_folders_only && !e.is_dir {
                    return false;
                }
                if !q.is_empty() && !e.name.to_lowercase().contains(&q) {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        out.sort_by(|a, b| {
            // 目录始终优先（标准文件管理器行为）
            let dir_ord = b.is_dir.cmp(&a.is_dir);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match prefs.sort_field {
                SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                SortField::Kind => a.kind_label.cmp(&b.kind_label),
                SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            };
            match prefs.sort_dir {
                SortDir::Asc => ord,
                SortDir::Desc => ord.reverse(),
            }
        });
        out
    }

    pub fn hidden_count_for(&self, path: &str) -> usize {
        self.cached_real_entries(path)
            .map(|entries| entries.iter().filter(|e| e.hidden).count())
            .unwrap_or(0)
    }

    pub fn selected_entry(&self) -> Option<MockEntry> {
        let (path, sel) = if self.dual_pane_enabled && self.focused_secondary {
            (&self.secondary_path, self.secondary_selected.as_deref()?)
        } else {
            let tab = self.active_tab();
            (&tab.path, tab.selected.as_deref()?)
        };
        self.cached_real_entries(path)
            .unwrap_or_default()
            .into_iter()
            .find(|e| e.name == sel)
    }

    /// 在真实当前目录下创建文件夹（仅本地存在的目录允许操作）。
    pub fn create_folder(&mut self, custom_name: Option<String>) {
        let parent = self.current_path();
        let parent_path = std::path::Path::new(&parent);
        if !parent_path.is_dir() {
            self.toast = Some(ToastNotice {
                message: "当前不是本地目录，无法新建文件夹".to_owned(),
                can_undo: false,
            });
            return;
        }
        let name = custom_name
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let n = format!("新建文件夹 {}", self.new_folder_counter);
                self.new_folder_counter += 1;
                n
            });
        if name == "." || name == ".." || name.contains(['/', '\\']) {
            self.toast = Some(ToastNotice {
                message: "文件夹名称不能包含路径分隔符".to_owned(),
                can_undo: false,
            });
            return;
        }
        let target = parent_path.join(&name);
        if target.exists() {
            self.toast = Some(ToastNotice {
                message: format!("已存在同名项目「{name}」"),
                can_undo: false,
            });
            return;
        }
        match std::fs::create_dir(&target) {
            Ok(()) => {
                self.invalidate_dir_cache(Some(&parent));
                self.record_op("新建文件夹", format!("{parent} → {name}"));
                self.toast = Some(ToastNotice {
                    message: format!("已新建「{name}」"),
                    can_undo: false,
                });
                if self.dual_pane_enabled && self.focused_secondary {
                    self.secondary_selected = Some(name);
                } else {
                    self.active_tab_mut().selected = Some(name);
                }
            }
            Err(err) => {
                self.toast = Some(ToastNotice {
                    message: format!("新建文件夹失败：{err}"),
                    can_undo: false,
                });
            }
        }
    }

    /// 真实文件工作区当前为只读浏览，禁用删除避免误删磁盘文件。
    pub fn delete_selected_to_recycle(&mut self) {
        if self.selected_entry().is_none() {
            return;
        }
        self.record_op("只读浏览", "已禁用删除操作".to_owned());
        self.toast = Some(ToastNotice {
            message: "当前为真实目录只读浏览，已禁用删除操作".to_owned(),
            can_undo: false,
        });
    }

    pub fn undo_last(&mut self) -> Option<UndoAction> {
        let action = self.undo_stack.pop()?;
        match action.clone() {
            UndoAction::RestoreArchivedProject { project_id } => {
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    p.archived = false;
                    let name = p.name.clone();
                    self.record_op("已撤销归档", name.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已取消归档「{name}」"),
                        can_undo: !self.undo_stack.is_empty(),
                    });
                }
            }
            UndoAction::RestoreDeletedProject { project } => {
                let name = project.name.clone();
                self.host_projects.push(project);
                self.record_op("已撤销删除项目", name.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已恢复项目「{name}」"),
                    can_undo: !self.undo_stack.is_empty(),
                });
            }
            UndoAction::RestoreArchivedSession {
                project_id,
                session_id,
            } => {
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                        s.archived = false;
                        let title = s.title.clone();
                        self.record_op("已撤销归档会话", title.clone());
                        self.toast = Some(ToastNotice {
                            message: format!("已恢复会话「{title}」"),
                            can_undo: !self.undo_stack.is_empty(),
                        });
                    }
                }
            }
            UndoAction::RestoreDeletedSession {
                project_id,
                session,
            } => {
                let title = session.title.clone();
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    p.sessions.push(session);
                    self.record_op("已撤销删除会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已恢复会话「{title}」"),
                        can_undo: !self.undo_stack.is_empty(),
                    });
                }
            }
        }
        Some(action)
    }

    pub fn record_paste_unavailable(&mut self) {
        let path = self.current_path();
        self.record_op("只读浏览", format!("目标：{path}"));
        self.toast = Some(ToastNotice {
            message: "当前为真实目录只读浏览，暂不支持粘贴写入".to_owned(),
            can_undo: false,
        });
    }

    /// 输入框 `@路径` 补全：基于当前项目根目录列出匹配的相对路径。
    pub fn mention_candidates(&self, query: &str, limit: usize) -> Vec<String> {
        let Some(root) = self.active_project_path() else {
            return Vec::new();
        };
        let root_path = std::path::Path::new(&root);
        if !root_path.is_dir() {
            return Vec::new();
        }
        let normalized = query.replace('\\', "/");
        let (dir_part, name_part) = match normalized.rfind('/') {
            Some(idx) => (&normalized[..=idx], &normalized[idx + 1..]),
            None => ("", normalized.as_str()),
        };
        let base = if dir_part.is_empty() {
            root_path.to_path_buf()
        } else {
            root_path.join(dir_part.trim_end_matches('/'))
        };
        if !base.is_dir() {
            return Vec::new();
        }
        let Ok(entries) = read_local_dir(&base) else {
            return Vec::new();
        };
        let needle = name_part.to_lowercase();
        let mut out: Vec<String> = entries
            .into_iter()
            .filter(|entry| {
                !entry.name.starts_with('.')
                    && (needle.is_empty() || entry.name.to_lowercase().contains(&needle))
            })
            .map(|entry| {
                let mut rel = format!("{dir_part}{}", entry.name);
                if entry.is_dir {
                    rel.push('/');
                }
                rel
            })
            .collect();
        out.truncate(limit);
        out
    }

    /// 对齐 `arke-app-src/palette.rs`：以 `>` 开头搜索命令，否则模糊匹配常用位置与工作区。
    pub fn palette_candidates(&self, query: &str) -> Vec<PaletteCandidate> {
        let trimmed = query.trim();
        let command_table = [
            ("new_folder", "新建文件夹", "Ctrl+Shift+N"),
            ("toggle_dual", "切换双窗格", "分屏"),
            ("toggle_preview", "切换预览面板", "面板"),
            ("toggle_ops", "打开操作中心", "日志"),
            ("toggle_hidden", "显示 / 隐藏隐藏项", "Ctrl+H"),
            ("toggle_sidebar", "折叠 / 展开侧栏", "Ctrl+B"),
            ("open_settings", "打开设置", "偏好"),
            ("open_terminal", "打开右侧终端", "终端"),
            ("new_worktree_chat", "在独立 Worktree 新建会话", "Git"),
            ("show_shortcuts", "快捷键帮助", "帮助"),
            ("toggle_reduce_motion", "切换减少动画", "动效"),
            ("theme_dark", "主题：深邃暗色 (Dark)", "主题"),
            ("theme_gray", "主题：经典柔灰 (Gray)", "主题"),
            ("theme_light", "主题：明亮浅色 (Light)", "主题"),
        ];
        if let Some(cmd_q) = trimmed.strip_prefix('>') {
            let needle = cmd_q.trim().to_lowercase();
            return command_table
                .into_iter()
                .filter(|(_, label, _)| needle.is_empty() || label.to_lowercase().contains(&needle))
                .map(|(id, label, hint)| PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Command(id),
                })
                .collect();
        }

        let needle = trimmed.to_lowercase();
        let mut out = Vec::new();
        let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);

        // 真实 Space / 项目与新建对话入口
        for project in &self.host_projects {
            if project.archived {
                continue;
            }
            let new_chat_label = format!("新建对话 · {}", project.name);
            if matches(&new_chat_label) || matches(&project.path) || matches("项目") {
                out.push(PaletteCandidate {
                    label: new_chat_label,
                    hint: "项目",
                    target: PaletteTarget::NewChatInProject {
                        project_id: project.id,
                    },
                });
            }
            for session in &project.sessions {
                if session.archived {
                    continue;
                }
                let combined = format!("{} {}", session.title, project.name);
                if !matches(&combined) && !needle.is_empty() {
                    continue;
                }
                let thread_key = FmState::session_chat_key(
                    &project.name,
                    &session.title,
                    session.db_session_id.as_ref(),
                );
                let waiting = self
                    .chat_threads
                    .get(&thread_key)
                    .is_some_and(|t| !t.pending_approvals.is_empty());
                out.push(PaletteCandidate {
                    label: format!("{} · {}", session.title, project.name),
                    hint: if waiting { "待审批" } else { "会话" },
                    target: PaletteTarget::OpenSession {
                        project_id: project.id,
                        session_id: session.id,
                    },
                });
            }
        }

        // 常用位置入口（真实项目已在上面按 host_projects 列出，不再保留占位项目）
        let places = [
            ("主页", "首页"),
            ("此电脑", "设备与驱动器"),
            ("WSL", "Linux 子系统"),
        ];
        for (label, hint) in places {
            if matches(label) || matches(hint) {
                out.push(PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Navigate(label.to_owned()),
                });
            }
        }

        // 不带 `>` 时也可直接搜索常用动作
        for (id, label, hint) in command_table {
            if !needle.is_empty() && matches(label) {
                out.push(PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Command(id),
                });
            }
        }
        out
    }

    /// 打开 Agent 模板编辑器（`None` 为新增）。
    pub fn open_profile_editor(&mut self, profile: Option<&AgentProfileRecord>) {
        let mut name = TextFieldState::new("模板名称");
        let mut executable = TextFieldState::new("可执行文件（如 claude / codex / pi）");
        let mut model = TextFieldState::new("默认模型（可选）");
        let mut extra_args = TextFieldState::new("附加参数（空格分隔，可选）");
        let (profile_id, kind, permission_mode) = match profile {
            Some(p) => {
                name.set_value(p.name.clone());
                executable.set_value(p.executable.clone());
                if let Some(m) = p.default_model.as_ref() {
                    model.set_value(m.clone());
                }
                if !p.extra_args.is_empty() {
                    extra_args.set_value(p.extra_args.join(" "));
                }
                (Some(p.id.clone()), p.kind, p.permission_mode)
            }
            None => (None, AgentKind::Claude, PermissionMode::Manual),
        };
        self.overlay = Some(FmOverlay::ProfileEditorModal(Box::new(
            ProfileEditorState {
                profile_id,
                kind,
                name,
                executable,
                model,
                extra_args,
                permission_mode,
                focus: 0,
                error: None,
            },
        )));
    }

    fn record_op(&mut self, label: &str, detail: String) {
        let id = self.next_id;
        self.next_id += 1;
        self.operations.insert(
            0,
            OperationLog {
                id,
                label: label.to_owned(),
                detail,
                timestamp: "刚刚".to_owned(),
            },
        );
        self.operations.truncate(20);
    }
}

/// 计算弹出菜单相对于触发按钮的窗口坐标，并在靠近边缘时自动内收/翻转。
pub fn clamp_menu_pos(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 8.0;
    let mut x = anchor.0 + 4.0;
    let mut y = anchor.1 + 10.0;
    if x + menu_size.0 > viewport.0 - margin {
        x = (anchor.0 - menu_size.0 - 4.0).max(margin);
    }
    if y + menu_size.1 > viewport.1 - margin {
        y = (anchor.1 - menu_size.1 - 8.0).max(margin);
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 优先在锚点上方弹出菜单（贴近底部输入卡片按钮，参考图 1~5），空间不足时自动翻向下方。
pub fn clamp_menu_pos_above(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 8.0;
    let mut x = anchor.0 - 8.0;
    if x + menu_size.0 + margin > viewport.0 {
        x = (anchor.0 - menu_size.0 + 16.0).max(margin);
    }
    let mut y = anchor.1 - menu_size.1 - 14.0;
    if y < margin {
        y = (anchor.1 + 14.0).min((viewport.1 - menu_size.1 - margin).max(margin));
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 优先在锚点上方弹出菜单并右对齐锚点（贴近底部右侧模型/速度/上下文按钮），空间不足时自动翻向下方。
pub fn clamp_menu_pos_above_right(
    anchor: (f32, f32),
    menu_size: (f32, f32),
    viewport: (f32, f32),
) -> (f32, f32) {
    let margin = 10.0;
    let x = anchor.0 - menu_size.0 + 28.0;
    let mut y = anchor.1 - menu_size.1 - 14.0;
    if y < margin {
        y = (anchor.1 + 14.0).min((viewport.1 - menu_size.1 - margin).max(margin));
    }
    (
        x.clamp(margin, (viewport.0 - menu_size.0 - margin).max(margin)),
        y.clamp(margin, (viewport.1 - menu_size.1 - margin).max(margin)),
    )
}

/// 输入框托盘与内部按钮行的实时窗口坐标探测句柄（零开销、无跨帧滞后）。
#[derive(Clone, Debug, Default)]
pub struct ComposerProbes {
    pub tray: Rc<Cell<Option<[f32; 4]>>>,
    pub card_bottom: Rc<Cell<Option<f32>>>,
    pub inner_bar_top: Rc<Cell<Option<f32>>>,
    /// 活跃对话回复输入区域（文本起点）窗口坐标，用于鼠标点击定位光标。
    pub reply_input: Rc<Cell<Option<[f32; 4]>>>,
    /// 新建对话输入区域窗口坐标，用于鼠标点击定位光标。
    pub new_chat_input: Rc<Cell<Option<[f32; 4]>>>,
}

/// 底部输入框弹窗水平对齐策略。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverAlign {
    /// 左边缘对齐输入框左侧（如 `+`、主机）。
    Left,
    /// 右边缘对齐输入框右侧（如模型、输出速度、上下文）。
    Right,
    /// 以点击位置为基准并在输入框宽度内夹紧（如权限、项目、Git 分支）。
    AnchorClamped,
}

/// 底部输入框弹窗垂直锚定基准线。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopoverBaseline {
    /// 输入框内部按钮行顶边上方一点点（用于 `+`、权限、模型，留出 6px 净空）。
    InnerBarTop,
    /// 输入框下边框上方一点点（用于托盘底栏按钮：本机、项目、Git、速度、上下文，留出 6px 净空）。
    CardBottom,
}

/// 基于输入框托盘真实边界计算「底部向上弹出」坐标 `(left, bottom)`。
/// 通过 GPUI `.bottom(px(bottom))` 锚定，`baseline_y` 取对应基准线 Y 坐标，弹窗底边永远停在其上方 `6px`。
pub fn composer_popover_pos(
    composer: [f32; 4],
    baseline_y: f32,
    anchor_x: f32,
    menu_w: f32,
    viewport: (f32, f32),
    align: PopoverAlign,
) -> (f32, f32) {
    let [comp_left, _comp_top, comp_right, _comp_bottom] = composer;
    let margin = 10.0;
    let gap = 6.0;

    let raw_x = match align {
        PopoverAlign::Left => comp_left,
        PopoverAlign::Right => comp_right - menu_w,
        PopoverAlign::AnchorClamped => {
            (anchor_x - 36.0).clamp(comp_left, (comp_right - menu_w).max(comp_left))
        }
    };
    let left = raw_x.clamp(margin, (viewport.0 - menu_w - margin).max(margin));

    let min_bottom = 16.0;
    let max_bottom = (viewport.1 - 80.0).max(min_bottom);
    let bottom = (viewport.1 - baseline_y + gap).clamp(min_bottom, max_bottom);
    (left, bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fm_state_remembers_view_and_sort_per_folder() {
        let mut state = FmState::new();
        state.prefs_mut("D:\\").view = ViewMode::Grid;
        state.prefs_mut("D:\\").sort_field = SortField::Size;
        state.prefs_mut("D:\\").sort_dir = SortDir::Desc;

        assert_eq!(state.prefs_for("D:\\").view, ViewMode::Grid);
        assert_eq!(state.prefs_for("D:\\").sort_field, SortField::Size);
        assert_eq!(state.prefs_for("项目1").view, ViewMode::Details);
        assert_eq!(state.prefs_for("项目1").sort_field, SortField::Name);
    }

    #[test]
    fn fm_state_real_directory_listing_hidden_filter_and_create_folder() {
        let tmp = std::env::temp_dir().join(format!("arcpi-fm-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create temp dir");
        std::fs::write(tmp.join("visible.txt"), b"hello").expect("write visible");
        std::fs::write(tmp.join(".hidden"), b"secret").expect("write hidden");
        let path = tmp.to_string_lossy().to_string();

        let mut state = FmState::new();
        state.open_new_tab(path.clone());
        let without_hidden = state.visible_entries_for(&path).len();
        assert_eq!(without_hidden, 1);
        assert_eq!(state.hidden_count_for(&path), 1);
        state.show_hidden = true;
        assert_eq!(state.visible_entries_for(&path).len(), 2);
        state.show_hidden = false;

        state.create_folder(Some("test-dir".to_owned()));
        assert!(tmp.join("test-dir").is_dir());
        assert!(state
            .visible_entries_for(&path)
            .iter()
            .any(|e| e.name == "test-dir" && e.is_dir));
        state.create_folder(Some("test-dir".to_owned()));
        assert!(state
            .toast
            .as_ref()
            .is_some_and(|toast| toast.message.contains("已存在同名项目")));

        // 只读浏览下删除不会触碰真实文件
        state.active_tab_mut().selected = Some("visible.txt".to_owned());
        state.delete_selected_to_recycle();
        assert!(tmp.join("visible.txt").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn fm_state_sidebar_sections_reorder_and_tabs_manage() {
        let mut state = FmState::new();
        let first = state.sidebar_sections[0].id;
        let second = state.sidebar_sections[1].id;
        state.move_sidebar_section(0, 1);
        assert_eq!(state.sidebar_sections[0].id, second);
        assert_eq!(state.sidebar_sections[1].id, first);

        state.open_new_tab("项目1");
        assert_eq!(state.tabs.len(), 2);
        assert_eq!(state.current_path(), "项目1");
        state.close_tab(1);
        assert_eq!(state.tabs.len(), 1);
    }

    #[test]
    fn palette_candidates_include_real_projects_sessions_and_actions() {
        let state = FmState::new();
        let sessions = state.palette_candidates("Arke");
        assert!(sessions
            .iter()
            .any(|c| matches!(c.target, PaletteTarget::OpenSession { .. })));
        let project = state.palette_candidates("demo-web");
        assert!(project
            .iter()
            .any(|c| matches!(c.target, PaletteTarget::NewChatInProject { .. })));
        let actions = state.palette_candidates("打开设置");
        assert!(actions
            .iter()
            .any(|c| matches!(c.target, PaletteTarget::Command("open_settings"))));
        let waiting = state.palette_candidates("复刻");
        assert_eq!(waiting[0].hint, "会话");
    }

    #[test]
    fn pending_approval_details_toggle() {
        let mut state = FmState::new();
        let key = "palette/approval".to_owned();
        state.apply_agent_event(
            &key,
            &AgentEvent::ApprovalRequested {
                external_request_id: "req-toggle".to_owned(),
                kind: ApprovalKind::CommandExec,
                summary: "请求运行命令".to_owned(),
                details_json: r#"{"command":"cargo test"}"#.to_owned(),
                options: vec![],
            },
        );
        assert!(!state.ensure_chat_thread(&key).pending_approvals[0].expanded);
        state.toggle_pending_approval_details(&key, "req-toggle");
        assert!(state.ensure_chat_thread(&key).pending_approvals[0].expanded);
    }

    #[test]
    fn palette_candidates_switch_between_places_and_commands() {
        let state = FmState::new();
        let places = state.palette_candidates("项目");
        assert_eq!(places.len(), 4);
        assert!(places
            .iter()
            .all(|c| matches!(c.target, PaletteTarget::NewChatInProject { .. })));
        let home = state.palette_candidates("主页");
        assert!(home
            .iter()
            .any(|c| matches!(&c.target, PaletteTarget::Navigate(p) if p == "主页")));

        let cmds = state.palette_candidates(">主题");
        assert_eq!(cmds.len(), 3);
        assert!(matches!(cmds[0].target, PaletteTarget::Command(_)));
        assert!(state
            .palette_candidates(">终端")
            .iter()
            .any(|c| matches!(c.target, PaletteTarget::Command("open_terminal"))));
        assert!(state
            .palette_candidates(">快捷键")
            .iter()
            .any(|c| matches!(c.target, PaletteTarget::Command("show_shortcuts"))));
    }

    #[test]
    fn host_project_expand_toggle_works() {
        let mut state = FmState::new();
        let initial = state.visible_host_projects(HostKind::ThisPc);
        assert_eq!(initial.len(), 3);
        let id = initial[0].id;
        assert!(!state.host_project_by_id(id).unwrap().expanded);
        state.toggle_host_project_expand(id);
        assert!(state.host_project_by_id(id).unwrap().expanded);
        state.toggle_host_project_expand(id);
        assert!(!state.host_project_by_id(id).unwrap().expanded);
    }

    #[test]
    fn host_project_sort_pin_add_rename_archive_delete_and_undo() {
        let mut state = FmState::new();

        // 打开新项目（WSL）
        let new_id = state
            .add_host_project(HostKind::Wsl, "/home/dev/rust-lab".to_owned())
            .expect("should add wsl project");
        assert_eq!(state.visible_host_projects(HostKind::Wsl).len(), 2);
        assert_eq!(state.host_project_by_id(new_id).unwrap().name, "rust-lab");

        // 重命名
        assert!(state.rename_host_project(new_id, "rust-lab-v2".to_owned()));
        assert_eq!(
            state.host_project_by_id(new_id).unwrap().name,
            "rust-lab-v2"
        );

        // 本地置顶排最前 & 全局置顶进常用
        state.toggle_project_pin_local(103);
        assert_eq!(state.visible_host_projects(HostKind::ThisPc)[0].id, 103);
        state.toggle_project_pin_global(102);
        assert_eq!(state.global_pinned_projects().len(), 1);
        assert_eq!(state.global_pinned_projects()[0].id, 102);

        // 拖动排序 & 按时间排序
        state.reorder_host_project(HostKind::ThisPc, 102, 101);
        assert_eq!(
            state.host_sort_mode(HostKind::ThisPc),
            ProjectSortMode::Manual
        );
        state.set_host_sort_mode(HostKind::ThisPc, ProjectSortMode::Recent);
        assert_eq!(
            state.host_sort_mode(HostKind::ThisPc),
            ProjectSortMode::Recent
        );

        // 归档与撤销
        state.archive_host_project(101);
        assert!(state.host_project_by_id(101).unwrap().archived);
        assert!(state.undo_last().is_some());
        assert!(!state.host_project_by_id(101).unwrap().archived);

        // 删除与撤销
        state.delete_host_project(new_id);
        assert!(state.host_project_by_id(new_id).is_none());
        assert!(state.undo_last().is_some());
        assert!(state.host_project_by_id(new_id).is_some());
    }

    #[test]
    fn clamp_menu_pos_keeps_popover_inside_viewport() {
        // 正常区域：就在按钮右下方弹出
        assert_eq!(
            clamp_menu_pos((180.0, 220.0), (224.0, 190.0), (1240.0, 780.0)),
            (184.0, 230.0)
        );
        // 靠近右侧和底部边缘：自动翻向左侧 / 上方，避免裁切
        let (x, y) = clamp_menu_pos((1180.0, 720.0), (224.0, 190.0), (1240.0, 780.0));
        assert!(x + 224.0 <= 1240.0 - 8.0);
        assert!(y + 190.0 <= 780.0 - 8.0);
        assert!(x >= 8.0 && y >= 8.0);
    }

    #[test]
    fn project_sessions_create_sort_pin_archive_delete_and_undo() {
        let mut state = FmState::new();
        let pid = 101;
        let sid = state
            .create_session_in_project(pid, "Codex")
            .expect("should create session");
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            3
        );

        // 置顶会话排在最前
        state.toggle_session_pin(pid, 5002);
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap())[0].id,
            5002
        );

        // 切换 4 种排序方式
        for mode in SessionSortMode::ALL {
            state.set_project_session_sort(pid, mode);
            assert_eq!(state.host_project_by_id(pid).unwrap().session_sort, mode);
        }

        // 重命名、归档 + 显示已归档、撤销归档
        assert!(state.rename_session(pid, sid, "重构会话菜单".to_owned()));
        state.toggle_session_archive(pid, sid);
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            2
        );
        state.toggle_project_show_archived(pid);
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            3
        );
        assert!(state.undo_last().is_some());
        state.toggle_project_show_archived(pid);
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            3
        );

        // 删除会话与撤销
        state.delete_session(pid, sid);
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            2
        );
        assert!(state.undo_last().is_some());
        assert_eq!(
            FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
            3
        );
    }

    #[test]
    fn settings_categories_groups_search_and_reset_work() {
        assert_eq!(SettingsCategory::all().len(), 18);
        assert_eq!(SettingsCategory::GROUPS[0].len(), 7);
        assert_eq!(SettingsCategory::GROUPS[1].len(), 9);
        assert_eq!(SettingsCategory::GROUPS[2].len(), 2);

        let mut state = FmState::new();
        state.open_settings_page();
        assert!(state.settings_open);

        state.settings.search.value = "模型".to_owned();
        let groups = state.settings.filtered_groups();
        assert_eq!(groups, vec![vec![SettingsCategory::ModelApi]]);

        state.settings.search.value.clear();
        assert_eq!(state.settings.general_modified_count(), 1);
        state.settings.reset_category(SettingsCategory::General);
        assert_eq!(state.settings.general_modified_count(), 0);

        state.navigate_current("主页");
        assert!(!state.settings_open);
    }

    #[test]
    fn tab_strip_place_and_unified_tabs_work() {
        let mut state = FmState::new();
        assert_eq!(state.settings.tab_strip_place, TabStripPlace::TitleBar);
        assert_eq!(state.settings.appearance_modified_count(), 0);

        state.set_tab_strip_place(TabStripPlace::OwnRow);
        assert_eq!(state.settings.tab_strip_place, TabStripPlace::OwnRow);
        assert_eq!(state.settings.appearance_modified_count(), 1);

        state.settings.reset_category(SettingsCategory::Appearance);
        assert_eq!(state.settings.tab_strip_place, TabStripPlace::TitleBar);
        assert_eq!(state.settings.appearance_modified_count(), 0);

        // 设置页作为统一标签页打开与复用
        state.open_settings_page();
        assert!(state.settings_open);
        assert_eq!(state.tabs.len(), 2);
        let settings_idx = state.active_tab_idx;
        assert_eq!(state.active_tab().kind, TabKind::Settings);
        assert_eq!(state.active_tab().display_title(), "设置");

        // 再次打开设置页不会重复创建标签
        state.open_settings_page();
        assert_eq!(state.tabs.len(), 2);

        // 会话打开为独立标签页并展示会话标题与 Agent 标识
        state.open_session_tab("arcpi-core", "实现会话菜单", "Claude");
        assert!(!state.settings_open);
        assert_eq!(state.tabs.len(), 3);
        assert_eq!(state.active_tab().display_title(), "实现会话菜单");
        assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));

        // 再次打开同一会话复用标签
        state.open_session_tab("arcpi-core", "实现会话菜单", "Claude");
        assert_eq!(state.tabs.len(), 3);

        // 切回设置标签后同步 settings_open；在设置页导航会切回工作区标签而保留设置标签
        state.select_tab(settings_idx);
        assert!(state.settings_open);
        state.navigate_current("主页");
        assert!(!state.settings_open);
        assert!(state.tabs.iter().any(|t| t.kind == TabKind::Settings));
        assert_eq!(state.active_tab().path, "主页");

        // 关闭设置标签后同步状态
        let s_idx = state
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::Settings)
            .unwrap();
        state.close_tab(s_idx);
        assert!(!state.settings_open);
    }

    #[test]
    fn new_chat_draft_defaults_manual_and_submits_into_session_tab() {
        let mut state = FmState::new();
        assert_eq!(state.new_chat.approval, ApprovalMode::AskBeforeEdit);
        assert_eq!(state.new_chat.host, HostKind::ThisPc);
        assert_eq!(state.new_chat.project_id, None);
        assert_eq!(
            state.new_chat.model_button_label(),
            "claude-opus-5.5 Medium"
        );
        assert_eq!(
            state.new_chat.approval.next_safe(),
            ApprovalMode::AcceptEdits
        );
        assert!(ApprovalMode::FullAccess.is_dangerous());
        // 未选择项目时不能提交
        state.new_chat.input.value = "未选项目不应提交".to_owned();
        assert!(state.submit_new_chat_draft().is_none());
        state.new_chat.input.value.clear();

        // 无对话标签时，show_last_chat_or_new 会创建「本地 + 未选项目」的新对话
        state.show_last_chat_or_new();
        assert_eq!(state.active_tab().kind, TabKind::NewChat);
        assert_eq!(state.new_chat.host, HostKind::ThisPc);
        assert_eq!(state.new_chat.project_id, None);
        assert!(!state.new_chat.focused);

        state.open_new_chat_tab(Some(101));
        assert_eq!(state.active_tab().kind, TabKind::NewChat);
        assert_eq!(state.active_tab().display_title(), "新对话");
        assert_eq!(state.new_chat.project_id, Some(101));
        assert!(state.new_chat.focused);

        state.new_chat.input.value = "分析 ArcPi 启动流程".to_owned();
        let created = state.submit_new_chat_draft();
        assert!(created.is_some());
        assert_eq!(state.active_tab().kind, TabKind::Workspace);
        assert_eq!(state.active_tab().display_title(), "分析 ArcPi 启动流程");
        assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));
        assert!(state.new_chat.input.value.is_empty());

        // 切到设置页后调用 show_last_chat_or_new 回到上一个会话标签
        let last_chat_id = state.active_tab().id;
        state.open_settings_page();
        assert!(state.settings_open);
        state.show_last_chat_or_new();
        assert!(!state.settings_open);
        assert_eq!(state.active_tab().id, last_chat_id);

        let (x, y) = clamp_menu_pos_above((300.0, 500.0), (360.0, 240.0), (1240.0, 780.0));
        assert!(y < 500.0);
        assert!(x >= 8.0);
    }

    #[test]
    fn active_chat_trace_toggle_and_reply_append_work() {
        let mut state = FmState::new();
        state.open_session_tab("arcpi-core", "实现会话流", "Claude");
        let key = state.active_tab().chat_key().to_owned();

        let initial = state.ensure_chat_thread(&key);
        assert_eq!(initial.items.len(), 3);
        if let ChatMessageItem::Trace(g) = &initial.items[1] {
            assert!(g.expanded);
            let gid = g.id;
            state.toggle_trace_group(&key, gid);
        } else {
            panic!("expected trace group");
        }
        if let ChatMessageItem::Trace(g) = &state.ensure_chat_thread(&key).items[1] {
            assert!(!g.expanded);
        }

        state.chat_reply_input.value = "继续补充单测".to_owned();
        assert!(state.submit_chat_reply());
        assert!(state.chat_reply_input.value.is_empty());
        assert_eq!(state.ensure_chat_thread(&key).items.len(), 6);

        // 思考卡片译文与导航抽屉、Git 分支 Mock 切换
        state.set_trace_step_translation(&key, 1, 1, true);
        if let ChatMessageItem::Trace(g) = &state.ensure_chat_thread(&key).items[1] {
            assert!(g.steps[0].show_translation);
        }
        state.toggle_chat_nav(&key);
        assert!(state.ensure_chat_thread(&key).nav_open);
        state.set_chat_nav_hover(&key, Some(1), true);
        assert_eq!(state.ensure_chat_thread(&key).nav_hover_tick, Some(1));
        state.select_chat_nav_item(&key, 1);
        assert!(!state.ensure_chat_thread(&key).nav_open);
        assert_eq!(state.ensure_chat_thread(&key).nav_active_idx, 1);
        assert_eq!(state.ensure_chat_thread(&key).nav_items.len(), 2);
        state.set_chat_git_branch(&key, "main".to_owned());
        assert_eq!(
            state.ensure_chat_thread(&key).git_branch.as_deref(),
            Some("main")
        );
        assert!(!state.ensure_chat_thread(&key).context_detail_open);
        state.toggle_chat_context_detail(&key);
        assert!(state.ensure_chat_thread(&key).context_detail_open);

        let (rx, ry) = clamp_menu_pos_above_right((1120.0, 680.0), (344.0, 296.0), (1240.0, 780.0));
        assert!(ry < 680.0);
        assert!(rx + 344.0 <= 1230.0);

        // 基于输入框真实边界的 bottom 锚定：
        // - 内部按钮锚在对应按钮行顶边上方 6px；
        // - 托盘底栏按钮锚在输入框下边框上方 6px。
        let comp = [300.0, 560.0, 1120.0, 700.0];
        let inner_bar_top = 616.0;
        let card_bottom = 656.0;
        let (lx, lb) = composer_popover_pos(
            comp,
            inner_bar_top,
            320.0,
            356.0,
            (1280.0, 760.0),
            PopoverAlign::Left,
        );
        assert_eq!(lx, 300.0);
        assert_eq!(lb, 760.0 - inner_bar_top + 6.0);

        let (rx2, rb2) = composer_popover_pos(
            comp,
            card_bottom,
            1080.0,
            348.0,
            (1280.0, 760.0),
            PopoverAlign::Right,
        );
        assert_eq!(rx2, 1120.0 - 348.0);
        assert_eq!(rb2, 760.0 - card_bottom + 6.0);

        let (cx, cb) = composer_popover_pos(
            comp,
            card_bottom,
            520.0,
            300.0,
            (1280.0, 760.0),
            PopoverAlign::AnchorClamped,
        );
        assert!(cx >= comp[0] && cx + 300.0 <= comp[2]);
        assert_eq!(cb, rb2);

        // 文件修改区三级展开、全展开、撤销/恢复状态流转
        if let ChatMessageItem::Assistant {
            changes: Some(set), ..
        } = &state.ensure_chat_thread(&key).items[2]
        {
            assert!(!set.expanded);
            assert_eq!(set.total_additions(), 5);
            assert_eq!(set.total_deletions(), 1);
            assert!(!set.files[0].expanded);
        } else {
            panic!("expected sample file change set");
        }
        state.toggle_change_set(&key, 2);
        if let ChatMessageItem::Assistant {
            changes: Some(set), ..
        } = &state.ensure_chat_thread(&key).items[2]
        {
            assert!(set.expanded);
        }
        state.toggle_changed_file(&key, 2, 101);
        if let ChatMessageItem::Assistant {
            changes: Some(set), ..
        } = &state.ensure_chat_thread(&key).items[2]
        {
            assert!(set.files[0].expanded);
            assert!(!set.files[1].expanded);
        }
        state.expand_all_changed_files(&key, 2);
        if let ChatMessageItem::Assistant {
            changes: Some(set), ..
        } = &state.ensure_chat_thread(&key).items[2]
        {
            assert!(set.files.iter().all(|f| f.expanded));
        }
        state.toggle_revert_change_set(&key, 2);
        if let ChatMessageItem::Assistant {
            changes: Some(set), ..
        } = &state.ensure_chat_thread(&key).items[2]
        {
            assert!(set.reverted);
        }

        // 右侧拓展面板模式切换与真实目录只读读取
        let tmp = std::env::temp_dir().join(format!("arcpi-rp-test-{}", std::process::id()));
        let sub = tmp.join("alpha_dir");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&sub).expect("create temp sub dir");
        std::fs::write(tmp.join("z_file.txt"), b"hello").expect("write temp file");
        let entries = read_local_dir(&tmp).expect("read temp dir");
        assert_eq!(entries.len(), 2);
        assert!(entries[0].is_dir);
        assert_eq!(entries[0].name, "alpha_dir");
        assert!(!entries[1].is_dir);
        assert_eq!(entries[1].name, "z_file.txt");
        let _ = std::fs::remove_dir_all(&tmp);
        assert!(read_local_dir(std::path::Path::new("__arcpi_missing_dir__")).is_err());

        state.toggle_right_panel_mode(RightPanelMode::Launcher);
        assert!(state.right_panel.open);
        assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);
        state.toggle_right_panel_mode(RightPanelMode::Launcher);
        assert!(!state.right_panel.open);

        // 启动页原地替换为 Git，再点 + 复开空启动页，点非多开模式（Git）复用并移除多余启动页
        state.toggle_right_panel_mode(RightPanelMode::Launcher);
        state.set_right_panel_mode(RightPanelMode::Git);
        assert_eq!(state.right_panel.tabs.len(), 1);
        assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);
        state.open_right_panel_launcher();
        assert_eq!(state.right_panel.tabs.len(), 2);
        assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);
        // 连点 + 复用现有 Launcher，不堆积空页
        state.open_right_panel_launcher();
        assert_eq!(state.right_panel.tabs.len(), 2);
        state.set_right_panel_mode(RightPanelMode::Git);
        assert_eq!(state.right_panel.tabs.len(), 1);
        assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);

        // 终端与文件支持多开并独立记住目录
        state.open_right_panel_launcher();
        state.set_right_panel_mode(RightPanelMode::Terminal);
        state.open_right_panel_launcher();
        state.set_right_panel_mode(RightPanelMode::Terminal);
        assert_eq!(state.right_panel.tabs.len(), 3);
        state.select_right_panel_tab(1);
        assert_eq!(state.right_panel.active_tab_idx, 1);

        // 关闭非激活标签修正激活索引；关闭最后一个标签自动收起面板
        state.close_right_panel_tab(0);
        assert_eq!(state.right_panel.tabs.len(), 2);
        assert_eq!(state.right_panel.active_tab_idx, 0);
        state.close_right_panel_tab(0);
        state.close_right_panel_tab(0);
        assert!(!state.right_panel.open);
        assert!(state.right_panel.tabs.is_empty());

        // 关闭全部后再次打开看板，自动恢复并创建看板标签
        state.toggle_right_panel_mode(RightPanelMode::Apps);
        assert!(state.right_panel.open);
        assert_eq!(state.right_panel.active_mode(), RightPanelMode::Apps);
        state.right_panel.custom_width = Some(412.0);
        state.toggle_right_panel_expand();
        assert!(state.right_panel.expanded);
        assert_eq!(state.right_panel.custom_width, None);
    }

    #[test]
    fn live_claude_events_stream_and_clear_approvals_on_exit() {
        use arcpi_contract::{ApprovalDecision, ApprovalOption, TurnUsage};

        let mut state = FmState::new();
        let created =
            state.create_live_chat_session(101, "Claude", "介绍当前仓库", SessionId::new_v7());
        let (_, _, key) = created.expect("should create live session");
        assert!(state.ensure_chat_thread(&key).is_live);
        assert!(state.ensure_chat_thread(&key).is_streaming);
        assert_eq!(
            state.ensure_chat_thread(&key).live_phase,
            LivePhase::StartingSession
        );

        state.apply_agent_event(
            &key,
            &AgentEvent::SessionStarted {
                external_session_id: "claude-ext-1".to_owned(),
                model: Some("sonnet".to_owned()),
            },
        );
        assert_eq!(
            state.ensure_chat_thread(&key).live_phase,
            LivePhase::Processing
        );

        state.apply_agent_event(
            &key,
            &AgentEvent::SessionStarted {
                external_session_id: "claude-ext-1".to_owned(),
                model: Some("sonnet".to_owned()),
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::ThinkingDelta {
                text: "先查看目录结构".to_owned(),
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::ToolCallStarted {
                call_id: "call-1".to_owned(),
                name: "Edit".to_owned(),
                input_json: r#"{"file_path":"src/lib.rs"}"#.to_owned(),
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::ApprovalRequested {
                external_request_id: "req-1".to_owned(),
                kind: ApprovalKind::FileChange,
                summary: "请求调用工具 Edit".to_owned(),
                details_json: r#"{"file_path":"src/lib.rs"}"#.to_owned(),
                options: vec![ApprovalOption {
                    decision: ApprovalDecision::AllowOnce,
                    label: "允许一次".to_owned(),
                }],
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::MessageDelta {
                text: "已完成".to_owned(),
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::MessageDelta {
                text: "检查。".to_owned(),
            },
        );

        let thread = state.ensure_chat_thread(&key);
        assert_eq!(thread.live_phase, LivePhase::Replying);
        assert_eq!(thread.external_session_id.as_deref(), Some("claude-ext-1"));
        assert_eq!(thread.pending_approvals.len(), 1);
        assert!(matches!(
            thread.items.last(),
            Some(ChatMessageItem::Assistant { parts, .. })
            if parts == &[(false, "已完成检查。".to_owned())]
        ));

        // C3：同一审批只能消费一次
        assert!(state.resolve_pending_approval(&key, "req-1").is_some());
        assert!(state.resolve_pending_approval(&key, "req-1").is_none());

        state.apply_agent_event(
            &key,
            &AgentEvent::TurnCompleted {
                usage: Some(TurnUsage {
                    input_tokens: Some(12),
                    output_tokens: Some(34),
                }),
            },
        );
        let done = state.ensure_chat_thread(&key);
        assert!(!done.is_streaming);
        assert_eq!(done.live_phase, LivePhase::Idle);
        assert!(done.context_used_label.contains("46 token"));

        // 继续对话直接进入 Processing（跳过 StartingSession）
        state.start_live_user_turn(&key, "继续补充细节");
        assert_eq!(
            state.ensure_chat_thread(&key).live_phase,
            LivePhase::Processing
        );

        // C4：进程退出必须清空未决审批，严禁自动放行
        state.apply_agent_event(
            &key,
            &AgentEvent::ApprovalRequested {
                external_request_id: "req-2".to_owned(),
                kind: ApprovalKind::CommandExec,
                summary: "请求调用工具 Bash".to_owned(),
                details_json: r#"{"command":"ls"}"#.to_owned(),
                options: vec![],
            },
        );
        state.apply_agent_event(
            &key,
            &AgentEvent::ProcessExited {
                exit_code: Some(1),
                stderr_summary: Some("Not logged in".to_owned()),
            },
        );
        let exited = state.ensure_chat_thread(&key);
        assert!(!exited.is_streaming);
        assert!(exited.pending_approvals.is_empty());
        assert!(exited
            .last_error
            .as_deref()
            .is_some_and(|e| e.contains("登录")));
        assert!(exited.stream_started_at.is_none());
    }

    #[test]
    fn tool_output_over_50kb_keeps_full_text_and_marks_truncated() {
        let mut state = FmState::new();
        let key = "arcpi/large-output".to_owned();
        state.apply_agent_event(
            &key,
            &AgentEvent::ToolCallStarted {
                call_id: "call-big".to_owned(),
                name: "Bash".to_owned(),
                input_json: r#"{"command":"print"}"#.to_owned(),
            },
        );
        let large: String = (0..2000)
            .map(|i| {
                format!(
                    "line {i:04} of large tool output
"
                )
            })
            .collect();
        assert!(large.len() > 50 * 1024);
        state.apply_agent_event(
            &key,
            &AgentEvent::ToolCallFinished {
                call_id: "call-big".to_owned(),
                output_text: large.clone(),
                is_error: false,
                inline_diff: None,
            },
        );
        let thread = state.ensure_chat_thread(&key);
        let step = thread
            .items
            .iter()
            .find_map(|item| match item {
                ChatMessageItem::Trace(group) => group.steps.first(),
                _ => None,
            })
            .expect("trace step");
        assert_eq!(step.output_text.as_deref().map(str::len), Some(large.len()));
        assert!(step.output_truncated);
        assert!(step
            .extra_lines_note
            .as_deref()
            .is_some_and(|note| note.contains("可复制完整输出")));
        assert_eq!(step.lines.len(), 12);
    }

    #[test]
    fn split_pane_layout_limits_ratios_and_cleanup() {
        let mut state = FmState::new();
        let mut ids = Vec::new();
        for idx in 0..4 {
            state.open_session_tab("arcpi", &format!("会话{idx}"), "Claude Code");
            ids.push(state.active_tab().id);
        }
        state.start_split_with(ids[0], ids[1]);
        assert!(state.is_split_active());
        assert_eq!(state.tiled_panes, vec![ids[0], ids[1]]);
        assert_eq!(state.active_tab().id, ids[1]);
        state.add_pane_tab(ids[2]);
        state.add_pane_tab(ids[3]);
        assert_eq!(state.tiled_panes.len(), 4);
        assert_eq!(state.active_tab().id, ids[3]);
        let sum: f32 = state.pane_ratios.iter().sum();
        assert!((sum - 1.0).abs() < 0.001);

        // 第 5 栏：提示并替换当前聚焦栏，不产生第 5 栏
        state
            .tabs
            .push(PaneTab::new_session(990, "arcpi", "第5会话", "Claude Code"));
        state.active_tab_idx = state.tabs.len() - 1;
        assert!(!state.add_pane_tab(990));
        assert_eq!(state.tiled_panes.len(), 4);
        assert!(state.tiled_panes.contains(&990));
        assert!(state
            .toast
            .as_ref()
            .is_some_and(|toast| toast.message.contains("最多支持 4 栏并排")));

        // 最大化 / 还原
        state.toggle_maximized_pane(990);
        assert_eq!(state.maximized_pane, Some(990));
        state.toggle_maximized_pane(990);
        assert_eq!(state.maximized_pane, None);

        // 关闭栏位直至退出分屏
        state.close_pane_tab(990);
        assert_eq!(state.tiled_panes.len(), 3);
        state.close_pane_tab(ids[2]);
        state.close_pane_tab(ids[1]);
        assert!(!state.is_split_active());
        assert!(state.tiled_panes.is_empty());
        assert!(state.pane_ratios.is_empty());
    }

    #[test]
    fn chat_drafts_are_preserved_when_switching_session_tabs() {
        let mut state = FmState::new();
        state.open_session_tab("arcpi", "会话A", "Claude Code");
        let tab_a = state.active_tab_idx;
        state.chat_reply_input.set_value("草稿 A");
        state.open_session_tab("arcpi", "会话B", "Claude Code");
        let tab_b = state.active_tab_idx;
        assert!(state.chat_reply_input.value.is_empty());
        state.chat_reply_input.set_value("草稿 B");
        state.select_tab(tab_a);
        assert_eq!(state.chat_reply_input.value, "草稿 A");
        state.select_tab(tab_b);
        assert_eq!(state.chat_reply_input.value, "草稿 B");
    }

    #[test]
    fn text_preview_reads_small_utf8_and_rejects_binary_or_large() {
        let tmp = std::env::temp_dir().join(format!("arcpi-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("dir");
        let text_path = tmp.join("note.txt");
        let bin_path = tmp.join("data.bin");
        let big_path = tmp.join("big.txt");
        std::fs::write(&text_path, "你好 ArcPi").expect("text");
        std::fs::write(&bin_path, [0u8, 1, 2, 3]).expect("bin");
        std::fs::write(&big_path, vec![b'a'; 2048]).expect("big");
        assert_eq!(
            read_text_preview(&text_path.to_string_lossy(), 64 * 1024).as_deref(),
            Some("你好 ArcPi")
        );
        assert!(read_text_preview(&bin_path.to_string_lossy(), 64 * 1024).is_none());
        assert!(read_text_preview(&big_path.to_string_lossy(), 1024).is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn recursive_search_finds_nested_files_and_skips_heavy_dirs() {
        let tmp = std::env::temp_dir().join(format!("arcpi-recurse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src").join("nested")).expect("dirs");
        std::fs::create_dir_all(tmp.join("node_modules")).expect("node_modules");
        std::fs::write(
            tmp.join("src").join("nested").join("needle.rs"),
            b"fn main() {}",
        )
        .expect("write nested");
        std::fs::write(tmp.join("node_modules").join("needle.js"), b"x").expect("write ignored");
        let path = tmp.to_string_lossy().to_string();

        let mut state = FmState::new();
        state.open_new_tab(path.clone());
        state.search_query.set_value("needle");
        state.search_include_subfolders = true;
        let hits = state.visible_entries_for(&path);
        assert!(hits.iter().any(|entry| entry.name == "needle.rs"));
        assert!(!hits.iter().any(|entry| entry.name == "needle.js"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn mention_candidates_list_project_files_and_directories() {
        let tmp = std::env::temp_dir().join(format!("arcpi-mention-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("src")).expect("create src");
        std::fs::write(tmp.join("Cargo.toml"), b"[package]").expect("write file");
        std::fs::write(tmp.join("src").join("main.rs"), b"fn main() {}").expect("write main");
        let path = tmp.to_string_lossy().to_string();

        let mut state = FmState::new();
        let pid = state
            .add_host_project(HostKind::ThisPc, path)
            .expect("add project");
        state.open_new_chat_tab(Some(pid));
        let all = state.mention_candidates("", 10);
        assert!(all.iter().any(|entry| entry == "src/"));
        assert!(all.iter().any(|entry| entry == "Cargo.toml"));
        let src = state.mention_candidates("src/", 10);
        assert!(src.iter().any(|entry| entry == "src/main.rs"));
        let filtered = state.mention_candidates("car", 10);
        assert_eq!(filtered, vec!["Cargo.toml".to_owned()]);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn active_project_path_resolves_from_active_session_tab() {
        let mut state = FmState::new();
        state.open_new_chat_tab(None);
        assert_eq!(state.active_project_path(), None);

        // 不经过新建对话页选择项目，直接打开既有会话标签时也应解析到会话所属项目目录
        state.open_session_tab("arcpi", "实现会话流", "Claude Code");
        assert_eq!(state.new_chat.project_id, None);
        assert_eq!(
            state.active_project_path().as_deref(),
            Some("E:\\bio_inf\\arcpi")
        );

        // 新建对话页仍使用草稿所选项目
        state.open_new_chat_tab(None);
        let pid = state
            .host_projects
            .iter()
            .find(|p| p.name == "arcpi")
            .map(|p| p.id)
            .expect("mock project");
        state.new_chat.project_id = Some(pid);
        assert_eq!(
            state.active_project_path().as_deref(),
            Some("E:\\bio_inf\\arcpi")
        );
    }

    #[test]
    fn format_elapsed_formats_seconds_and_minutes() {
        assert_eq!(format_elapsed(-1.0), "0.0s");
        assert_eq!(format_elapsed(0.42), "0.4s");
        assert_eq!(format_elapsed(12.34), "12.3s");
        assert_eq!(format_elapsed(65.9), "1m 05s");
        assert_eq!(format_elapsed(120.0), "2m 00s");
    }

    #[test]
    fn agent_labels_are_used_for_stream_and_process_exit_messages() {
        let mut state = FmState::new();
        let key = "codex-thread-label";
        let mut thread = ChatThread::live_for("hello");
        thread.set_agent_label("Codex");
        state.chat_threads.insert(key.to_owned(), thread);
        state.apply_agent_event(
            key,
            &arcpi_contract::AgentEvent::MessageDelta {
                text: "reply".to_owned(),
            },
        );
        state.apply_agent_event(
            key,
            &arcpi_contract::AgentEvent::ProcessExited {
                exit_code: Some(2),
                stderr_summary: None,
            },
        );
        let thread = state.chat_threads.get(key).expect("thread");
        let combined: Vec<String> = thread
            .items
            .iter()
            .filter_map(|item| match item {
                ChatMessageItem::Assistant { parts, meta, .. } => Some(format!(
                    "{meta}|{}",
                    parts.iter().map(|(_, t)| t.as_str()).collect::<String>()
                )),
                _ => None,
            })
            .collect();
        assert!(combined
            .iter()
            .any(|line| line.contains("Codex · 流式生成中")));
        assert!(combined
            .iter()
            .any(|line| line.contains("Codex · 进程已退出")));
        assert!(combined
            .iter()
            .any(|line| line.contains("Codex 进程异常退出")));
        assert!(!combined.iter().any(|line| line.contains("Claude 进程")));
    }

    #[test]
    fn git_info_applies_behind_and_working_tree_changes() {
        let mut thread = ChatThread::live_for("hi");
        let info = arcpi_core::GitRepoInfo {
            branch: "main".to_owned(),
            ahead: 2,
            behind: 1,
            changes: vec![arcpi_core::GitChangeEntry {
                path: "src/main.rs".to_owned(),
                status_code: " M".to_owned(),
                status_label: "修改".to_owned(),
                staged: false,
            }],
            branches: vec![arcpi_core::GitBranchEntry {
                name: "main".to_owned(),
                relative_time: "now".to_owned(),
            }],
        };
        thread.apply_git_info("E:\repo", Some(info));
        assert!(thread.git_probed);
        assert_eq!(thread.git_branch.as_deref(), Some("main"));
        assert_eq!(thread.git_ahead, 2);
        assert_eq!(thread.git_behind, 1);
        assert_eq!(thread.git_changes.len(), 1);
        assert_eq!(thread.git_changes[0].status_label, "修改");
        thread.apply_git_info("E:\repo", None);
        assert!(thread.git_repo_path.is_none());
        assert!(thread.git_changes.is_empty());
        assert_eq!(thread.git_behind, 0);
    }

    #[test]
    fn pane_tab_history_back_and_forward_navigation_work() {
        let mut tab = PaneTab::new(1, r"C:\tmp\a");
        assert!(!tab.can_back());
        assert!(!tab.can_forward());
        tab.navigate(r"C:\tmp\b".to_owned());
        tab.navigate(r"C:\tmp\c".to_owned());
        assert!(tab.can_back());
        assert!(tab.go_back());
        assert_eq!(tab.path, r"C:\tmp\b");
        assert!(tab.go_back());
        assert_eq!(tab.path, r"C:\tmp\a");
        assert!(!tab.go_back());
        assert!(tab.go_forward());
        assert_eq!(tab.path, r"C:\tmp\b");
        tab.navigate(r"C:\tmp\d".to_owned());
        assert!(!tab.can_forward());
        assert_eq!(tab.path, r"C:\tmp\d");
    }

    #[test]
    fn split_focus_slots_and_chat_render_window_helpers_work() {
        let mut state = FmState::new();
        state.open_session_tab("arcpi", "槽位A", "Claude Code");
        let a = state.active_tab().id;
        state.open_session_tab("arcpi", "槽位B", "Claude Code");
        let b = state.active_tab().id;
        assert!(!state.focus_pane_slot(0));
        state.start_split_with(a, b);
        assert!(state.focus_pane_slot(0));
        assert_eq!(state.active_tab().id, a);
        assert!(state.focus_pane_slot(1));
        assert_eq!(state.active_tab().id, b);
        assert!(!state.focus_pane_slot(4));

        let key = "render-window-thread";
        let mut thread = ChatThread::live_for("q");
        thread.render_limit = 80;
        thread.items = (0..200)
            .map(|i| ChatMessageItem::User {
                text: format!("m{i}"),
                source: "本机".to_owned(),
                timestamp: "刚刚".to_owned(),
            })
            .collect();
        state.chat_threads.insert(key.to_owned(), thread);
        state.grow_chat_render_limit(key, 40);
        assert_eq!(state.chat_threads.get(key).unwrap().render_limit, 120);
        state.expand_chat_render_all(key);
        assert!(state.chat_threads.get(key).unwrap().render_limit >= 200);
        state.toggle_long_message(key, 7);
        assert!(state
            .chat_threads
            .get(key)
            .unwrap()
            .expanded_long_messages
            .contains(&7));
        state.toggle_long_message(key, 7);
        assert!(!state
            .chat_threads
            .get(key)
            .unwrap()
            .expanded_long_messages
            .contains(&7));
    }

    #[test]
    fn palette_candidates_filter_500_sessions_within_budget() {
        let mut state = FmState::new();
        for idx in 0..500 {
            let pid = if idx % 2 == 0 { 101 } else { 102 };
            if let Some(project) = state.host_projects.iter_mut().find(|p| p.id == pid) {
                project.sessions.push(ProjectSession {
                    id: 900_000 + idx,
                    title: format!("性能筛选会话 {idx}"),
                    agent: "Claude Code".to_owned(),
                    created_rank: idx,
                    active_rank: idx,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                });
            }
        }
        let started = Instant::now();
        let results = state.palette_candidates("性能筛选会话 499");
        let elapsed = started.elapsed();
        assert!(results.iter().any(|c| c.label.contains("性能筛选会话 499")));
        assert!(
            elapsed.as_millis() < 1500,
            "palette filtering 500 sessions took {elapsed:?}"
        );
    }
}
