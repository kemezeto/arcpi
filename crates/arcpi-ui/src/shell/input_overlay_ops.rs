//! `input_ops.rs` 拆分模块：弹层与模态框键盘事件分发。

use super::*;

impl ArcPiShell {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_overlay_key_down(
        &mut self,
        key: &str,
        shift: bool,
        ctrl: bool,
        alt: bool,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(self.fm.overlay, Some(FmOverlay::ImageLightbox { .. })) {
            if key == "escape" {
                self.fm.overlay = None;
                self.fm.menu_anchor = None;
                cx.notify();
            }
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::ApprovalTextInput { .. })) {
            match key {
                "escape" => {
                    self.fm.overlay = None;
                    cx.notify();
                }
                "enter" => {
                    let submitted = if let Some(FmOverlay::ApprovalTextInput {
                        approval_id,
                        question_idx,
                        input,
                        ..
                    }) = &self.fm.overlay
                    {
                        let value = input.value.trim().to_owned();
                        (!value.is_empty()).then(|| (approval_id.clone(), *question_idx, value))
                    } else {
                        None
                    };
                    if let Some((approval_id, question_idx, value)) = submitted {
                        self.fm
                            .approval_text_answers
                            .entry(approval_id)
                            .or_default()
                            .insert(question_idx, value);
                        self.fm.overlay = None;
                    }
                    cx.notify();
                }
                _ => {
                    if let Some(FmOverlay::ApprovalTextInput { input, .. }) =
                        self.fm.overlay.as_mut()
                    {
                        Self::handle_text_key(input, key, shift, ctrl, alt, window, cx);
                    }
                    cx.notify();
                }
            }
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::OnboardingWelcome { .. })) {
            if key == "escape" {
                self.fm.onboarding.welcome_completed = true;
                self.fm.overlay = None;
                self.fm.menu_anchor = None;
                self.persist_ui_state_if_dirty();
                cx.notify();
            }
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::SidebarSearchPopup)) {
            let results =
                crate::sidebar_model::search_results(&self.fm, &self.fm.sidebar_search.value);
            match key {
                "escape" => {
                    self.fm.overlay = None;
                    self.fm.menu_anchor = None;
                    cx.notify();
                    return true;
                }
                "down" if !results.is_empty() => {
                    self.fm.sidebar_search_selected =
                        (self.fm.sidebar_search_selected + 1).min(results.len() - 1);
                    cx.notify();
                    return true;
                }
                "up" if !results.is_empty() => {
                    self.fm.sidebar_search_selected =
                        self.fm.sidebar_search_selected.saturating_sub(1);
                    cx.notify();
                    return true;
                }
                "enter" if !results.is_empty() => {
                    let idx = self.fm.sidebar_search_selected.min(results.len() - 1);
                    let item = match &results[idx] {
                        crate::sidebar_model::SidebarSearchResult::Project { host, project_id } => {
                            crate::sidebar_model::SidebarNavItem::Project {
                                host: *host,
                                project_id: *project_id,
                            }
                        }
                        crate::sidebar_model::SidebarSearchResult::Session {
                            project_id,
                            session_id,
                        } => crate::sidebar_model::SidebarNavItem::Session {
                            project_id: *project_id,
                            session_id: *session_id,
                        },
                    };
                    self.activate_sidebar_nav_item(&item, cx);
                    self.fm.overlay = None;
                    self.fm.menu_anchor = None;
                    self.fm.sidebar_search.set_value("");
                    self.fm.sidebar_search_selected = 0;
                    cx.notify();
                    return true;
                }
                _ => {
                    Self::handle_text_key(
                        &mut self.fm.sidebar_search,
                        key,
                        shift,
                        ctrl,
                        alt,
                        window,
                        cx,
                    );
                    self.fm.sidebar_search_selected = 0;
                    cx.notify();
                    return true;
                }
            }
        }

        if ctrl
            && alt
            && !shift
            && matches!(key, "left" | "right")
            && self.fm.overlay.is_none()
            && self.fm.right_panel.open
            && self.fm.right_panel.tabs.len() > 1
        {
            let len = self.fm.right_panel.tabs.len();
            let cur = self.fm.right_panel.active_tab_idx.min(len - 1);
            let next = if key == "left" {
                (cur + len - 1) % len
            } else {
                (cur + 1) % len
            };
            self.fm.select_right_panel_tab(next);
            let mode = self.fm.right_panel.active_mode();
            self.fm.right_terminal_focused = mode == RightPanelMode::Terminal;
            if mode == RightPanelMode::Git {
                self.spawn_git_probe_if_needed(cx);
            }
            if mode == RightPanelMode::Files {
                self.spawn_right_panel_files_refresh(None, cx);
            }
            cx.notify();
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RightPanelTabMenu { .. }))
            || matches!(self.fm.overlay, Some(FmOverlay::RightPanelTabListMenu))
            || matches!(self.fm.overlay, Some(FmOverlay::RightPanelFileMenu { .. }))
            || matches!(
                self.fm.overlay,
                Some(FmOverlay::RightPanelTerminalShellMenu { .. })
            )
        {
            if key == "escape" {
                self.fm.overlay = None;
                self.fm.menu_anchor = None;
                cx.notify();
            }
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RightPanelNewTabMenu)) {
            if key == "escape" {
                self.fm.overlay = None;
                self.fm.menu_anchor = None;
                cx.notify();
                return true;
            }
            if !ctrl && !alt && !shift {
                let mode = match key {
                    "t" => Some(RightPanelMode::Terminal),
                    "p" => Some(RightPanelMode::Web),
                    "f" => Some(RightPanelMode::Files),
                    "g" => Some(RightPanelMode::Git),
                    "r" => Some(RightPanelMode::Requests),
                    _ => None,
                };
                if let Some(mode) = mode {
                    self.open_right_panel_launcher_mode(mode, cx);
                    return true;
                }
            }
        }

        if self.fm.overlay.is_none()
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Launcher
            && !self.fm.settings_open
            && !self.fm.chat_reply_focused
            && !self.fm.new_chat.focused
            && !self.fm.settings.search_focused
            && !self.fm.settings.extensions.connector_search_focused
            && !self.fm.search_focused
            && !self.fm.path_input_focused
            && !self.fm.right_terminal_focused
            && !ctrl
            && !alt
            && !shift
        {
            let mode = match key {
                "t" => Some(RightPanelMode::Terminal),
                "p" => Some(RightPanelMode::Web),
                "f" => Some(RightPanelMode::Files),
                "g" => Some(RightPanelMode::Git),
                "r" => Some(RightPanelMode::Requests),
                _ => None,
            };
            if let Some(mode) = mode {
                self.open_right_panel_launcher_mode(mode, cx);
                return true;
            }
        }

        if self.workspace_file_list_active()
            && self.fm.overlay.is_none()
            && self.active_text_field().is_none()
            && !self.fm.settings_open
        {
            let is_secondary = self.fm.dual_pane_enabled && self.fm.focused_secondary;
            let path = self.fm.focused_workspace_path();
            let is_place = matches!(
                path.as_str(),
                "主页" | "拓展" | "用量" | "此电脑" | "WSL" | "bot"
            );
            if !is_place {
                let query = self.fm.search_query.value.clone();
                let entries = self.fm.visible_entries_for_display(
                    &path,
                    &query,
                    self.fm.search_include_subfolders,
                );
                let prefs = self.fm.prefs_for(&path);
                let selected = self.fm.workspace_selected_name();
                let cur_idx = selected
                    .as_deref()
                    .and_then(|name| entries.iter().position(|e| e.name == name));
                let page = 10usize;
                let grid_cols = || -> usize {
                    let pane = if is_secondary { 1 } else { 0 };
                    let width = self.fm_width_for(pane);
                    let (tile, gap) = match prefs.view {
                        ViewMode::Grid => (116.0, 8.0),
                        ViewMode::Tiles => (232.0, 8.0),
                        _ => return 1,
                    };
                    let inner = (width - LIST_INSET * 2.0).max(tile);
                    (((inner + gap) / (tile + gap)).floor() as usize).max(1)
                };
                let mut next_idx: Option<usize> = None;
                match key {
                    "up" if !ctrl && !alt && !entries.is_empty() => {
                        if prefs.view == ViewMode::Grid || prefs.view == ViewMode::Tiles {
                            let cols = grid_cols();
                            next_idx = Some(match cur_idx {
                                Some(i) if i >= cols => i - cols,
                                Some(i) => i,
                                None => 0,
                            });
                        } else {
                            next_idx = Some(match cur_idx {
                                Some(i) => i.saturating_sub(1),
                                None => entries.len() - 1,
                            });
                        }
                    }
                    "down" if !ctrl && !alt && !entries.is_empty() => {
                        if prefs.view == ViewMode::Grid || prefs.view == ViewMode::Tiles {
                            let cols = grid_cols();
                            next_idx = Some(match cur_idx {
                                Some(i) => (i + cols).min(entries.len() - 1),
                                None => 0,
                            });
                        } else {
                            next_idx = Some(match cur_idx {
                                Some(i) => (i + 1).min(entries.len() - 1),
                                None => 0,
                            });
                        }
                    }
                    "left" if !ctrl && !alt && !entries.is_empty() => {
                        if matches!(prefs.view, ViewMode::Grid | ViewMode::Tiles) {
                            if let Some(i) = cur_idx {
                                if i > 0 {
                                    next_idx = Some(i - 1);
                                }
                            }
                        }
                    }
                    "right" if !ctrl && !alt && !entries.is_empty() => {
                        if matches!(prefs.view, ViewMode::Grid | ViewMode::Tiles) {
                            let next = match cur_idx {
                                Some(i) => (i + 1).min(entries.len() - 1),
                                None => 0,
                            };
                            next_idx = Some(next);
                        }
                    }
                    "home" if !ctrl && !alt && !entries.is_empty() => {
                        next_idx = Some(0);
                    }
                    "end" if !ctrl && !alt && !entries.is_empty() => {
                        next_idx = Some(entries.len() - 1);
                    }
                    "pageup" if !ctrl && !alt && !entries.is_empty() => {
                        next_idx = Some(match cur_idx {
                            Some(i) => i.saturating_sub(page),
                            None => 0,
                        });
                    }
                    "pagedown" if !ctrl && !alt && !entries.is_empty() => {
                        next_idx = Some(match cur_idx {
                            Some(i) => (i + page).min(entries.len() - 1),
                            None => 0,
                        });
                    }
                    "enter" if !ctrl && !alt => {
                        if let Some(entry) = self.fm.selected_entry() {
                            self.open_entry(entry, cx);
                            cx.notify();
                        }
                        return true;
                    }
                    "backspace" if !ctrl && !alt => {
                        if self.fm.workspace_go_up(is_secondary) {
                            cx.notify();
                        }
                        return true;
                    }
                    "left" if alt && !ctrl && !shift => {
                        if self.fm.workspace_go_up(is_secondary) {
                            cx.notify();
                        }
                        return true;
                    }
                    "right" if alt && !ctrl && !shift => {
                        if self.fm.workspace_go_forward(is_secondary) {
                            cx.notify();
                        }
                        return true;
                    }
                    "c" if ctrl && !alt && !shift => {
                        if let Some(entry) = self.fm.selected_entry() {
                            let path = entry.full_path();
                            self.copy_path_to_clipboard(path, cx);
                        }
                        return true;
                    }
                    "escape" if !ctrl && !alt => {
                        self.fm.focused_secondary = is_secondary;
                        self.fm.set_workspace_selected(None);
                        cx.notify();
                        return true;
                    }
                    _ => {}
                }
                if let Some(idx) = next_idx {
                    let name = entries[idx].name.clone();
                    self.fm.focused_secondary = is_secondary;
                    self.fm.set_workspace_selected(Some(name));
                    self.scroll_workspace_selection_into_view(
                        is_secondary,
                        &path,
                        &prefs,
                        idx,
                        entries.len(),
                    );
                    cx.notify();
                    return true;
                }
            }
        }

        if !self.fm.sidebar_collapsed
            && self.fm.overlay.is_none()
            && !self.right_panel_list_focused()
            && !self.workspace_file_list_active()
            && !self.fm.chat_reply_focused
            && !self.fm.new_chat.focused
            && !self.fm.settings_open
            && !self.fm.search_focused
            && !self.fm.path_input_focused
            && !self.fm.right_terminal_focused
            && matches!(key, "up" | "down" | "left" | "right" | "enter" | "escape")
        {
            let items = crate::sidebar_model::navigation_items(&self.fm);
            if !items.is_empty() {
                match key {
                    "down" | "up" => {
                        if !self.fm.sidebar_keyboard_active {
                            self.fm.sidebar_keyboard_active = true;
                            self.fm.sidebar_nav_index = if key == "down" {
                                0
                            } else {
                                items.len().saturating_sub(1)
                            };
                        } else if key == "down" {
                            self.fm.sidebar_nav_index =
                                (self.fm.sidebar_nav_index + 1).min(items.len() - 1);
                        } else {
                            self.fm.sidebar_nav_index = self.fm.sidebar_nav_index.saturating_sub(1);
                        }
                        cx.notify();
                        return true;
                    }
                    "enter" if self.fm.sidebar_keyboard_active => {
                        let idx = self.fm.sidebar_nav_index.min(items.len() - 1);
                        if let Some(item) = items.get(idx).cloned() {
                            self.activate_sidebar_nav_item(&item, cx);
                        }
                        return true;
                    }
                    "left" | "right" if self.fm.sidebar_keyboard_active => {
                        let idx = self.fm.sidebar_nav_index.min(items.len() - 1);
                        if let Some(item) = items.get(idx).cloned() {
                            match item {
                                crate::sidebar_model::SidebarNavItem::Project {
                                    project_id,
                                    ..
                                } => {
                                    self.fm.toggle_host_project_expand(project_id);
                                }
                                crate::sidebar_model::SidebarNavItem::Host(host) => {
                                    if let Some(section) = self
                                        .fm
                                        .sidebar_sections
                                        .iter_mut()
                                        .find(|section| section.id == host.section_id())
                                    {
                                        section.expanded = key == "right";
                                    }
                                }
                                _ => {}
                            }
                            cx.notify();
                        }
                        return true;
                    }
                    "escape" if self.fm.sidebar_keyboard_active => {
                        self.fm.sidebar_keyboard_active = false;
                        cx.notify();
                        return true;
                    }
                    _ => {}
                }
            }
        }

        if ctrl && !alt && key == "c" {
            if let Some(selection) = self.fm.chat_text_selection.as_ref() {
                let text = selection.selected_text();
                if !text.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.fm.toast = Some(ToastNotice {
                        message: "已复制所选文本".to_owned(),
                        can_undo: false,
                    });
                    cx.notify();
                    return true;
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::NewChatModelMenu)) {
            match key {
                "escape" => {
                    self.fm.overlay = None;
                    self.fm.menu_anchor = None;
                    self.fm.model_menu_highlight = None;
                    self.fm.model_menu_query.clear();
                    cx.notify();
                    return true;
                }
                "backspace" => {
                    self.fm.model_menu_query.pop();
                    self.fm.model_menu_highlight = None;
                    cx.notify();
                    return true;
                }
                "down" | "up" => {
                    let catalog = crate::new_chat_popovers::model_menu_catalog(&self.fm);
                    if !catalog.is_empty() {
                        let fallback =
                            crate::new_chat_popovers::model_menu_selected_index(&self.fm, &catalog)
                                .unwrap_or(0);
                        let current = self
                            .fm
                            .model_menu_highlight
                            .unwrap_or(fallback)
                            .min(catalog.len() - 1);
                        let next = if key == "down" {
                            (current + 1).min(catalog.len() - 1)
                        } else {
                            current.saturating_sub(1)
                        };
                        self.fm.model_menu_highlight = Some(next);
                        cx.notify();
                    }
                    return true;
                }
                "enter" => {
                    let catalog = crate::new_chat_popovers::model_menu_catalog(&self.fm);
                    if !catalog.is_empty() {
                        let fallback =
                            crate::new_chat_popovers::model_menu_selected_index(&self.fm, &catalog)
                                .unwrap_or(0);
                        let index = self
                            .fm
                            .model_menu_highlight
                            .unwrap_or(fallback)
                            .min(catalog.len() - 1);
                        if let Some(info) = catalog.get(index).cloned() {
                            self.apply_model_menu_choice(&info, cx);
                        }
                    }
                    return true;
                }
                _ => {
                    if !ctrl && !alt {
                        if let Some(kc) = ev.keystroke.key_char.as_deref() {
                            if !kc.is_empty() && !kc.chars().any(char::is_control) {
                                self.fm.model_menu_query.push_str(kc);
                                self.fm.model_menu_highlight = None;
                                cx.notify();
                            }
                        }
                    }
                    return true;
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            if let Some(FmOverlay::PathMentionMenu {
                target,
                query,
                entries,
                selected,
                start_byte,
            }) = self.fm.overlay.take()
            {
                match key {
                    "down" => {
                        let next = (selected + 1).min(entries.len().saturating_sub(1));
                        self.fm.overlay = Some(FmOverlay::PathMentionMenu {
                            target,
                            query,
                            entries,
                            selected: next,
                            start_byte,
                        });
                        cx.notify();
                        return true;
                    }
                    "up" => {
                        let next = selected.saturating_sub(1);
                        self.fm.overlay = Some(FmOverlay::PathMentionMenu {
                            target,
                            query,
                            entries,
                            selected: next,
                            start_byte,
                        });
                        cx.notify();
                        return true;
                    }
                    "enter" | "tab" => {
                        if let Some(entry) = entries.get(selected).cloned() {
                            self.apply_mention(target, start_byte, &entry);
                        }
                        cx.notify();
                        return true;
                    }
                    "escape" => {
                        cx.notify();
                        return true;
                    }
                    _ => {}
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::CommandPalette { .. })) {
            if let Some(FmOverlay::CommandPalette {
                mut input,
                mut selected,
            }) = self.fm.overlay.take()
            {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                let candidates = self.fm.palette_candidates(&input.value);
                match key {
                    "down" => {
                        if !candidates.is_empty() {
                            selected = (selected + 1).min(candidates.len() - 1);
                        }
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                        cx.notify();
                    }
                    "up" => {
                        selected = selected.saturating_sub(1);
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                        cx.notify();
                    }
                    "enter" => {
                        if let Some(item) = candidates.get(selected) {
                            self.run_palette_target(item.target.clone(), cx);
                        } else {
                            cx.notify();
                        }
                    }
                    _ => {
                        Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected: 0 });
                        cx.notify();
                    }
                }
                return true;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::AddProjectModal { .. })) {
            if let Some(FmOverlay::AddProjectModal { host, mut input }) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    if host == HostKind::Wsl {
                        let typed = input.value.trim().to_owned();
                        if let Some(distro) = self.fm.wsl_selected_distro.clone() {
                            if typed.starts_with('/') || typed == "~" || typed.starts_with("~/") {
                                self.fm.overlay = Some(FmOverlay::AddProjectModal { host, input });
                                self.browse_wsl_dir(distro, typed, cx);
                                return true;
                            }
                        }
                        let raw = self.current_wsl_target_path(&typed);
                        let resolved = arcpi_contract::normalize_wsl_project_input(
                            &raw,
                            self.fm.wsl_selected_distro.as_deref(),
                        );
                        self.add_project_persisted(host, resolved);
                        cx.notify();
                        return true;
                    }
                    self.add_project_persisted(host, input.value);
                    cx.notify();
                    return true;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::AddProjectModal { host, input });
                cx.notify();
                return true;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RenameProjectModal { .. })) {
            if let Some(FmOverlay::RenameProjectModal {
                project_id,
                mut input,
            }) = self.fm.overlay.take()
            {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    self.rename_project_persisted(project_id, input.value);
                    cx.notify();
                    return true;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::RenameProjectModal { project_id, input });
                cx.notify();
                return true;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::RenameSessionModal { .. })) {
            if let Some(FmOverlay::RenameSessionModal {
                project_id,
                session_id,
                mut input,
            }) = self.fm.overlay.take()
            {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    self.rename_session_persisted(project_id, session_id, input.value);
                    cx.notify();
                    return true;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::RenameSessionModal {
                    project_id,
                    session_id,
                    input,
                });
                cx.notify();
                return true;
            }
        }

        if matches!(
            self.fm.overlay,
            Some(FmOverlay::RenameRightPanelTabModal { .. })
        ) {
            if let Some(FmOverlay::RenameRightPanelTabModal { idx, mut input }) =
                self.fm.overlay.take()
            {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    if let Some(tab) = self.fm.right_panel.tabs.get_mut(idx) {
                        let title = input.value.trim();
                        tab.title_override = (!title.is_empty()).then(|| title.to_owned());
                    }
                    cx.notify();
                    return true;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::RenameRightPanelTabModal { idx, input });
                cx.notify();
                return true;
            }
        }

        if self.handle_extensions_modal_key(key, shift, ctrl, alt, window, cx) {
            return true;
        }

        if matches!(self.fm.overlay, Some(FmOverlay::ProfileEditorModal(_))) {
            if let Some(FmOverlay::ProfileEditorModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    self.fm.overlay = None;
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    state.error = None;
                    self.fm.overlay = Some(FmOverlay::ProfileEditorModal(state));
                    self.save_profile_editor(cx);
                    return true;
                }
                if key == "tab" {
                    state.focus = if shift {
                        (state.focus + 3) % 4
                    } else {
                        (state.focus + 1) % 4
                    };
                } else {
                    let field = match state.focus {
                        0 => &mut state.name,
                        1 => &mut state.executable,
                        2 => &mut state.model,
                        _ => &mut state.extra_args,
                    };
                    Self::handle_text_key(field, key, shift, ctrl, alt, window, cx);
                    state.error = None;
                }
                self.fm.overlay = Some(FmOverlay::ProfileEditorModal(state));
                cx.notify();
                return true;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::NewFolderModal { .. })) {
            if let Some(FmOverlay::NewFolderModal { mut input }) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" {
                    let name = input.value;
                    self.fm.create_folder(Some(name));
                    cx.notify();
                    return true;
                }
                Self::handle_text_key(&mut input, key, shift, ctrl, alt, window, cx);
                self.fm.overlay = Some(FmOverlay::NewFolderModal { input });
                cx.notify();
                return true;
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::ChatGitMenu)) {
            let key_path = self.fm.active_tab().chat_key().to_owned();
            if self
                .fm
                .chat_threads
                .get(&key_path)
                .is_some_and(|t| t.git_search_focused)
            {
                if let Some(t) = self.fm.chat_threads.get_mut(&key_path) {
                    Self::handle_text_key(&mut t.git_search, key, shift, ctrl, alt, window, cx);
                    cx.notify();
                    return true;
                }
            }
        }

        if matches!(self.fm.overlay, Some(FmOverlay::NewChatProjectMenu))
            && self.fm.new_chat.project_search_focused
        {
            Self::handle_text_key(
                &mut self.fm.new_chat.project_search,
                key,
                shift,
                ctrl,
                alt,
                window,
                cx,
            );
            cx.notify();
            return true;
        }

        false
    }
}
