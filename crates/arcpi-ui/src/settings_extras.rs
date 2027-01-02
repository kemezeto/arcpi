//! 设置页扩展模型与本地辅助逻辑：P0/P1 设置枚举、存储空间扫描与安全清理、大小格式化。
//!
//! 所有清理操作严格限定在可再生目录（`backups/` 中超出保留数的旧快照与 `logs/` 中的轮转日志），
//! SQLite 主库（`data/arcpi.db`）始终标记为受保护且不可删除。

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 会话执行过程卡片的默认展开策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TraceExpandMode {
    #[default]
    Collapsed,
    ThinkingOnly,
    Expanded,
}

impl TraceExpandMode {
    pub const ALL: [Self; 3] = [Self::Collapsed, Self::ThinkingOnly, Self::Expanded];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Collapsed => "全部收起",
            Self::ThinkingOnly => "仅思考",
            Self::Expanded => "全部展开",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Collapsed => "collapsed",
            Self::ThinkingOnly => "thinking_only",
            Self::Expanded => "expanded",
        }
    }
}

/// Agent 运行中再次点击发送时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunningSendMode {
    #[default]
    Queue,
    Interrupt,
}

impl RunningSendMode {
    pub const ALL: [Self; 2] = [Self::Queue, Self::Interrupt];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Queue => "加入队列",
            Self::Interrupt => "立即打断",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Interrupt => "interrupt",
        }
    }
}

/// 对话内容区域最大宽度档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConversationWidth {
    #[default]
    Standard,
    Wide,
    Adaptive,
}

impl ConversationWidth {
    pub const ALL: [Self; 3] = [Self::Standard, Self::Wide, Self::Adaptive];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Standard => "标准",
            Self::Wide => "宽屏",
            Self::Adaptive => "自适应",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Wide => "wide",
            Self::Adaptive => "adaptive",
        }
    }

    pub const fn max_width_px(self) -> f32 {
        match self {
            Self::Standard => 720.0,
            Self::Wide => 1040.0,
            Self::Adaptive => 10_000.0,
        }
    }
}

/// 正文与代码块字号档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FontScalePreset {
    Compact,
    #[default]
    Standard,
    Comfortable,
}

impl FontScalePreset {
    pub const ALL: [Self; 3] = [Self::Compact, Self::Standard, Self::Comfortable];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Compact => "紧凑",
            Self::Standard => "标准",
            Self::Comfortable => "舒适",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Standard => "standard",
            Self::Comfortable => "comfortable",
        }
    }

    pub const fn multiplier(self) -> f32 {
        match self {
            Self::Compact => 0.92,
            Self::Standard => 1.0,
            Self::Comfortable => 1.12,
        }
    }
}

/// 新会话默认工作区策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NewSessionWorkspace {
    #[default]
    CurrentDir,
    Worktree,
}

impl NewSessionWorkspace {
    pub const ALL: [Self; 2] = [Self::CurrentDir, Self::Worktree];

    pub const fn label(self) -> &'static str {
        match self {
            Self::CurrentDir => "当前目录",
            Self::Worktree => "新建 Worktree",
        }
    }

    pub const fn key(self) -> &'static str {
        match self {
            Self::CurrentDir => "current_dir",
            Self::Worktree => "worktree",
        }
    }
}

/// 集中存放 P0/P1 新增的设置项，保持 `fm_state.rs` 体量精简且 100% 向后兼容 `#[serde(default)]`。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtendedSettings {
    pub restore_last_session: bool,
    pub confirm_quit_while_running: bool,
    pub notify_on_error: bool,
    pub trace_expand_mode: TraceExpandMode,
    pub auto_collapse_after_turn: bool,
    pub running_send_mode: RunningSendMode,
    pub restore_prompt_on_cancel: bool,
    pub prompt_suggestions: bool,
    pub show_speed_indicator: bool,
    pub show_context_indicator: bool,
    pub conversation_width: ConversationWidth,
    pub code_block_wrap: bool,
    pub code_block_collapse: bool,
    pub font_scale: FontScalePreset,
    pub new_session_workspace: NewSessionWorkspace,
}

