//! `shell.rs` 拆分模块：input_ops（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    /// 列表回车续号（有序 `1. ` / 无序 `- ` / 任务 `- [ ] `），空列表项自动清除标记结束列表。
    fn insert_newline_with_list(field: &mut TextFieldState) {
        let caret = field.selection_bytes().end.min(field.value.len());
        let line_start = field.value[..caret].rfind('\n').map(|i| i + 1).unwrap_or(0);
        let current_line = &field.value[line_start..caret];
        match crate::composer_extras::list_continuation_for_line(current_line) {
            crate::composer_extras::ListContinuation::Insert(seq) => {
                field.replace_text_in_range(None, &seq);
            }
            crate::composer_extras::ListContinuation::ClearEmptyPrefix(prefix_len) => {
                let end = (line_start + prefix_len).min(field.value.len());
                field.set_caret_byte(line_start, false);
                field.set_caret_byte(end, true);
                field.replace_text_in_range(None, "");
            }
            crate::composer_extras::ListContinuation::None => {
                field.insert_newline();
            }
        }
    }

    pub(crate) fn handle_text_key(
        field: &mut TextFieldState,
        key: &str,
        shift: bool,
        ctrl: bool,
        alt: bool,
        window: &Window,
        cx: &Context<Self>,
    ) {
        // Windows 经典键位
        if ctrl && !alt && key == "insert" {
            if let Some(text) = field.selected_text() {
                cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
            }
            return;
        }
        if shift && !ctrl && !alt && key == "insert" {
            if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                field.replace_text_in_range(None, &text);
            }
            return;
        }
        if shift && !ctrl && !alt && key == "delete" {
            if let Some(text) = field.cut_selection() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return;
        }
        if ctrl && !alt {
            match key {
                "c" => {
                    if let Some(text) = field.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                    return;
                }
                "x" => {
                    if let Some(text) = field.cut_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                    return;
                }
                "v" => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        field.replace_text_in_range(None, &text);
                    }
                    return;
                }
                _ => {}
            }
        }
        if field.handle_layout_key(window, key, shift, alt) {
            return;
        }
        if field.handle_edit_key(key, shift, ctrl, alt) {
            return;
        }
        field.apply_ime_keystroke(key, ctrl, alt);
    }
    pub(crate) fn on_key_down(
        &mut self,
        ev: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = ev.keystroke.key.as_str();
        let shift = ev.keystroke.modifiers.shift;
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        if ctrl && shift && !alt && key == "f" && self.fm.overlay.is_none() {
            self.fm.overlay = Some(FmOverlay::SidebarSearchPopup);
            self.fm.menu_anchor = Some((120.0, 40.0));
            self.fm.settings.search_focused = false;
            self.fm.settings.extensions.connector_search_focused = false;
            self.fm.search_focused = false;
            self.fm.chat_reply_focused = false;
            self.fm.new_chat.focused = false;
            self.fm.sidebar_search.set_value("");
            self.fm.sidebar_search_selected = 0;
            cx.notify();
            return;
        }

        if self.handle_overlay_key_down(key, shift, ctrl, alt, ev, window, cx) {
            return;
        }

        if self.session_find.open
            && !self.fm.settings_open
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
            && !self.fm.chat_reply_focused
            && !self.fm.new_chat.focused
            && !self.fm.search_focused
        {
            match key {
                "escape" => {
                    self.session_find.close_bar();
                }
                "enter" => {
                    let tab_key = self.fm.active_tab().chat_key().to_owned();
                    let thread = self.fm.chat_thread_or_sample(&tab_key);
                    let matches = crate::session_find::find_matches_in_thread(
                        &thread.items,
                        &self.session_find.query,
                    );
                    let delta = if shift { -1 } else { 1 };
                    if let Some(idx) = self.session_find.step(delta, matches.len()) {
                        let target_item = matches[idx].item_idx;
                        self.scroll_tab_to_item(&tab_key, target_item);
                    }
                }
                "backspace" => {
                    self.session_find.query.pop();
                    self.session_find.active_match_idx = 0;
                }
                "v" if ctrl && !alt => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        let next = format!("{}{}", self.session_find.query, text);
                        self.session_find.set_query(next);
                    }
                }
                _ if !ctrl && !alt => {
                    if let Some(kc) = ev.keystroke.key_char.as_deref() {
                        if !kc.is_empty() && !kc.chars().any(char::is_control) {
                            let next = format!("{}{kc}", self.session_find.query);
                            self.session_find.set_query(next);
                        }
                    }
                }
                _ => {}
            }
            cx.notify();
            return;
        }

        if self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
            && self.fm.chat_reply_focused
        {
            if key == "tab" && ev.keystroke.modifiers.shift {
                self.fm.new_chat.approval = self.fm.new_chat.approval.next_safe();
                cx.notify();
                return;
            }
            let chat_key = self.fm.active_tab().chat_key().to_owned();
            let live_commands: Vec<arcpi_contract::AgentCommandInfo> = self
                .fm
                .chat_threads
                .get(&chat_key)
                .map(|t| t.commands.clone())
                .unwrap_or_default();
            let caret_now = self.fm.chat_reply_input.selection_bytes().end;
            let active_slash = crate::slash_commands::active_slash_trigger(
                &self.fm.chat_reply_input.value,
                caret_now,
                self.fm.slash_menu_dismissed_start,
            )
            .and_then(|trigger| {
                let items = crate::slash_commands::matching_slash_entries_for_query(
                    &trigger.query,
                    &live_commands,
                );
                (!items.is_empty()).then_some((trigger, items))
            });
            if let Some((trigger, items)) = active_slash {
                if !shift && !ctrl && !alt && self.fm.overlay.is_none() {
                    if key == "up" {
                        let len = items.len();
                        let cur = self.fm.slash_menu_selected.min(len - 1);
                        self.fm.slash_menu_selected = if cur == 0 { len - 1 } else { cur - 1 };
                        cx.notify();
                        return;
                    }
                    if key == "down" {
                        let len = items.len();
                        let cur = self.fm.slash_menu_selected.min(len - 1);
                        self.fm.slash_menu_selected = (cur + 1) % len;
                        cx.notify();
                        return;
                    }
                    if key == "escape" {
                        self.fm.slash_menu_dismissed_start = Some(trigger.start);
                        self.fm.slash_menu_selected = 0;
                        cx.notify();
                        return;
                    }
                    if key == "tab" || key == "enter" {
                        let idx = self.fm.slash_menu_selected.min(items.len() - 1);
                        let chosen = &items[idx].command;
                        let (next, new_caret) = crate::slash_commands::apply_slash_choice(
                            &self.fm.chat_reply_input.value,
                            &trigger,
                            chosen,
                        );
                        self.fm.chat_reply_input.set_value(next);
                        self.fm.chat_reply_input.set_caret_byte(new_caret, false);
                        self.fm.slash_menu_selected = 0;
                        self.fm.slash_menu_dismissed_start = Some(trigger.start);
                        cx.notify();
                        return;
                    }
                }
            } else if key == "tab"
                && !shift
                && !ctrl
                && !alt
                && self.fm.overlay.is_none()
                && self.fm.accept_prompt_suggestion(&chat_key)
            {
                cx.stop_propagation();
                cx.notify();
                return;
            }
            let prev_value = self.fm.chat_reply_input.value.clone();
            if key == "enter" && !ev.keystroke.modifiers.alt {
                let broadcast = ctrl && self.fm.is_split_active();
                if broadcast
                    || enter_sends_message(self.fm.settings.enter_to_send, shift, ctrl, alt)
                {
                    self.fm.slash_menu_selected = 0;
                    self.fm.slash_menu_dismissed_start = None;
                    self.submit_active_chat_reply_with_broadcast(broadcast, cx);
                } else {
                    Self::insert_newline_with_list(&mut self.fm.chat_reply_input);
                }
            } else if ctrl && !alt && key == "v" {
                let mut handled_attachment = false;
                if let Some(item) = cx.read_from_clipboard() {
                    for entry in item.entries() {
                        match entry {
                            gpui::ClipboardEntry::Image(img) => {
                                let ext = match img.format {
                                    gpui::ImageFormat::Jpeg => "jpg",
                                    gpui::ImageFormat::Webp => "webp",
                                    gpui::ImageFormat::Gif => "gif",
                                    gpui::ImageFormat::Bmp => "bmp",
                                    _ => "png",
                                };
                                if let Ok(path) =
                                    crate::composer_extras::save_pasted_image_bytes(&img.bytes, ext)
                                {
                                    let id = self.fm.next_id;
                                    self.fm.next_id += 1;
                                    let label = crate::composer_extras::attachment_label(&path);
                                    self.fm.composer_attachments.push(
                                        crate::composer_extras::ComposerAttachment {
                                            id,
                                            label,
                                            path,
                                            is_image: true,
                                        },
                                    );
                                    self.fm.toast = Some(ToastNotice {
                                        message: "已粘贴图片附件".to_owned(),
                                        can_undo: false,
                                    });
                                    handled_attachment = true;
                                }
                            }
                            gpui::ClipboardEntry::ExternalPaths(paths) => {
                                for p in paths.paths() {
                                    let id = self.fm.next_id;
                                    self.fm.next_id += 1;
                                    let is_image =
                                        p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                                            matches!(
                                                e.to_ascii_lowercase().as_str(),
                                                "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                                            )
                                        });
                                    let label = crate::composer_extras::attachment_label(p);
                                    self.fm.composer_attachments.push(
                                        crate::composer_extras::ComposerAttachment {
                                            id,
                                            label,
                                            path: p.clone(),
                                            is_image,
                                        },
                                    );
                                    handled_attachment = true;
                                }
                            }
                            gpui::ClipboardEntry::String(_) => {}
                        }
                    }
                    if !handled_attachment {
                        if let Some(text) = item.text() {
                            self.fm.chat_reply_input.replace_text_in_range(None, &text);
                        }
                    }
                }
            } else if !shift && !ctrl && !alt && self.fm.overlay.is_none() && key == "up" {
                let caret = self.fm.chat_reply_input.selection_bytes().end;
                let on_first_line = !self.fm.chat_reply_input.value
                    [..caret.min(self.fm.chat_reply_input.value.len())]
                    .contains('\n');
                if on_first_line {
                    let cur = self.fm.chat_reply_input.value.clone();
                    if let Some(prev) = self.fm.chat_input_history.recall_prev(&cur) {
                        self.fm.chat_reply_input.set_value(prev);
                        cx.notify();
                        return;
                    }
                }
                Self::handle_text_key(
                    &mut self.fm.chat_reply_input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
            } else if !shift && !ctrl && !alt && self.fm.overlay.is_none() && key == "down" {
                let caret = self.fm.chat_reply_input.selection_bytes().end;
                let on_last_line = !self.fm.chat_reply_input.value
                    [caret.min(self.fm.chat_reply_input.value.len())..]
                    .contains('\n');
                if on_last_line && self.fm.chat_input_history.is_recalling() {
                    if let Some(next) = self.fm.chat_input_history.recall_next() {
                        self.fm.chat_reply_input.set_value(next);
                        cx.notify();
                        return;
                    }
                }
                Self::handle_text_key(
                    &mut self.fm.chat_reply_input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
            } else {
                Self::handle_text_key(
                    &mut self.fm.chat_reply_input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
                self.update_mention_overlay(MentionTarget::Chat, cx);
            }
            if self.fm.chat_reply_input.value != prev_value {
                self.fm.slash_menu_selected = 0;
            }
            let cur_trigger = crate::slash_commands::slash_at(
                &self.fm.chat_reply_input.value,
                self.fm.chat_reply_input.selection_bytes().end,
            );
            if self.fm.slash_menu_dismissed_start.is_some()
                && cur_trigger.as_ref().map(|t| t.start) != self.fm.slash_menu_dismissed_start
            {
                self.fm.slash_menu_dismissed_start = None;
            }
            cx.notify();
            return;
        }

        if key == "tab"
            && !shift
            && !ctrl
            && !alt
            && !self.fm.settings_open
            && self.fm.overlay.is_none()
            && !self.session_find.open
            && !self.fm.search_focused
            && !self.fm.path_input_focused
            && !self.fm.right_terminal_focused
            && !self.ops_filter_focused
            && !self.fm.new_chat.focused
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
        {
            let chat_key = self.fm.active_tab().chat_key().to_owned();
            if self.fm.accept_prompt_suggestion(&chat_key) {
                self.focus_handle.focus(window, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }

        if self.fm.active_tab().kind == TabKind::NewChat && self.fm.new_chat.focused {
            if self.fm.new_chat.project_id.is_none() {
                self.fm.new_chat.focused = false;
                self.fm.toast = Some(ToastNotice {
                    message: "请先选择项目后再输入".to_owned(),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
            if key == "tab" && ev.keystroke.modifiers.shift {
                self.fm.new_chat.approval = self.fm.new_chat.approval.next_safe();
                cx.notify();
                return;
            }
            let caret_now = self.fm.new_chat.input.selection_bytes().end;
            let active_slash = crate::slash_commands::active_slash_trigger(
                &self.fm.new_chat.input.value,
                caret_now,
                self.fm.slash_menu_dismissed_start,
            )
            .and_then(|trigger| {
                let items =
                    crate::slash_commands::matching_slash_entries_for_query(&trigger.query, &[]);
                (!items.is_empty()).then_some((trigger, items))
            });
            if let Some((trigger, items)) = active_slash {
                if !shift && !ctrl && !alt && self.fm.overlay.is_none() {
                    if key == "up" {
                        let len = items.len();
                        let cur = self.fm.slash_menu_selected.min(len - 1);
                        self.fm.slash_menu_selected = if cur == 0 { len - 1 } else { cur - 1 };
                        cx.notify();
                        return;
                    }
                    if key == "down" {
                        let len = items.len();
                        let cur = self.fm.slash_menu_selected.min(len - 1);
                        self.fm.slash_menu_selected = (cur + 1) % len;
                        cx.notify();
                        return;
                    }
                    if key == "escape" {
                        self.fm.slash_menu_dismissed_start = Some(trigger.start);
                        self.fm.slash_menu_selected = 0;
                        cx.notify();
                        return;
                    }
                    if key == "tab" || key == "enter" {
                        let idx = self.fm.slash_menu_selected.min(items.len() - 1);
                        let chosen = &items[idx].command;
                        let (next, new_caret) = crate::slash_commands::apply_slash_choice(
                            &self.fm.new_chat.input.value,
                            &trigger,
                            chosen,
                        );
                        self.fm.new_chat.input.set_value(next);
                        self.fm.new_chat.input.set_caret_byte(new_caret, false);
                        self.fm.slash_menu_selected = 0;
                        self.fm.slash_menu_dismissed_start = Some(trigger.start);
                        cx.notify();
                        return;
                    }
                }
            }
            let prev_value = self.fm.new_chat.input.value.clone();
            if key == "enter" && !ev.keystroke.modifiers.alt {
                if enter_sends_message(self.fm.settings.enter_to_send, shift, ctrl, alt) {
                    self.fm.slash_menu_selected = 0;
                    self.fm.slash_menu_dismissed_start = None;
                    self.submit_new_chat_and_dispatch(cx);
                } else {
                    Self::insert_newline_with_list(&mut self.fm.new_chat.input);
                }
            } else {
                Self::handle_text_key(
                    &mut self.fm.new_chat.input,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
                self.update_mention_overlay(MentionTarget::NewChat, cx);
            }
            if self.fm.new_chat.input.value != prev_value {
                self.fm.slash_menu_selected = 0;
            }
            let cur_trigger = crate::slash_commands::slash_at(
                &self.fm.new_chat.input.value,
                self.fm.new_chat.input.selection_bytes().end,
            );
            if self.fm.slash_menu_dismissed_start.is_some()
                && cur_trigger.as_ref().map(|t| t.start) != self.fm.slash_menu_dismissed_start
            {
                self.fm.slash_menu_dismissed_start = None;
            }
            cx.notify();
            return;
        }

        if self.fm.settings_open && self.fm.settings.search_focused {
            if key == "enter" {
                self.fm.settings.search_focused = false;
            } else {
                Self::handle_text_key(
                    &mut self.fm.settings.search,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
            }
            cx.notify();
            return;
        }

        if !self.fm.settings_open
            && self.fm.active_tab().path == "拓展"
            && self.fm.settings.extensions.active_tab
                == crate::extensions_state::ExtensionsSubTab::Connectors
            && self.fm.settings.extensions.connector_search_focused
        {
            if key == "escape" {
                self.fm.settings.extensions.connector_search_focused = false;
                self.fm.settings.extensions.connector_search.clear();
            } else if key == "enter" {
                self.fm.settings.extensions.connector_search_focused = false;
                if self
                    .fm
                    .settings
                    .extensions
                    .connector_search
                    .value
                    .trim()
                    .chars()
                    .count()
                    >= 3
                {
                    self.search_mcp_registry_now(cx);
                    return;
                }
            } else {
                Self::handle_text_key(
                    &mut self.fm.settings.extensions.connector_search,
                    key,
                    shift,
                    ctrl,
                    alt,
                    window,
                    cx,
                );
            }
            cx.notify();
            return;
        }

        if self.fm.search_focused {
            if key == "escape" {
                self.fm.search_focused = false;
                self.fm.search_query.clear();
            } else if key == "enter" {
                self.fm.search_focused = false;
            } else {
                Self::handle_text_key(&mut self.fm.search_query, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.ops_filter_focused {
            if key == "escape" || key == "enter" {
                self.ops_filter_focused = false;
            } else {
                Self::handle_text_key(&mut self.ops_filter, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.path_input_focused {
            if key == "escape" {
                self.fm.path_input_focused = false;
            } else if key == "enter" {
                let target = self.fm.path_input.value.trim().to_owned();
                self.fm.path_input_focused = false;
                if !target.is_empty() {
                    let virtual_place = matches!(
                        target.as_str(),
                        "主页" | "拓展" | "用量" | "此电脑" | "WSL" | "bot"
                    ) || target.contains('/');
                    if virtual_place || PathBuf::from(&target).is_dir() {
                        self.fm.navigate_current(target.clone());
                        self.fm.toast = Some(ToastNotice {
                            message: format!("已前往：{target}"),
                            can_undo: false,
                        });
                    } else {
                        self.fm.toast = Some(ToastNotice {
                            message: format!("目录不存在：{target}"),
                            can_undo: false,
                        });
                    }
                }
            } else {
                Self::handle_text_key(&mut self.fm.path_input, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Files
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.file_path_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_path_focused = false;
                    let cur = tab.browse_path.clone().unwrap_or_default();
                    tab.file_path_input.set_value(cur);
                }
            } else if key == "enter" {
                let target = self
                    .fm
                    .right_panel
                    .active_tab()
                    .map(|tab| tab.file_path_input.value.trim().to_owned())
                    .unwrap_or_default();
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_path_focused = false;
                }
                if target.is_empty() {
                    // 保持当前目录不变
                } else if std::path::Path::new(&target).is_dir() {
                    self.spawn_right_panel_files_refresh(Some(target), cx);
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.list_focused = true;
                    }
                } else {
                    self.fm.toast = Some(ToastNotice {
                        message: format!("目录不存在：{target}"),
                        can_undo: false,
                    });
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.file_path_input, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Files
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.file_search_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                    tab.file_search.clear();
                }
            } else if key == "enter" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                    tab.list_focused = !tab.entries.is_empty();
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.file_search, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.overlay.is_none()
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Files
            && !self.fm.settings_open
            && !self.fm.chat_reply_focused
            && !self.fm.new_chat.focused
            && !self.fm.search_focused
            && !self.fm.path_input_focused
            && !self.fm.right_terminal_focused
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.list_focused)
        {
            if ctrl && !alt && key == "f" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = true;
                    tab.list_focused = false;
                    tab.file_search.select_all();
                }
                cx.notify();
                return;
            }
            if ctrl && !alt && key == "c" {
                let selected = self
                    .fm
                    .right_panel
                    .active_tab()
                    .and_then(|tab| tab.selected_path.clone());
                if let Some(path) = selected {
                    self.copy_path_to_clipboard(path, cx);
                }
                return;
            }
            let entries = self
                .fm
                .right_panel
                .active_tab()
                .map(crate::fm_files::visible_right_panel_entries)
                .unwrap_or_default();
            match key {
                "up" | "down" if !ctrl && !alt && !entries.is_empty() => {
                    let current = self
                        .fm
                        .right_panel
                        .active_tab()
                        .and_then(|tab| tab.selected_path.clone());
                    let cur_idx = current
                        .as_deref()
                        .and_then(|p| entries.iter().position(|e| e.path == p));
                    let next = match (key, cur_idx) {
                        ("down", None) => 0,
                        ("up", None) => entries.len() - 1,
                        ("down", Some(i)) => (i + 1).min(entries.len() - 1),
                        ("up", Some(i)) => i.saturating_sub(1),
                        _ => 0,
                    };
                    let path = entries[next].path.clone();
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.selected_path = Some(path);
                    }
                    cx.notify();
                    return;
                }
                "enter" if !ctrl && !alt => {
                    let selected = self
                        .fm
                        .right_panel
                        .active_tab()
                        .and_then(|tab| tab.selected_path.clone());
                    if let Some(path) = selected {
                        self.open_right_panel_file_preview(path, cx);
                    }
                    return;
                }
                "backspace" if !ctrl && !alt => {
                    self.spawn_right_panel_parent_refresh(cx);
                    return;
                }
                "escape" => {
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.list_focused = false;
                        tab.selected_path = None;
                    }
                    cx.notify();
                    return;
                }
                _ => {}
            }
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Git
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.git_search_focused || tab.git_commit_focused)
        {
            let commit_focused = self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.git_commit_focused);
            if commit_focused {
                if key == "escape" {
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.git_commit_focused = false;
                    }
                } else if key == "enter" && ctrl {
                    self.spawn_git_commit(false, cx);
                } else if key == "enter" {
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.git_commit_input.insert_newline();
                    }
                } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    Self::handle_text_key(
                        &mut tab.git_commit_input,
                        key,
                        shift,
                        ctrl,
                        alt,
                        window,
                        cx,
                    );
                }
            } else if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.git_search_focused = false;
                    tab.git_search.clear();
                }
            } else if key == "enter" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.git_search_focused = false;
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.git_search, key, shift, ctrl, alt, window, cx);
            }
            cx.notify();
            return;
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Web
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.web_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.web_focused = false;
                    tab.web_error = None;
                }
            } else if key == "enter" {
                if let Some(tab_id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
                    self.submit_right_panel_web_url(tab_id, cx);
                }
            } else {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.web_error = None;
                    Self::handle_text_key(&mut tab.web_input, key, shift, ctrl, alt, window, cx);
                }
            }
            cx.notify();
            return;
        }

        // 文件工作区：Enter 打开当前选中项（目录进入，文件快速预览）。
        if key == "enter"
            && self.fm.overlay.is_none()
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_none()
            && !self.fm.settings_open
        {
            if let Some(entry) = self.fm.selected_entry() {
                self.open_entry(entry, cx);
                cx.notify();
                return;
            }
        }

        if self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_search_focused)
        {
            if key == "escape" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.term_search_focused = false;
                    tab.term_search_open = false;
                    tab.term_search.clear();
                    tab.term_search_match_idx = 0;
                }
                self.fm.right_terminal_focused = true;
            } else if key == "enter" {
                if let Some(tab_id) = self.fm.right_panel.active_tab().map(|t| t.id) {
                    self.step_right_terminal_search(tab_id, if shift { -1 } else { 1 }, cx);
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.term_search, key, shift, ctrl, alt, window, cx);
                tab.term_search_match_idx = 0;
            }
            cx.notify();
            return;
        }

        if self.fm.right_terminal_focused
            && self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal
        {
            let is_pty = self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.term_snapshot.is_some());
            let alt_screen = self
                .fm
                .right_panel
                .active_tab()
                .and_then(|tab| tab.term_snapshot.as_ref())
                .is_some_and(|snap| snap.alt_screen);
            if is_pty {
                if ctrl && shift && !alt && key == "c" {
                    self.copy_active_right_terminal_output(cx);
                    return;
                }
                if ctrl && !shift && !alt && key == "c" {
                    if let Some(tab_id) = self.fm.right_panel.active_tab().map(|t| t.id) {
                        if self.copy_right_terminal_selection(tab_id, cx) {
                            return;
                        }
                    }
                }
                if key == "escape" && !shift && !ctrl && !alt {
                    let had_sel = self
                        .fm
                        .right_panel
                        .active_tab_mut()
                        .is_some_and(|tab| tab.term_selection.take().is_some());
                    if had_sel {
                        cx.notify();
                        return;
                    }
                }
                if ctrl && !alt && key == "v" {
                    let tab_id = self.fm.right_panel.active_tab().map(|tab| tab.id);
                    if let Some(tab_id) = tab_id {
                        self.paste_right_terminal_clipboard(tab_id, cx);
                    }
                    return;
                }
                if ctrl && !alt && key == "f" {
                    if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                        tab.term_search_open = true;
                        tab.term_search_focused = true;
                        tab.term_search.select_all();
                    }
                    self.fm.right_terminal_focused = false;
                    cx.notify();
                    return;
                }
                if ctrl && shift && !alt && !alt_screen && matches!(key, "up" | "down") {
                    self.jump_right_terminal_block(if key == "down" { 1 } else { -1 }, cx);
                    return;
                }
                if key == "f8" && !ctrl && !alt {
                    self.jump_right_terminal_failed_block(if shift { -1 } else { 1 }, cx);
                    return;
                }
                if !alt_screen
                    && ctrl
                    && (alt || shift)
                    && matches!(key, "[" | "bracketleft" | "]" | "bracketright")
                {
                    let fold = matches!(key, "[" | "bracketleft");
                    self.fold_right_terminal_output(fold, cx);
                    return;
                }
                if ctrl && !alt && matches!(key, "=" | "+" | "plus") {
                    self.adjust_terminal_font_size(1.0, cx);
                    return;
                }
                if ctrl && !alt && matches!(key, "-" | "minus") {
                    self.adjust_terminal_font_size(-1.0, cx);
                    return;
                }
                if ctrl && !alt && key == "0" {
                    self.adjust_terminal_font_size(0.0, cx);
                    return;
                }
                if key == "enter" && !ctrl && !alt {
                    if self.open_right_terminal_error_location(cx) {
                        return;
                    }
                } else {
                    self.clear_right_terminal_error_nav();
                }
                let (modes_bits, keyboard_flags) = self
                    .fm
                    .right_panel
                    .active_tab()
                    .and_then(|tab| tab.term_snapshot.as_ref())
                    .map(|snap| (snap.modes_bits, snap.keyboard_flags))
                    .unwrap_or((0, 0));
                if let Some(bytes) = crate::right_panel::terminal_pty::encode_terminal_key(
                    key,
                    ev.keystroke.key_char.as_deref(),
                    shift,
                    ctrl,
                    alt,
                    modes_bits,
                    keyboard_flags,
                ) {
                    self.send_right_terminal_bytes(&bytes, cx);
                }
                return;
            }
            if key == "escape" && !shift && !ctrl && !alt {
                self.fm.right_terminal_focused = false;
                cx.notify();
                return;
            }
            if ctrl && !alt && !shift && key == "l" {
                self.clear_active_right_terminal(cx);
                return;
            }
            if ctrl && !alt && !shift && key == "f" {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    tab.term_search_open = true;
                    tab.term_search_focused = true;
                    tab.term_search.select_all();
                }
                self.fm.right_terminal_focused = false;
                cx.notify();
                return;
            }
            if ctrl && !alt && !shift && key == "c" {
                let running = self
                    .fm
                    .right_panel
                    .active_tab()
                    .is_some_and(|tab| tab.term_running);
                if running {
                    self.stop_active_right_terminal(cx);
                    return;
                }
            }
            if key == "enter" {
                self.run_right_terminal_command(cx);
            } else if (key == "up" || key == "down") && !shift && !ctrl && !alt {
                if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                    let len = tab.term_history.len();
                    if len > 0 {
                        let next = match key {
                            "up" => match tab.term_history_idx {
                                None => len - 1,
                                Some(idx) => idx.saturating_sub(1),
                            },
                            _ => match tab.term_history_idx {
                                None => len,
                                Some(idx) => (idx + 1).min(len),
                            },
                        };
                        if next >= len {
                            tab.term_history_idx = None;
                            tab.term_input.clear();
                        } else {
                            tab.term_history_idx = Some(next);
                            tab.term_input.set_value(tab.term_history[next].clone());
                        }
                    }
                    cx.notify();
                }
            } else if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                Self::handle_text_key(&mut tab.term_input, key, shift, ctrl, alt, window, cx);
                cx.notify();
            }
        }
    }
    pub(crate) fn text_menu_action(&mut self, action: TextMenuAction, cx: &mut Context<Self>) {
        if let Some(field) = self.active_text_field_mut() {
            match action {
                TextMenuAction::Cut => {
                    if let Some(text) = field.cut_selection() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                    }
                }
                TextMenuAction::Copy => {
                    if let Some(text) = field.selected_text() {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                    }
                }
                TextMenuAction::Paste => {
                    if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                        field.replace_text_in_range(None, &text);
                    }
                }
                TextMenuAction::SelectAll => field.select_all(),
            }
        }
        self.text_menu = None;
        cx.notify();
    }
}
