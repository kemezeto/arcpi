//! 设置持久化与 JSON 导入/导出（自 `ui_store.rs` 纯结构拆分）。

use super::*;

/// 可序列化的设置页偏好（排除搜索框等瞬态字段）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PersistedSettings {
    /// 设置结构版本；缺失表示旧版本（用于一次性迁移终端默认 Shell）。
    #[serde(default)]
    pub settings_version: Option<u32>,
    pub tab_strip_place: String,
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub keep_running_in_bg: bool,
    pub show_floating_ball: bool,
    pub stream_markdown: bool,
    pub enter_to_send: bool,
    pub notify_on_approval: bool,
    pub notify_on_complete: bool,
    pub browser_open_external: bool,
    pub remote_wsl_auto_detect: bool,
    pub remote_enabled: bool,
    pub remote_allow_lan: bool,
    pub remote_port: u16,
    pub remote_bind_ip: Option<String>,
    pub remote_relay_url: Option<String>,
    pub remote_relay_key: Option<String>,
    pub remember_memory_across_sessions: bool,
    pub auto_check_updates: bool,
    pub reduce_motion: bool,
    pub terminal_shell: String,
    pub terminal_font_size: f32,
    pub terminal_ligatures: bool,
    pub ext: crate::settings_extras::ExtendedSettings,
}

impl Default for PersistedSettings {
    fn default() -> Self {
        snapshot_settings(&SettingsState::default())
    }
}

fn tab_strip_place_str(place: TabStripPlace) -> &'static str {
    match place {
        TabStripPlace::TitleBar => "title_bar",
        TabStripPlace::OwnRow => "own_row",
    }
}

fn parse_tab_strip_place(raw: &str) -> Option<TabStripPlace> {
    match raw {
        "title_bar" => Some(TabStripPlace::TitleBar),
        "own_row" => Some(TabStripPlace::OwnRow),
        _ => None,
    }
}

pub(super) fn session_sort_str(mode: SessionSortMode) -> &'static str {
    match mode {
        SessionSortMode::RecentActive => "recent_active",
        SessionSortMode::CreatedTime => "created_time",
        SessionSortMode::Name => "name",
        SessionSortMode::Custom => "custom",
    }
}

pub(super) fn parse_session_sort(raw: &str) -> Option<SessionSortMode> {
    match raw {
        "recent_active" => Some(SessionSortMode::RecentActive),
        "created_time" => Some(SessionSortMode::CreatedTime),
        "name" => Some(SessionSortMode::Name),
        "custom" => Some(SessionSortMode::Custom),
        _ => None,
    }
}

pub fn snapshot_settings(settings: &SettingsState) -> PersistedSettings {
    PersistedSettings {
        settings_version: Some(2),
        tab_strip_place: tab_strip_place_str(settings.tab_strip_place).to_owned(),
        launch_on_startup: settings.launch_on_startup,
        show_tray_icon: settings.show_tray_icon,
        keep_running_in_bg: settings.keep_running_in_bg,
        show_floating_ball: settings.show_floating_ball,
        stream_markdown: settings.stream_markdown,
        enter_to_send: settings.enter_to_send,
        notify_on_approval: settings.notify_on_approval,
        notify_on_complete: settings.notify_on_complete,
        browser_open_external: settings.browser_open_external,
        remote_wsl_auto_detect: settings.remote_wsl_auto_detect,
        remote_enabled: settings.remote_enabled,
        remote_allow_lan: settings.remote_allow_lan,
        remote_port: settings.remote_port,
        remote_bind_ip: settings.remote_bind_ip.clone(),
        remote_relay_url: settings.remote_relay_url.clone(),
        remote_relay_key: settings.remote_relay_key.clone(),
        remember_memory_across_sessions: settings.remember_memory_across_sessions,
        auto_check_updates: settings.auto_check_updates,
        reduce_motion: settings.reduce_motion,
        terminal_shell: settings.terminal_shell.clone(),
        terminal_font_size: settings.terminal_font_size,
        terminal_ligatures: settings.terminal_ligatures,
        ext: settings.ext.clone(),
    }
}

/// 导出不含任何敏感信息的设置 JSON 文本。
pub fn export_settings_json(settings: &SettingsState) -> AppResult<String> {
    let mut snap = snapshot_settings(settings);
    snap.remote_relay_key = None;
    serde_json::to_string_pretty(&snap)
        .map_err(|e| AppError::new(AppErrorCode::DbWriteFailed, format!("序列化设置失败：{e}")))
}

/// 从 JSON 文本校验并应用设置（兼容旧版本缺省字段）。
pub fn import_settings_json(raw: &str, settings: &mut SettingsState) -> AppResult<()> {
    let parsed: PersistedSettings = serde_json::from_str(raw).map_err(|e| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("设置文件格式无效：{e}"),
        )
    })?;
    apply_settings(settings, &parsed);
    Ok(())
}

pub fn apply_settings(settings: &mut SettingsState, persisted: &PersistedSettings) {
    if let Some(place) = parse_tab_strip_place(&persisted.tab_strip_place) {
        settings.tab_strip_place = place;
    }
    settings.launch_on_startup = persisted.launch_on_startup;
    settings.show_tray_icon = persisted.show_tray_icon;
    settings.keep_running_in_bg = persisted.keep_running_in_bg;
    settings.show_floating_ball = persisted.show_floating_ball;
    settings.stream_markdown = persisted.stream_markdown;
    settings.enter_to_send = persisted.enter_to_send;
    settings.notify_on_approval = persisted.notify_on_approval;
    settings.notify_on_complete = persisted.notify_on_complete;
    settings.browser_open_external = persisted.browser_open_external;
    settings.remote_wsl_auto_detect = persisted.remote_wsl_auto_detect;
    settings.remote_enabled = persisted.remote_enabled;
    settings.remote_allow_lan = persisted.remote_allow_lan && persisted.remote_enabled;
    settings.remote_port = if persisted.remote_port >= 1024 {
        persisted.remote_port
    } else {
        4567
    };
    settings.remote_bind_ip = persisted
        .remote_bind_ip
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "0.0.0.0")
        .map(ToOwned::to_owned);
    settings.remote_relay_url = persisted
        .remote_relay_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    settings.remote_relay_key = persisted
        .remote_relay_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned);
    settings.remember_memory_across_sessions = persisted.remember_memory_across_sessions;
    settings.auto_check_updates = persisted.auto_check_updates;
    settings.reduce_motion = persisted.reduce_motion;
    let settings_version = persisted.settings_version.unwrap_or(1);
    let normalized_shell = crate::right_panel::terminal_pty::normalize_terminal_shell_setting(
        &persisted.terminal_shell,
    );
    settings.terminal_shell = if settings_version < 2 && persisted.terminal_shell == "cmd" {
        // 旧版本默认是 cmd；升级后一次性把未显式改过的默认值迁移到 PowerShell。
        "powershell".to_owned()
    } else {
        normalized_shell
    };
    settings.terminal_font_size =
        crate::right_panel::terminal_pty::clamp_terminal_font_size(persisted.terminal_font_size);
    settings.terminal_ligatures = persisted.terminal_ligatures;
    settings.ext = persisted.ext.clone();
}