impl Default for ExtendedSettings {
    fn default() -> Self {
        Self {
            restore_last_session: true,
            confirm_quit_while_running: true,
            notify_on_error: true,
            trace_expand_mode: TraceExpandMode::Collapsed,
            auto_collapse_after_turn: false,
            running_send_mode: RunningSendMode::Queue,
            restore_prompt_on_cancel: true,
            prompt_suggestions: true,
            show_speed_indicator: true,
            show_context_indicator: true,
            conversation_width: ConversationWidth::Standard,
            code_block_wrap: false,
            code_block_collapse: true,
            font_scale: FontScalePreset::Standard,
            new_session_workspace: NewSessionWorkspace::CurrentDir,
        }
    }
}

impl ExtendedSettings {
    pub fn general_modified_count(&self) -> usize {
        let def = Self::default();
        usize::from(self.restore_last_session != def.restore_last_session)
            + usize::from(self.confirm_quit_while_running != def.confirm_quit_while_running)
    }

    pub fn appearance_modified_count(&self) -> usize {
        let def = Self::default();
        usize::from(self.conversation_width != def.conversation_width)
            + usize::from(self.code_block_wrap != def.code_block_wrap)
            + usize::from(self.code_block_collapse != def.code_block_collapse)
            + usize::from(self.font_scale != def.font_scale)
    }

    pub fn chat_modified_count(&self) -> usize {
        let def = Self::default();
        usize::from(self.trace_expand_mode != def.trace_expand_mode)
            + usize::from(self.auto_collapse_after_turn != def.auto_collapse_after_turn)
            + usize::from(self.running_send_mode != def.running_send_mode)
            + usize::from(self.restore_prompt_on_cancel != def.restore_prompt_on_cancel)
            + usize::from(self.prompt_suggestions != def.prompt_suggestions)
            + usize::from(self.show_speed_indicator != def.show_speed_indicator)
            + usize::from(self.show_context_indicator != def.show_context_indicator)
    }

    pub fn notifications_modified_count(&self) -> usize {
        usize::from(self.notify_on_error != Self::default().notify_on_error)
    }

    pub fn devtools_modified_count(&self) -> usize {
        usize::from(self.new_session_workspace != Self::default().new_session_workspace)
    }
}

use crate::fm_state::{SettingsCategory, SettingsState, TabStripPlace};

impl SettingsState {
    pub fn general_modified_count(&self) -> usize {
        let def = Self::default();
        let mut n = self.ext.general_modified_count();
        if self.launch_on_startup {
            n += 1;
        }
        if self.show_tray_icon != def.show_tray_icon {
            n += 1;
        }
        if self.keep_running_in_bg != def.keep_running_in_bg {
            n += 1;
        }
        if self.show_floating_ball != def.show_floating_ball {
            n += 1;
        }
        n
    }

    pub fn appearance_modified_count(&self) -> usize {
        usize::from(self.tab_strip_place != TabStripPlace::default())
            + usize::from(self.reduce_motion)
            + self.ext.appearance_modified_count()
    }

    pub fn chat_modified_count(&self) -> usize {
        usize::from(!self.stream_markdown)
            + usize::from(!self.enter_to_send)
            + self.ext.chat_modified_count()
    }

    pub fn notifications_modified_count(&self) -> usize {
        usize::from(!self.notify_on_approval)
            + usize::from(!self.notify_on_complete)
            + self.ext.notifications_modified_count()
    }

    pub fn devtools_modified_count(&self) -> usize {
        usize::from(self.terminal_shell != "powershell")
            + usize::from((self.terminal_font_size - 13.0).abs() > f32::EPSILON)
            + usize::from(self.terminal_ligatures)
            + self.ext.devtools_modified_count()
    }

