//! 启动期持久化状态读取与恢复（自 `ui_store.rs` 纯结构拆分）。

use super::*;

pub struct LoadedUi {
    pub ui: PersistedUiState,
    pub layout: LayoutStateRecord,
}

pub fn load_persisted(core: &AppCore) -> LoadedUi {
    let ui = core
        .get_setting(UI_STATE_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<PersistedUiState>(&raw).ok())
        .unwrap_or_default();
    let layout = core.get_layout().unwrap_or_default();
    LoadedUi { ui, layout }
}

pub struct RestoredUi {
    pub sidebar_width: Option<f32>,
}

/// 启动时清理占位标签（对齐 Kettu 方案）：
/// - 若已恢复到真实会话标签，移除默认 `D:\` 与多余 `新对话`，保留原焦点会话；
/// - 若未恢复到任何会话，移除默认 `D:\`，仅保留一个干净的 `新对话` 页。
pub fn finalize_startup_tabs(fm: &mut FmState) {
    let is_dummy_d = |tab: &crate::fm_state::PaneTab| {
        tab.id == 1 && tab.kind == TabKind::Workspace && tab.path == "D:\\" && tab.agent.is_none()
    };
    let has_session = fm
        .tabs
        .iter()
        .any(|tab| tab.kind == TabKind::Workspace && tab.agent.is_some());
    let active_id = fm.active_tab().id;
    if has_session {
        fm.tabs
            .retain(|tab| !is_dummy_d(tab) && tab.kind != TabKind::NewChat);
    } else {
        fm.tabs.retain(|tab| !is_dummy_d(tab));
        if fm.tabs.is_empty() {
            let id = fm.next_id;
            fm.next_id += 1;
            fm.tabs.push(crate::fm_state::PaneTab::new_chat(id));
            fm.active_tab_idx = 0;
            fm.last_chat_tab_id = Some(id);
            fm.clear_split();
            fm.focused_secondary = false;
            fm.settings_open = false;
            return;
        }
    }
    fm.active_tab_idx = fm
        .tabs
        .iter()
        .position(|tab| tab.id == active_id)
        .unwrap_or(0);
    fm.prune_split_panes();
}