    pub fn reset_category(&mut self, cat: SettingsCategory) {
        let def = Self::default();
        match cat {
            SettingsCategory::General => {
                self.launch_on_startup = false;
                self.show_tray_icon = def.show_tray_icon;
                self.keep_running_in_bg = def.keep_running_in_bg;
                self.show_floating_ball = def.show_floating_ball;
                self.ext.restore_last_session = def.ext.restore_last_session;
                self.ext.confirm_quit_while_running = def.ext.confirm_quit_while_running;
            }
            SettingsCategory::Appearance => {
                self.tab_strip_place = def.tab_strip_place;
                self.reduce_motion = def.reduce_motion;
                self.ext.conversation_width = def.ext.conversation_width;
                self.ext.code_block_wrap = def.ext.code_block_wrap;
                self.ext.code_block_collapse = def.ext.code_block_collapse;
                self.ext.font_scale = def.ext.font_scale;
            }
            SettingsCategory::Chat => {
                self.stream_markdown = def.stream_markdown;
                self.enter_to_send = def.enter_to_send;
                self.ext.trace_expand_mode = def.ext.trace_expand_mode;
                self.ext.auto_collapse_after_turn = def.ext.auto_collapse_after_turn;
                self.ext.running_send_mode = def.ext.running_send_mode;
                self.ext.restore_prompt_on_cancel = def.ext.restore_prompt_on_cancel;
                self.ext.show_speed_indicator = def.ext.show_speed_indicator;
                self.ext.show_context_indicator = def.ext.show_context_indicator;
                self.ext.prompt_suggestions = def.ext.prompt_suggestions;
            }
            SettingsCategory::Notifications => {
                self.notify_on_approval = def.notify_on_approval;
                self.notify_on_complete = def.notify_on_complete;
                self.ext.notify_on_error = def.ext.notify_on_error;
            }
            SettingsCategory::Browser => self.browser_open_external = def.browser_open_external,
            SettingsCategory::Remote => {
                self.remote_wsl_auto_detect = def.remote_wsl_auto_detect;
                self.remote_enabled = def.remote_enabled;
                self.remote_allow_lan = def.remote_allow_lan;
            }
            SettingsCategory::Memory => {
                self.remember_memory_across_sessions = def.remember_memory_across_sessions;
            }
            SettingsCategory::Updates => self.auto_check_updates = def.auto_check_updates,
            SettingsCategory::DevTools => {
                self.terminal_shell = def.terminal_shell;
                self.terminal_font_size = def.terminal_font_size;
                self.terminal_ligatures = def.terminal_ligatures;
                self.ext.new_session_workspace = def.ext.new_session_workspace;
            }
            _ => {}
        }
    }

    /// 重置所有已接入分类为默认值（保留当前打开的分类与搜索框）。
    pub fn reset_all(&mut self) {
        let active = self.active;
        let def = Self::default();
        self.tab_strip_place = def.tab_strip_place;
        self.launch_on_startup = false;
        self.show_tray_icon = def.show_tray_icon;
        self.keep_running_in_bg = def.keep_running_in_bg;
        self.show_floating_ball = def.show_floating_ball;
        self.stream_markdown = def.stream_markdown;
        self.enter_to_send = def.enter_to_send;
        self.notify_on_approval = def.notify_on_approval;
        self.notify_on_complete = def.notify_on_complete;
        self.browser_open_external = def.browser_open_external;
        self.remote_wsl_auto_detect = def.remote_wsl_auto_detect;
        self.remote_enabled = def.remote_enabled;
        self.remote_allow_lan = def.remote_allow_lan;
        self.remote_port = def.remote_port;
        self.remember_memory_across_sessions = def.remember_memory_across_sessions;
        self.auto_check_updates = def.auto_check_updates;
        self.reduce_motion = def.reduce_motion;
        self.terminal_shell = def.terminal_shell;
        self.terminal_font_size = def.terminal_font_size;
        self.terminal_ligatures = def.terminal_ligatures;
        self.ext = def.ext;
        self.active = active;
    }
}

/// 本地存储分类统计。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageCategoryReport {
    pub key: &'static str,
    pub label: &'static str,
    pub desc: &'static str,
    pub file_count: usize,
    pub bytes: u64,
    pub protected: bool,
}

/// 本地 `%LOCALAPPDATA%\ArcPi` 存储扫描结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageScanReport {
    pub categories: Vec<StorageCategoryReport>,
}

impl StorageScanReport {
    pub fn total_bytes(&self) -> u64 {
        self.categories.iter().map(|c| c.bytes).sum()
    }

    pub fn cleanable_bytes(&self) -> u64 {
        self.categories
            .iter()
            .filter(|c| !c.protected)
            .map(|c| c.bytes)
            .sum()
    }
}

/// 返回 ArcPi 本地数据根目录（`%LOCALAPPDATA%\ArcPi`，缺失时回退至系统临时目录）。
pub fn arcpi_app_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ArcPi")
}

/// 默认设置导出/导入文件路径。
pub fn settings_export_path() -> PathBuf {
    arcpi_app_dir().join("backups").join("settings-export.json")
}

fn dir_stats(dir: &Path) -> (usize, u64) {
    let Ok(rd) = fs::read_dir(dir) else {
        return (0, 0);
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in rd.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            files += 1;
            bytes = bytes.saturating_add(meta.len());
        } else if meta.is_dir() {
            let (sub_f, sub_b) = dir_stats(&entry.path());
            files += sub_f;
            bytes = bytes.saturating_add(sub_b);
        }
    }
    (files, bytes)
}

/// 扫描本地存储分类占用；`data/` 始终标记为受保护不可清理。
pub fn scan_local_storage(base: &Path) -> StorageScanReport {
    let (data_files, data_bytes) = dir_stats(&base.join("data"));
    let (backup_files, backup_bytes) = dir_stats(&base.join("backups"));
    let (log_files, log_bytes) = dir_stats(&base.join("logs"));
    StorageScanReport {
        categories: vec![
            StorageCategoryReport {
                key: "data",
                label: "会话数据库（受保护）",
                desc: "SQLite 主库与 WAL 文件，包含全部会话历史，不可清理",
                file_count: data_files,
                bytes: data_bytes,
                protected: true,
            },
            StorageCategoryReport {
                key: "backups",
                label: "数据库备份快照",
                desc: "清理时自动保留最新 3 份快照与 settings-export.json",
                file_count: backup_files,
                bytes: backup_bytes,
                protected: false,
            },
            StorageCategoryReport {
                key: "logs",
                label: "运行诊断日志",
                desc: "仅清理历史轮转日志，保留当前活动 arcpi.log",
                file_count: log_files,
                bytes: log_bytes,
                protected: false,
            },
        ],
    }
}

/// 清理 `backups/` 中超出 `keep_latest` 的旧快照（仅匹配 `arcpi-backup-*.db`）。
pub fn clean_old_backups(base: &Path, keep_latest: usize) -> std::io::Result<(usize, u64)> {
    let dir = base.join("backups");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Ok((0, 0));
    };
    let mut items: Vec<(String, PathBuf, u64)> = Vec::new();
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("arcpi-backup-") || !name.ends_with(".db") {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                items.push((name, entry.path(), meta.len()));
            }
        }
    }
    // 文件名包含毫秒时间戳，按字典序倒序即可精确保留最新快照。
    items.sort_by(|a, b| b.0.cmp(&a.0));
    let mut removed = 0usize;
    let mut freed = 0u64;
    for (_, path, size) in items.into_iter().skip(keep_latest) {
        fs::remove_file(&path)?;
        removed += 1;
        freed = freed.saturating_add(size);
    }
    Ok((removed, freed))
}

/// 清理 `logs/` 中的历史轮转日志（保留当前活动 `arcpi.log`）。
pub fn clean_rotated_logs(base: &Path) -> std::io::Result<(usize, u64)> {
    let dir = base.join("logs");
    let Ok(rd) = fs::read_dir(&dir) else {
        return Ok((0, 0));
    };
    let mut removed = 0usize;
    let mut freed = 0u64;
    for entry in rd.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let is_rotated = name.starts_with("arcpi.log.") || name.ends_with(".old");
        if !is_rotated {
            continue;
        }
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                fs::remove_file(entry.path())?;
                removed += 1;
                freed = freed.saturating_add(meta.len());
            }
        }
    }
    Ok((removed, freed))
}