/// 启动时恢复设置页偏好、侧栏分组状态与上次打开的会话标签。
pub fn restore_ui_state(core: &AppCore, fm: &mut FmState) -> RestoredUi {
    let loaded = load_persisted(core);
    apply_settings(&mut fm.settings, &loaded.ui.settings);
    fm.dual_pane_enabled = loaded.ui.dual_pane_enabled;
    if !loaded.ui.secondary_path.is_empty() {
        fm.secondary_path = loaded.ui.secondary_path.clone();
    }
    if !loaded.ui.secondary_history.is_empty() {
        fm.secondary_history = loaded.ui.secondary_history.clone();
        fm.secondary_history_idx = loaded
            .ui
            .secondary_history_idx
            .min(fm.secondary_history.len() - 1);
    }
    for (path, prefs) in &loaded.ui.folder_prefs {
        fm.folder_prefs.insert(path.clone(), prefs.to_prefs());
    }
    fm.sidebar_collapsed = loaded.layout.sidebar_collapsed;
    fm.floating_ball_pos = loaded.ui.floating_ball_pos;
    fm.onboarding = loaded.ui.onboarding.clone();
    fm.claude_models = loaded.ui.claude_models.clone();
    fm.codex_models = loaded.ui.codex_models.clone();
    fm.pi_models = loaded.ui.pi_models.clone();
    fm.extra_agent_models = loaded.ui.extra_agent_models.clone();
    fm.claude_commands = loaded.ui.claude_commands.clone();
    fm.codex_commands = loaded.ui.codex_commands.clone();
    fm.pi_commands = loaded.ui.pi_commands.clone();
    fm.extra_agent_commands = loaded.ui.extra_agent_commands.clone();
    fm.show_hidden = loaded.ui.show_hidden;
    if loaded.ui.composer_height > 0.0 {
        fm.composer_height = loaded.ui.composer_height.clamp(48.0, 420.0);
    }
    if let Some(filter) = loaded
        .ui
        .sidebar_host_filter
        .as_deref()
        .and_then(parse_host_filter)
    {
        fm.sidebar_host_filter = filter;
    }
    if let Some(sort) = loaded
        .ui
        .this_pc_sort
        .as_deref()
        .and_then(parse_project_sort)
    {
        fm.this_pc_sort = sort;
    }
    if let Some(sort) = loaded.ui.wsl_sort.as_deref().and_then(parse_project_sort) {
        fm.wsl_sort = sort;
    }
    fm.collapsed_remote_peers = loaded.ui.collapsed_remote_peers.iter().cloned().collect();
    if !loaded.ui.sidebar_sections.is_empty() {
        let mut rebuilt = Vec::new();
        for item in &loaded.ui.sidebar_sections {
            if let Some(id) = parse_sidebar_section_id(&item.id) {
                if !rebuilt
                    .iter()
                    .any(|s: &crate::fm_state::SidebarSectionConfig| s.id == id)
                {
                    rebuilt.push(crate::fm_state::SidebarSectionConfig {
                        id,
                        visible: item.visible,
                        expanded: item.expanded,
                    });
                }
            }
        }
        for default_sec in &fm.sidebar_sections {
            if !rebuilt.iter().any(|s| s.id == default_sec.id) {
                rebuilt.push(default_sec.clone());
            }
        }
        if !rebuilt.is_empty() {
            fm.sidebar_sections = rebuilt;
        }
    }

    for project in &mut fm.host_projects {
        if let Some(prefs) = loaded.ui.project_prefs.get(&project.path) {
            project.pinned_local = prefs.pinned_local;
            project.pinned_global = prefs.pinned_global;
            project.archived = prefs.archived;
            if let Some(sort) = parse_session_sort(&prefs.session_sort) {
                project.session_sort = sort;
            }
            project.show_archived_sessions = prefs.show_archived_sessions;
            if let Some(expanded) = prefs.expanded {
                project.expanded = expanded;
            }
        }
    }

    for session_id in loaded.layout.panes.iter().take(4) {
        if core.get_session(session_id).ok().flatten().is_none() {
            continue;
        }
        if let Some((project_name, title, agent)) = fm.find_project_session_by_db_id(session_id) {
            let _ = fm.open_session_tab_with_core(&project_name, &title, &agent, session_id, core);
        }
    }

    if let Some(active) = &loaded.layout.maximized_pane_id {
        if core.get_session(active).ok().flatten().is_some() {
            if let Some((project_name, title, agent)) = fm.find_project_session_by_db_id(active) {
                if fm
                    .open_session_tab_with_core(&project_name, &title, &agent, active, core)
                    .is_ok()
                {
                    if let Some(idx) = fm.tabs.iter().position(|tab| {
                        tab.kind == TabKind::Workspace && tab.chat_key() == active.as_str()
                    }) {
                        fm.active_tab_idx = idx;
                    }
                }
            }
        }
    }

    for (key, persisted) in &loaded.ui.session_launch {
        let snapshot = SessionLaunchSnapshot {
            profile_id: persisted.profile_id.as_deref().map(ProfileId::from_raw),
            model: persisted.model.clone(),
            permission: persisted
                .permission
                .as_deref()
                .and_then(parse_permission_mode),
            effort: persisted.effort.clone(),
            fast_mode: persisted.fast_mode,
            ultracode: persisted.ultracode,
            fork_session: false,
        };
        fm.launch_snapshots.insert(key.clone(), snapshot);
        fm.apply_launch_snapshot_to_thread(key);
    }

    fm.pending_agent_handoff = loaded
        .ui
        .pending_agent_handoffs
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();

    fm.wsl_agent_versions = loaded.ui.wsl_agent_versions.clone();
    fm.persisted_remote_peers = loaded.ui.remote_peers.clone();
    fm.pinned_favorite_sessions = loaded.ui.pinned_favorite_sessions.clone();
    fm.sync_pinned_favorite_titles();

    for thread in fm.chat_threads.values_mut() {
        let kind = arcpi_contract::AgentKind::from_label(&thread.agent_label);
        if thread.model_catalog.is_empty() {
            let cached: &[arcpi_contract::AgentModelInfo] = match kind {
                arcpi_contract::AgentKind::Claude => &fm.claude_models,
                arcpi_contract::AgentKind::Codex => &fm.codex_models,
                arcpi_contract::AgentKind::Pi => &fm.pi_models,
                other => fm
                    .extra_agent_models
                    .get(other.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            };
            if !cached.is_empty() {
                thread.model_catalog = cached.to_vec();
            }
        }
        if thread.commands.is_empty() {
            let cached: &[arcpi_contract::AgentCommandInfo] = match kind {
                arcpi_contract::AgentKind::Claude => &fm.claude_commands,
                arcpi_contract::AgentKind::Codex => &fm.codex_commands,
                arcpi_contract::AgentKind::Pi => &fm.pi_commands,
                other => fm
                    .extra_agent_commands
                    .get(other.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            };
            if !cached.is_empty() {
                thread.commands = cached.to_vec();
            }
        }
    }

    if let Some(agent) = loaded
        .ui
        .new_chat
        .agent
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fm.new_chat.agent = agent.to_owned();
    }
    if let Some(model) = loaded
        .ui
        .new_chat
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        fm.new_chat.model_name = model.to_owned();
    }
    fm.new_chat.model_explicit = loaded.ui.new_chat.model_explicit;
    if let Some(effort) = loaded
        .ui
        .new_chat
        .effort
        .as_deref()
        .and_then(crate::fm_state::EffortLevel::from_cli)
    {
        fm.new_chat.effort = effort;
    }
    fm.new_chat.fast_mode = loaded.ui.new_chat.fast_mode;
    fm.new_chat.ultracode = loaded.ui.new_chat.ultracode;
    if let Some(approval) = loaded
        .ui
        .new_chat
        .approval
        .as_deref()
        .and_then(parse_approval_mode)
    {
        fm.new_chat.approval = approval;
    }
    if let Some(host) = loaded.ui.new_chat.host.as_deref().and_then(parse_host_kind) {
        fm.new_chat.host = host;
    }

    for (key, p) in &loaded.ui.session_telemetry {
        let tel = crate::fm_state::SessionTelemetry {
            live_model: p.live_model.clone(),
            context_window: p.context_window,
            last_input_tokens: p.last_input_tokens,
            last_output_tokens: p.last_output_tokens,
            last_cache_read: p.last_cache_read,
            last_cache_creation: p.last_cache_creation,
            total_input_tokens: p.total_input_tokens,
            total_output_tokens: p.total_output_tokens,
            total_cache_read: p.total_cache_read,
            total_cache_creation: p.total_cache_creation,
            speed_readings: p.speed_readings.clone(),
            turn_speed_tokens: p.turn_speed_tokens,
            turn_speed_ms: p.turn_speed_ms,
            turn_speed_requests: p.turn_speed_requests,
            session_speed_tokens: p.session_speed_tokens,
            session_speed_ms: p.session_speed_ms,
            session_speed_requests: p.session_speed_requests,
            last_request_ms: p.last_request_ms,
            last_first_token_ms: p.last_first_token_ms,
            first_token_at: None,
            total_cost_microusd: p.total_cost_microusd,
            recent_requests: p.recent_requests.clone(),
            requests_drawer_open: false,
        };
        fm.telemetry_snapshots.insert(key.clone(), tel);
        fm.apply_telemetry_snapshot_to_thread(key);
    }

    // 右侧拓展栏状态与标签在激活会话恢复之后再应用，确保挂在最终激活会话上且 Files 能读到项目目录
    fm.right_panel.open = loaded.ui.right_panel_open;
    fm.right_panel.expanded = loaded.ui.right_panel_expanded;
    fm.right_panel.solo_mode = fm.right_panel.open && loaded.ui.right_panel_solo;
    fm.right_panel.custom_width = loaded.ui.right_panel_width;
    if !loaded.ui.right_panel_tabs.is_empty() {
        let mut tabs = Vec::new();
        for persisted in &loaded.ui.right_panel_tabs {
            let Some(mode) = parse_right_panel_mode(&persisted.mode) else {
                continue;
            };
            // 未接入的占位标签不再恢复到界面（保持入口与内容一致）。
            if matches!(
                mode,
                RightPanelMode::Apps | RightPanelMode::Artifacts | RightPanelMode::SideChat
            ) {
                continue;
            }
            let mut tab = RightPanelTab::new(tabs.len() as u64 + 1, mode);
            tab.browse_path = persisted.browse_path.clone();
            tab.file_sort = crate::fm_state::FileSortField::parse(&persisted.file_sort);
            tab.file_sort_desc = persisted.file_sort_desc;
            tab.show_hidden = persisted.show_hidden;
            tab.worktrees_collapsed = persisted.worktrees_collapsed;
            tab.web_history = persisted.web_history.clone();
            let legacy_terminal_default = loaded.ui.settings.settings_version.unwrap_or(1) < 2;
            tab.term_shell =
                if legacy_terminal_default && persisted.term_shell.as_deref() == Some("cmd") {
                    None
                } else {
                    persisted
                        .term_shell
                        .as_deref()
                        .map(crate::right_panel::terminal_pty::normalize_terminal_shell_setting)
                };
            tab.term_restore_output = persisted.term_recent_output.clone();
            tab.term_recent_output = persisted.term_recent_output.clone();
            tab.title_override = persisted.title_override.clone();
            tabs.push(tab);
        }
        if !tabs.is_empty() {
            let active = loaded.ui.right_panel_active_tab.min(tabs.len() - 1);
            fm.right_panel.next_tab_id = tabs.len() as u64 + 1;
            fm.right_panel.tabs = tabs;
            for idx in 0..fm.right_panel.tabs.len() {
                fm.right_panel.active_tab_idx = idx;
                if fm.right_panel.active_mode() == RightPanelMode::Files {
                    let target = fm
                        .right_panel
                        .active_tab()
                        .and_then(|tab| tab.browse_path.clone());
                    fm.refresh_right_panel_files(target);
                }
            }
            fm.right_panel.active_tab_idx = active;
        }
    }

    // 恢复左右分屏标签与比例（必须在会话标签恢复后按线程键匹配）
    if loaded.ui.tiled_pane_tabs.len() >= 2 {
        let mut ids: Vec<u64> = Vec::new();
        for key in &loaded.ui.tiled_pane_tabs {
            if let Some(tab) = fm
                .tabs
                .iter()
                .find(|tab| tab.chat_key() == key.as_str() || &tab.path == key)
            {
                if !ids.contains(&tab.id) {
                    ids.push(tab.id);
                }
            }
        }
        if ids.len() >= 2 {
            fm.tiled_panes = ids;
            fm.pane_ratios = loaded.ui.pane_ratios.clone();
            fm.normalize_pane_ratios();
            fm.maximized_pane = loaded
                .ui
                .maximized_pane_tab
                .as_deref()
                .and_then(|key| {
                    fm.tabs
                        .iter()
                        .find(|tab| tab.chat_key() == key || tab.path == key)
                        .map(|tab| tab.id)
                })
                .filter(|id| fm.tiled_panes.contains(id));
            let active_id = fm.active_tab().id;
            if fm.tiled_panes.contains(&active_id) {
                fm.focus_pane_tab(active_id);
            } else if let Some(first) = fm.tiled_panes.first().copied() {
                fm.focus_pane_tab(first);
            }
        }
    }

    RestoredUi {
        sidebar_width: loaded
            .layout
            .split_ratios
            .first()
            .copied()
            .filter(|width| width.is_finite() && *width >= 120.0),
    }
}