/// 设置页行级搜索索引（对齐 Kettu 行级过滤体验）。
pub const SETTINGS_SEARCH_INDEX: &[(SettingsCategory, &str, &str)] = &[
    (
        SettingsCategory::General,
        "语言",
        "language locale 跟随系统",
    ),
    (
        SettingsCategory::General,
        "登录 Windows 时启动",
        "startup boot 开机启动",
    ),
    (SettingsCategory::General, "在通知区域显示图标", "tray 托盘"),
    (
        SettingsCategory::General,
        "关闭窗口后继续在后台运行",
        "background 后台常驻",
    ),
    (
        SettingsCategory::General,
        "启动时恢复上次会话",
        "restore session 恢复对话",
    ),
    (
        SettingsCategory::General,
        "运行中退出前确认",
        "confirm quit 退出确认",
    ),
    (
        SettingsCategory::General,
        "备份设置（导出 / 导入）",
        "export import json 导出 导入",
    ),
    (
        SettingsCategory::General,
        "全部重置为默认值",
        "reset all 重置 默认",
    ),
    (
        SettingsCategory::Appearance,
        "界面主题",
        "theme dark gray light 暗色 浅色",
    ),
    (
        SettingsCategory::Appearance,
        "标签栏位置",
        "tab strip titlebar 标题栏",
    ),
    (
        SettingsCategory::Appearance,
        "减少动画",
        "reduce motion 动效",
    ),
    (
        SettingsCategory::Appearance,
        "对话内容宽度",
        "width 标准 宽屏 自适应",
    ),
    (
        SettingsCategory::Appearance,
        "正文与代码字号",
        "font scale size 字号 紧凑 舒适",
    ),
    (
        SettingsCategory::Appearance,
        "代码块自动换行",
        "code wrap 换行 折行",
    ),
    (
        SettingsCategory::Appearance,
        "超长代码块默认折叠",
        "code collapse 折叠",
    ),
    (
        SettingsCategory::Chat,
        "流式渲染 Markdown",
        "markdown stream 流式",
    ),
    (
        SettingsCategory::Chat,
        "Enter 直接发送消息",
        "enter send 发送 快捷键",
    ),
    (
        SettingsCategory::Chat,
        "运行中发送行为",
        "queue interrupt 队列 打断",
    ),
    (
        SettingsCategory::Chat,
        "停止生成时恢复草稿",
        "restore prompt cancel 草稿",
    ),
    (
        SettingsCategory::Chat,
        "执行过程默认展开",
        "trace expand 思考 展开",
    ),
    (
        SettingsCategory::Chat,
        "回合结束后自动折叠过程",
        "auto collapse 折叠 过程",
    ),
    (
        SettingsCategory::Chat,
        "显示输出速度指示",
        "speed tok/s 速度 指示",
    ),
    (
        SettingsCategory::Chat,
        "显示上下文占用指示",
        "context window 上下文 占比",
    ),
    (
        SettingsCategory::Notifications,
        "审批请求提醒",
        "approval notify 审批 通知",
    ),
    (
        SettingsCategory::Notifications,
        "任务完成提醒",
        "complete notify 完成 通知",
    ),
    (
        SettingsCategory::Notifications,
        "异常与错误提醒",
        "error notify 异常 错误",
    ),
    (
        SettingsCategory::Notifications,
        "测试通知通道",
        "test notify 测试通知",
    ),
    (
        SettingsCategory::DevTools,
        "右侧终端 Shell",
        "terminal shell cmd powershell pwsh wsl 终端 字号 font size",
    ),
    (
        SettingsCategory::DevTools,
        "新会话默认工作区",
        "worktree workspace 工作区",
    ),
    (
        SettingsCategory::DevTools,
        "系统 Git CLI 状态",
        "git version cli 检测",
    ),
    (
        SettingsCategory::DevTools,
        "结构化 JSON 日志",
        "log 日志 目录",
    ),
    (
        SettingsCategory::Storage,
        "数据库目录 / 备份 / 完整性",
        "sqlite db backup integrity 备份",
    ),
    (
        SettingsCategory::Storage,
        "空间扫描与安全清理",
        "storage scan clean 清理 占用",
    ),
    (
        SettingsCategory::Storage,
        "已归档会话管理",
        "archive 归档 恢复 删除",
    ),
    (
        SettingsCategory::About,
        "版本与图标资源",
        "version about license thesvg",
    ),
];

/// 按空格分词匹配设置项标题与关键词。
pub fn search_settings_rows(query: &str) -> Vec<(SettingsCategory, &'static str)> {
    let trimmed = query.trim().to_lowercase();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = trimmed.split_whitespace().collect();
    SETTINGS_SEARCH_INDEX
        .iter()
        .filter(|(cat, label, keywords)| {
            let hay = format!(
                "{} {} {}",
                cat.label().to_lowercase(),
                label.to_lowercase(),
                keywords.to_lowercase()
            );
            words.iter().all(|w| hay.contains(w))
        })
        .map(|(cat, label, _)| (*cat, *label))
        .collect()
}

/// 将字节数格式化为紧凑中文可读单位。
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else {
        format!("{:.2} GB", b / GB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("arcpi-settings-extras-{tag}-{stamp}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn extended_settings_json_roundtrip_and_defaults() {
        let parsed: ExtendedSettings = serde_json::from_str("{}").expect("empty object defaults");
        assert_eq!(parsed, ExtendedSettings::default());

        let custom = ExtendedSettings {
            trace_expand_mode: TraceExpandMode::Expanded,
            running_send_mode: RunningSendMode::Interrupt,
            conversation_width: ConversationWidth::Wide,
            font_scale: FontScalePreset::Comfortable,
            new_session_workspace: NewSessionWorkspace::Worktree,
            code_block_wrap: true,
            notify_on_error: false,
            ..ExtendedSettings::default()
        };
        let json = serde_json::to_string(&custom).expect("serialize");
        let restored: ExtendedSettings = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(restored, custom);
        assert_eq!(custom.chat_modified_count(), 2);
        assert_eq!(custom.appearance_modified_count(), 3);
        assert_eq!(custom.notifications_modified_count(), 1);
        assert_eq!(custom.devtools_modified_count(), 1);
    }

    #[test]
    fn storage_scan_protects_database_and_cleaners_are_safe() {
        let base = temp_test_dir("storage");
        fs::create_dir_all(base.join("data")).unwrap();
        fs::create_dir_all(base.join("backups")).unwrap();
        fs::create_dir_all(base.join("logs")).unwrap();

        fs::write(base.join("data/arcpi.db"), vec![1u8; 64]).unwrap();
        fs::write(base.join("backups/settings-export.json"), b"{}").unwrap();
        for i in 1..=5 {
            fs::write(
                base.join(format!("backups/arcpi-backup-100{i}.db")),
                vec![2u8; 10],
            )
            .unwrap();
        }
        fs::write(base.join("logs/arcpi.log"), vec![3u8; 20]).unwrap();
        fs::write(base.join("logs/arcpi.log.1"), vec![4u8; 30]).unwrap();
        fs::write(base.join("logs/prev.old"), vec![5u8; 15]).unwrap();

        let report = scan_local_storage(&base);
        assert_eq!(report.categories.len(), 3);
        assert!(report.categories[0].protected);
        assert_eq!(report.categories[0].bytes, 64);
        assert_eq!(report.cleanable_bytes(), 52 + 65);

        let (b_cnt, b_freed) = clean_old_backups(&base, 3).unwrap();
        assert_eq!((b_cnt, b_freed), (2, 20));
        assert!(base.join("backups/arcpi-backup-1005.db").exists());
        assert!(base.join("backups/arcpi-backup-1004.db").exists());
        assert!(base.join("backups/arcpi-backup-1003.db").exists());
        assert!(base.join("backups/settings-export.json").exists());
        assert!(!base.join("backups/arcpi-backup-1001.db").exists());

        let (l_cnt, l_freed) = clean_rotated_logs(&base).unwrap();
        assert_eq!((l_cnt, l_freed), (2, 45));
        assert!(base.join("logs/arcpi.log").exists());
        assert!(base.join("data/arcpi.db").exists());

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn format_bytes_scales_cleanly() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }

    #[test]
    fn search_settings_rows_and_layout_scales_work() {
        assert_eq!(ConversationWidth::Standard.max_width_px(), 720.0);
        assert_eq!(ConversationWidth::Wide.max_width_px(), 1040.0);
        assert!(ConversationWidth::Adaptive.max_width_px() > 5000.0);
        assert!(FontScalePreset::Compact.multiplier() < 1.0);
        assert!(FontScalePreset::Comfortable.multiplier() > 1.0);

        let hits = search_settings_rows("worktree");
        assert!(hits
            .iter()
            .any(|(cat, _)| *cat == SettingsCategory::DevTools));
        let hits = search_settings_rows("归档");
        assert!(hits
            .iter()
            .any(|(cat, _)| *cat == SettingsCategory::Storage));
        assert!(search_settings_rows("").is_empty());
    }
}
