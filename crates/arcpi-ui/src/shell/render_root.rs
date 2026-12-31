//! `ArcPiShell` 主窗口渲染实现（自 `shell.rs` 纯结构拆分）。

use super::*;

impl crate::outline_rail::OutlineRailHost for ArcPiShell {
    fn outline_state_mut(&mut self) -> &mut crate::outline_rail::OutlineRailState {
        &mut self.outline_rail
    }

    fn on_outline_hover(&mut self, scope: &str, item_idx: Option<usize>, open: bool) {
        self.fm.set_chat_nav_hover(scope, item_idx, open);
    }

    fn on_outline_select(&mut self, scope: &str, item_idx: usize, target_idx: usize) {
        self.fm.select_chat_nav_item(scope, item_idx);
        self.scroll_tab_to_item(scope, target_idx);
    }
}

impl Render for ArcPiShell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.activate_requested {
            self.activate_requested = false;
            window.activate_window();
        }
        if !self.close_hook_registered {
            self.close_hook_registered = true;
            let weak = cx.weak_entity();
            window.on_window_should_close(cx, move |window, cx| {
                let minimize = weak
                    .upgrade()
                    .map(|entity| {
                        let shell = entity.read(cx);
                        shell.fm.settings.keep_running_in_bg && shell.fm.settings.show_tray_icon
                    })
                    .unwrap_or(false);
                if minimize {
                    window.minimize_window();
                    false
                } else {
                    if let Some(entity) = weak.upgrade() {
                        entity.update(cx, |shell, _| shell.persist_ui_state_if_dirty());
                    }
                    true
                }
            });
        }
        if !self.floating_ball_visibility_hook_registered {
            self.floating_ball_visibility_hook_registered = true;
            let weak = cx.weak_entity();
            self._floating_ball_visibility_subscription = Some(window.observe_window_visibility(
                move |visibility, window, cx| {
                    let main_handle = window.window_handle();
                    let display_bounds = window.display(cx).map(|display| display.visible_bounds());
                    let _ = weak.update(cx, |shell, cx| {
                        shell.handle_main_window_visibility(
                            visibility,
                            main_handle,
                            display_bounds,
                            cx,
                        );
                    });
                },
            ));
        }
        self.window_active = window.is_window_active();
        self.sync_platform_settings();
        crate::motion::set_reduce_motion(self.fm.settings.reduce_motion);
        let palette = FmPalette::for_arke_theme(self.theme);
        let desired_kit_mode = if palette.is_dark {
            gpui_component::ThemeMode::Dark
        } else {
            gpui_component::ThemeMode::Light
        };
        if gpui_component::Theme::global(cx).mode != desired_kit_mode {
            gpui_component::Theme::change(desired_kit_mode, Some(window), cx);
        }
        self.sync_quick_preview_editor(window, cx);
        self.sync_usage_breakdown_table(&palette, window, cx);
        let sidebar_glide = self.sidebar_glide.tick(window);
        self.right_panel_glide_frame
            .set(self.right_panel_glide.tick(window));
        for pane in 0..2 {
            self.workspace_glide_frames[pane].set(self.workspace_glides[pane].tick(window));
        }
        self.ensure_workspace_data_loaded(cx);
        let in_chat_view = !self.fm.settings_open
            && (self.fm.active_tab().kind == TabKind::NewChat
                || (self.fm.active_tab().kind == TabKind::Workspace
                    && self.fm.active_tab().agent.is_some()));
        let right_panel_solo =
            in_chat_view && self.fm.right_panel.open && self.fm.right_panel.solo_mode;
        if !in_chat_view || !self.fm.right_panel.open || right_panel_solo {
            self.right_panel_drag = None;
        }
        let container_w = self.chat_area_width(window);
        let is_dragging_rp = self.right_panel_drag.is_some();
        let is_dragging_sb = self.sidebar_drag.is_some();
        let sidebar_w = self.effective_sidebar_w(window);
        let rp_max_w = clamp_right_panel_width(f32::MAX, container_w);
        let right_panel_target = if in_chat_view && self.fm.right_panel.open && !right_panel_solo {
            self.right_panel_target_width(container_w)
        } else {
            0.0
        };
        let active_session_key = self.fm.active_tab().chat_key().to_owned();
        let session_switched = self.last_right_panel_session_key != active_session_key;
        if session_switched {
            self.last_right_panel_session_key = active_session_key;
            self.right_panel_glide.clear();
            self.git_diff_view = None;
            self.git_flat_cache.borrow_mut().take();
            if in_chat_view
                && self.fm.right_panel.open
                && self.fm.right_panel.active_mode() == RightPanelMode::Git
            {
                self.spawn_git_probe_if_needed(cx);
            }
        }
        let right_panel_w = if is_dragging_rp || session_switched {
            self.right_panel_spring.snap_to(right_panel_target);
            right_panel_target
        } else {
            self.right_panel_spring.set_target(right_panel_target);
            self.right_panel_spring.tick(window).min(rp_max_w)
        };
        let show_right_panel = in_chat_view && !right_panel_solo && right_panel_w > 1.0;
        let rp_fixed_inner_w = if !is_dragging_rp && self.right_panel_spring.is_animating() {
            Some(self.right_panel_target_width(container_w))
        } else {
            None
        };
        let chat_fixed_inner_w = crate::active_chat_page::resolve_chat_fixed_content_width(
            container_w,
            self.fm.right_panel.open,
            right_panel_target,
            SPLITTER_W,
            MAIN_MIN_WIDTH,
            is_dragging_rp,
            self.right_panel_spring.is_animating(),
        );
        let splitter_w = if self.fm.right_panel.open {
            SPLITTER_W
        } else {
            SPLITTER_W * (right_panel_w / 32.0).clamp(0.0, 1.0)
        };

        let (nav_wave_center, nav_open_t, changes_anim, trace_anim) = if !self.fm.settings_open
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_some()
        {
            let key = self.fm.active_tab().chat_key().to_owned();
            self.ensure_active_chat_scroll(&key);
            self.reconcile_chat_scroll_anchor(&key);
            let max_y = f32::from(self.chat_scroll.max_offset().y).max(0.0);
            let cur_y = f32::from(self.chat_scroll.offset().y).clamp(-max_y, 0.0);
            if max_y <= 0.0 {
                self.chat_scroll_spring.snap_to(0.0);
                self.chat_scroll_bottom_frames = self.chat_scroll_bottom_frames.saturating_sub(1);
                if self.chat_snap_bottom_frames > 0 {
                    // 尚未完成首次布局时请求下一帧继续瞬移到底部，避免等下次交互才跳
                    self.chat_snap_bottom_frames -= 1;
                    window.request_animation_frame();
                }
            } else if self.chat_snap_bottom_frames > 0 {
                self.chat_snap_bottom_frames -= 1;
                self.chat_scroll_spring.snap_to(-max_y);
                self.chat_scroll.set_offset(point(px(0.0), px(-max_y)));
                if self.chat_snap_bottom_frames > 0 {
                    window.request_animation_frame();
                }
            } else if self.chat_scroll_bottom_frames > 0 {
                self.chat_scroll_bottom_frames -= 1;
                if !self.chat_scroll_spring.is_animating() {
                    self.chat_scroll_spring.snap_to(cur_y);
                }
                self.chat_scroll_spring.set_target(-max_y);
                let next_y = self.chat_scroll_spring.tick(window).clamp(-max_y, 0.0);
                self.chat_scroll.set_offset(point(px(0.0), px(next_y)));
            } else if self.chat_scroll_spring.is_animating() {
                let clamped_target = self.chat_scroll_spring.target.clamp(-max_y, 0.0);
                self.chat_scroll_spring.target = clamped_target;
                let next_y = self.chat_scroll_spring.tick(window).clamp(-max_y, 0.0);
                self.chat_scroll.set_offset(point(px(0.0), px(next_y)));
            } else if self.chat_stick_to_bottom && (max_y + cur_y) > 1.0 {
                self.chat_scroll_spring.snap_to(cur_y);
                self.chat_scroll_spring.set_target(-max_y);
                let next_y = self.chat_scroll_spring.tick(window).clamp(-max_y, 0.0);
                self.chat_scroll.set_offset(point(px(0.0), px(next_y)));
            } else {
                self.chat_scroll_spring.snap_to(cur_y);
            }
            let changes_anim = self.tick_changes_animations(&key, window);
            let trace_anim = self.tick_trace_animations(&key, window);
            let (nav_active_idx, count, nav_hover_tick, _nav_open) = self.fm.chat_nav_metrics(&key);
            let active_tick = nav_active_idx.min(count.saturating_sub(1));
            if let Some(t) = nav_hover_tick {
                let target_wave = t.min(count.saturating_sub(1)) as f32;
                self.nav_wave_spring.set_target(target_wave);
            } else if self.outline_rail.spread.value < 0.02 {
                self.nav_wave_spring.snap_to(active_tick as f32);
            }
            let target_open = if count > 0 && self.outline_rail.card_visible {
                1.0
            } else {
                0.0
            };
            self.nav_open_spring.set_target(target_open);
            self.outline_rail.tick_scroll(window);
            (
                self.nav_wave_spring.tick(window),
                self.nav_open_spring.tick(window),
                changes_anim,
                trace_anim,
            )
        } else {
            (12.0, 0.0, Vec::new(), Vec::new())
        };

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .ui_font()
            .text_size(px(FS_14))
            .bg(palette.frame())
            .text_color(palette.text())
            .when(
                is_dragging_rp
                    || is_dragging_sb
                    || self.pane_drag.is_some()
                    || self.column_drag.is_some(),
                |el| el.cursor_col_resize(),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| {
                if ev.pressed_button == Some(MouseButton::Left) {
                    if let Some(selection) = this.fm.chat_text_selection.as_mut() {
                        if selection.dragging {
                            let byte = selection.byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            );
                            if selection.focus != byte {
                                selection.focus = byte;
                                cx.notify();
                            }
                            return;
                        }
                    }
                    let mut dragged = false;
                    if let Some(field) = this.active_text_field_mut() {
                        if field.dragging {
                            if let Some(byte) = field.byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            ) {
                                field.set_caret_byte(byte, true);
                                dragged = true;
                            }
                        }
                    }
                    if dragged {
                        cx.notify();
                        return;
                    }
                }
                if let Some((start_y, start_h)) = this.fm.composer_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.fm.composer_drag = None;
                        cx.notify();
                        return;
                    }
                    let dy = start_y - f32::from(ev.position.y);
                    this.fm.composer_height =
                        crate::composer_extras::clamp_composer_height(start_h + dy);
                    cx.notify();
                    return;
                }
                if let Some(drag) = this.pane_drag.clone() {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.pane_drag = None;
                        cx.notify();
                        return;
                    }
                    let idx = drag.splitter_idx;
                    if idx + 1 < drag.start_ratios.len() && idx + 1 < this.fm.pane_ratios.len() {
                        let avail = (drag.stage_w
                            - 8.0 * (drag.start_ratios.len().saturating_sub(1)) as f32)
                            .max(100.0);
                        let total_pair = drag.start_ratios[idx] + drag.start_ratios[idx + 1];
                        if !total_pair.is_finite() || total_pair <= 0.01 {
                            return;
                        }
                        let min_ratio = (120.0 / avail).min(total_pair * 0.45).max(0.0);
                        let max_ratio = (total_pair - min_ratio).max(min_ratio);
                        let delta = f32::from(ev.position.x) - drag.start_x;
                        let left =
                            (drag.start_ratios[idx] + delta / avail).clamp(min_ratio, max_ratio);
                        this.fm.pane_ratios[idx] = left;
                        this.fm.pane_ratios[idx + 1] = total_pair - left;
                        cx.notify();
                    }
                    return;
                }
                if let Some((start_x, start_w)) = this.sidebar_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.sidebar_drag = None;
                        cx.notify();
                        return;
                    }
                    let desired = start_w + (f32::from(ev.position.x) - start_x);
                    let vp_w = f32::from(window.viewport_size().width);
                    match resolve_sidebar_drag(desired, vp_w, this.fm.right_panel.open) {
                        SidebarDragResult::Collapsed => {
                            if !this.fm.sidebar_collapsed {
                                this.fm.sidebar_collapsed = true;
                                cx.notify();
                            }
                        }
                        SidebarDragResult::Width(next_w) => {
                            let changed = this.fm.sidebar_collapsed
                                || (this.sidebar_width - next_w).abs() > 0.1;
                            if changed {
                                this.fm.sidebar_collapsed = false;
                                this.sidebar_width = next_w;
                                cx.notify();
                            }
                        }
                    }
                    return;
                }
                if let Some((drag_tab_id, divider_idx)) = this.term_split_drag {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.term_split_drag = None;
                        cx.notify();
                        return;
                    }
                    if let Some([left, top, width, height]) = this.term_split_probe.get() {
                        if let Some(tab) = this
                            .fm
                            .right_panel
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.id == drag_tab_id)
                        {
                            let axis_row = tab.term_split_axis.unwrap_or(true);
                            let total = if axis_row { width } else { height }.max(1.0);
                            let pos = if axis_row {
                                f32::from(ev.position.x) - left
                            } else {
                                f32::from(ev.position.y) - top
                            };
                            let n = tab.term_split_ratios.len();
                            if divider_idx + 1 < n {
                                let sum_all: f32 =
                                    tab.term_split_ratios.iter().sum::<f32>().max(0.001);
                                let pointer_ratio = (pos / total).clamp(0.0, 1.0) * sum_all;
                                let prefix: f32 = tab.term_split_ratios[..divider_idx].iter().sum();
                                let pair = tab.term_split_ratios[divider_idx]
                                    + tab.term_split_ratios[divider_idx + 1];
                                let first =
                                    (pointer_ratio - prefix).clamp(pair * 0.15, pair * 0.85);
                                tab.term_split_ratios[divider_idx] = first;
                                tab.term_split_ratios[divider_idx + 1] = pair - first;
                                cx.notify();
                            }
                        }
                    }
                    return;
                }
                if let Some(drag) = this.column_drag.clone() {
                    if ev.pressed_button != Some(MouseButton::Left) {
                        this.column_drag = None;
                        cx.notify();
                        return;
                    }
                    let delta = f32::from(ev.position.x) - drag.start_x;
                    let path = if drag.secondary {
                        this.fm.secondary_path.clone()
                    } else {
                        this.fm.active_tab().path.clone()
                    };
                    let prefs = this.fm.prefs_mut(&path);
                    match drag.field {
                        SortField::Modified => {
                            prefs.modified_col_w = (drag.start_w + delta).clamp(90.0, 240.0);
                        }
                        SortField::Kind => {
                            prefs.kind_col_w = (drag.start_w + delta).clamp(80.0, 220.0);
                        }
                        SortField::Size => {
                            prefs.size_col_w = (drag.start_w + delta).clamp(64.0, 160.0);
                        }
                        SortField::Name => {}
                    }
                    cx.notify();
                    return;
                }
                let Some((start_x, start_w)) = this.right_panel_drag else {
                    return;
                };
                if ev.pressed_button != Some(MouseButton::Left) || !this.fm.right_panel.open {
                    this.right_panel_drag = None;
                    cx.notify();
                    return;
                }
                let container_w = this.chat_area_width(window);
                let desired = start_w - (f32::from(ev.position.x) - start_x);
                let next_w = clamp_right_panel_width(desired, container_w);
                if this.fm.right_panel.custom_width != Some(next_w) {
                    this.fm.right_panel.custom_width = Some(next_w);
                    this.right_panel_spring.snap_to(next_w);
                    cx.notify();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let cleared_rp = this.right_panel_drag.take().is_some();
                    let cleared_sb = this.sidebar_drag.take().is_some();
                    let cleared_pane = this.pane_drag.take().is_some();
                    let cleared_col = this.column_drag.take().is_some();
                    let cleared_term_split = this.term_split_drag.take().is_some();
                    let cleared_comp = this.fm.composer_drag.take().is_some();
                    let cleared_selection =
                        this.fm
                            .chat_text_selection
                            .as_mut()
                            .is_some_and(|selection| {
                                let was = selection.dragging;
                                selection.dragging = false;
                                was
                            });
                    let cleared_text = if let Some(field) = this.active_text_field_mut() {
                        let was = field.dragging;
                        field.dragging = false;
                        was
                    } else {
                        false
                    };
                    if cleared_rp
                        || cleared_sb
                        || cleared_pane
                        || cleared_col
                        || cleared_term_split
                        || cleared_comp
                        || cleared_selection
                        || cleared_text
                    {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    let cleared_rp = this.right_panel_drag.take().is_some();
                    let cleared_sb = this.sidebar_drag.take().is_some();
                    let cleared_pane = this.pane_drag.take().is_some();
                    let cleared_col = this.column_drag.take().is_some();
                    let cleared_term_split = this.term_split_drag.take().is_some();
                    let cleared_comp = this.fm.composer_drag.take().is_some();
                    let cleared_selection =
                        this.fm
                            .chat_text_selection
                            .as_mut()
                            .is_some_and(|selection| {
                                let was = selection.dragging;
                                selection.dragging = false;
                                was
                            });
                    let cleared_text = if let Some(field) = this.active_text_field_mut() {
                        let was = field.dragging;
                        field.dragging = false;
                        was
                    } else {
                        false
                    };
                    if cleared_rp
                        || cleared_sb
                        || cleared_pane
                        || cleared_col
                        || cleared_term_split
                        || cleared_comp
                        || cleared_selection
                        || cleared_text
                    {
                        cx.notify();
                    }
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    let mut changed = this.text_menu.take().is_some();
                    if this.fm.chat_text_selection.take().is_some() {
                        changed = true;
                    }
                    let modal_overlay = matches!(
                        this.fm.overlay,
                        Some(
                            FmOverlay::CommandPalette { .. }
                                | FmOverlay::AddProjectModal { .. }
                                | FmOverlay::RenameProjectModal { .. }
                                | FmOverlay::RenameSessionModal { .. }
                                | FmOverlay::RenameRightPanelTabModal { .. }
                                | FmOverlay::NewFolderModal { .. }
                                | FmOverlay::ConfirmSessionAction { .. }
                                | FmOverlay::ConfirmGitAction { .. }
                                | FmOverlay::ProfileEditorModal(_)
                                | FmOverlay::McpEditorModal(_)
                                | FmOverlay::McpConnectorInstallModal(_)
                                | FmOverlay::McpImportJsonModal(_)
                                | FmOverlay::NewSkillModal(_)
                        )
                    );
                    if !modal_overlay && this.active_text_field().is_some() {
                        let inside = this
                            .active_text_field()
                            .and_then(|field| field.render_bounds())
                            .is_some_and(|[l, t, w, h]| {
                                let x = f32::from(ev.position.x);
                                let y = f32::from(ev.position.y);
                                x >= l - 4.0 && x <= l + w + 4.0 && y >= t - 4.0 && y <= t + h + 4.0
                            });
                        if !inside {
                            this.fm.chat_reply_focused = false;
                            this.fm.new_chat.focused = false;
                            this.fm.search_focused = false;
                            this.fm.settings.search_focused = false;
                            this.fm.settings.extensions.connector_search_focused = false;
                            this.fm.sidebar_search_focused = false;
                            this.fm.new_chat.project_search_focused = false;
                            this.fm.right_terminal_focused = false;
                            this.fm.path_input_focused = false;
                            if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                tab.file_search_focused = false;
                                tab.file_path_focused = false;
                                tab.list_focused = false;
                                tab.term_search_focused = false;
                                tab.git_search_focused = false;
                                tab.git_commit_focused = false;
                                tab.web_focused = false;
                            }
                            for thread in this.fm.chat_threads.values_mut() {
                                thread.git_search_focused = false;
                            }
                            changed = true;
                        }
                    }
                    if changed {
                        cx.notify();
                    }
                }),
            )
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                if this.fm.settings_open {
                    this.fm.settings.search_focused = true;
                } else if this.fm.active_tab().path == "拓展"
                    && this.fm.settings.extensions.active_tab
                        == crate::extensions_state::ExtensionsSubTab::Connectors
                {
                    this.fm.settings.extensions.connector_search_focused = true;
                } else if this.fm.active_tab().kind == TabKind::Workspace
                    && this.fm.active_tab().agent.is_some()
                {
                    this.session_find.open_bar();
                    this.fm.chat_reply_focused = false;
                    this.fm.search_focused = false;
                } else {
                    this.fm.search_focused = true;
                }
                this.fm.overlay = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| {
                this.fm.show_hidden = !this.fm.show_hidden;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| {
                this.fm.open_new_chat_tab(None);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                this.open_palette(false, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, _, cx| {
                this.open_palette(true, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| {
                let idx = this.fm.active_tab_idx;
                if let Some(tab) = this.fm.tabs.get(idx) {
                    let key = tab.chat_key().to_owned();
                    if let Some(sid) = this.live_sessions.remove(&key) {
                        this.session_to_tab.remove(&sid);
                        if let Err(err) = this.live_store.interrupt(&mut this.core, &sid) {
                            tracing::warn!(
                                error = %err.message,
                                "persist claude interrupt on close failed"
                            );
                        }
                        this.runtime.stop_session(&sid);
                    }
                }
                this.fm.close_tab(idx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UndoActionCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                this.undo_last_persisted();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &QuickPreviewCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    if let Some(entry) = this.fm.selected_entry() {
                        let preview = if entry.is_dir {
                            None
                        } else {
                            crate::fm_state::read_text_preview(&entry.full_path(), 256 * 1024)
                        };
                        this.fm.overlay = Some(FmOverlay::QuickPreview { entry, preview });
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &DeleteSelectedCmd, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    this.fm.delete_selected_to_recycle();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &RefreshFiles, _, cx| {
                if this.active_text_field().is_some() {
                    cx.propagate();
                    return;
                }
                let secondary = this.fm.dual_pane_enabled && this.fm.focused_secondary;
                this.refresh_workspace_dir(secondary, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane1, _, cx| {
                this.focus_split_slot(0, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane2, _, cx| {
                this.focus_split_slot(1, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane3, _, cx| {
                this.focus_split_slot(2, cx);
            }))
            .on_action(cx.listener(|this, _: &FocusPane4, _, cx| {
                this.focus_split_slot(3, cx);
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.fm.overlay = None;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.new_chat.project_search_focused = false;
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.right_terminal_focused = false;
                this.fm.path_input_focused = false;
                if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                    tab.file_search_focused = false;
                    tab.term_search_focused = false;
                }
                this.text_menu = None;
                this.right_panel_drag = None;
                this.sidebar_drag = None;
                this.pane_drag = None;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(window, palette, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .when(self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar_rail(palette, cx))
                    })
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar(sidebar_w, palette, sidebar_glide, cx))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .on_drop(cx.listener(|this, dragged: &DraggedSession, _, cx| {
                                this.drop_session_into_split(dragged.clone(), cx);
                            }))
                            .when(
                                self.fm.settings.tab_strip_place == TabStripPlace::OwnRow,
                                |el| {
                                    el.child(
                                        div()
                                            .pr(px(PAPER_GAP))
                                            .child(self.render_tab_strip(false, palette, cx)),
                                    )
                                },
                            )
                            .when(self.fm.settings_open, |el| {
                                let glide = self.settings_glide.tick(window);
                                el.child(render_settings_page(
                                    &self.fm,
                                    &self.usage_state,
                                    self.theme,
                                    glide,
                                    window,
                                    palette,
                                    cx,
                                ))
                            })
                            .when(right_panel_solo, |el| {
                                el.child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .min_h_0()
                                        .w_full()
                                        .flex()
                                        .pr(px(PAPER_GAP))
                                        .pb(px(PAPER_GAP))
                                        .child(self.render_right_panel(
                                            None,
                                            None,
                                            crate::git_panel_ext::GitPanelView {
                                                diff_view: self.git_diff_view.as_ref(),
                                                diff_state: self.git_diff_state.as_ref(),
                                                worktrees: &self.git_worktrees,
                                                commit_files: &self.git_commit_files_cache,
                                                flat_cache: &self.git_flat_cache,
                                                probing: self.git_probe_in_flight,
                                            },
                                            window,
                                            &palette,
                                            cx,
                                        )),
                                )
                            })
                            .when(
                                !self.fm.settings_open
                                    && !right_panel_solo
                                    && self.fm.is_split_active(),
                                |el| {
                                    el.child(self.render_split_stage(
                                        window,
                                        palette,
                                        show_right_panel,
                                        splitter_w,
                                        right_panel_w,
                                        rp_fixed_inner_w,
                                        nav_wave_center,
                                        nav_open_t,
                                        &changes_anim,
                                        &trace_anim,
                                        cx,
                                    ))
                                },
                            )
                            .when(
                                !self.fm.settings_open
                                    && !right_panel_solo
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind == TabKind::NewChat,
                                |el| {
                                    el.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .w_full()
                                            .flex()
                                            .pr(px(PAPER_GAP))
                                            .pb(px(PAPER_GAP))
                                            .child(render_new_chat_page(
                                                &self.fm,
                                                self.composer_probes.clone(),
                                                window,
                                                palette,
                                                cx,
                                            ))
                                            .when(show_right_panel, |el| {
                                                el.child(self.render_right_splitter(
                                                    splitter_w,
                                                    right_panel_w,
                                                    &palette,
                                                    cx,
                                                ))
                                                .child(self.render_right_panel(
                                                    Some(right_panel_w),
                                                    rp_fixed_inner_w,
                                                    crate::git_panel_ext::GitPanelView {
                                                        diff_view: self.git_diff_view.as_ref(),
                                                        diff_state: self.git_diff_state.as_ref(),
                                                        worktrees: &self.git_worktrees,
                                                        commit_files: &self.git_commit_files_cache,
                                                        flat_cache: &self.git_flat_cache,
                                                        probing: self.git_probe_in_flight,
                                                    },
                                                    window,
                                                    &palette,
                                                    cx,
                                                ))
                                            }),
                                    )
                                },
                            )
                            .when(
                                !self.fm.settings_open
                                    && !right_panel_solo
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind == TabKind::Workspace
                                    && self.fm.active_tab().agent.is_some(),
                                |el| {
                                    el.child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .min_h_0()
                                            .w_full()
                                            .flex()
                                            .pr(px(PAPER_GAP))
                                            .pb(px(PAPER_GAP))
                                            .child(render_active_chat_page(
                                                &self.fm,
                                                self.fm.active_tab().chat_key(),
                                                true,
                                                &self.chat_scroll,
                                                self.composer_probes.clone(),
                                                ChatAnimFrame {
                                                    nav_wave_center,
                                                    nav_spread_t: self
                                                        .outline_rail
                                                        .spread
                                                        .tick(window),
                                                    nav_open_t,
                                                    outline_glide: self
                                                        .outline_rail
                                                        .glide
                                                        .tick(window),
                                                    outline_scroll: &self
                                                        .outline_rail
                                                        .scroll_handle,
                                                    rail_compact: f32::from(
                                                        window.viewport_size().width,
                                                    ) < 980.0
                                                        || show_right_panel,
                                                    fixed_content_w: chat_fixed_inner_w,
                                                    changes: &changes_anim,
                                                    traces: &trace_anim,
                                                    find: &self.session_find,
                                                    decision_selections: &self.decision_selections,
                                                },
                                                window,
                                                palette,
                                                cx,
                                            ))
                                            .when(show_right_panel, |el| {
                                                el.child(self.render_right_splitter(
                                                    splitter_w,
                                                    right_panel_w,
                                                    &palette,
                                                    cx,
                                                ))
                                                .child(self.render_right_panel(
                                                    Some(right_panel_w),
                                                    rp_fixed_inner_w,
                                                    crate::git_panel_ext::GitPanelView {
                                                        diff_view: self.git_diff_view.as_ref(),
                                                        diff_state: self.git_diff_state.as_ref(),
                                                        worktrees: &self.git_worktrees,
                                                        commit_files: &self.git_commit_files_cache,
                                                        flat_cache: &self.git_flat_cache,
                                                        probing: self.git_probe_in_flight,
                                                    },
                                                    window,
                                                    &palette,
                                                    cx,
                                                ))
                                            }),
                                    )
                                },
                            )
                            .when(
                                !self.fm.settings_open
                                    && !self.fm.is_split_active()
                                    && self.fm.active_tab().kind != TabKind::NewChat
                                    && self.fm.active_tab().agent.is_none(),
                                |el| el.child(self.render_workspace(palette, window, cx)),
                            ),
                    ),
            )
            .when_some(self.render_overlay(window, palette, cx), |el, ov| {
                el.child(ov)
            })
            .when_some(
                self.render_slash_menu_overlay(window, &palette, cx),
                |el, slash_menu| el.child(slash_menu),
            )
            .when(self.text_menu.is_some(), |el| {
                el.child(self.render_text_menu(window, &palette, cx))
            })
            .when(self.active_text_field().is_some(), |el| {
                let fh = self.focus_handle.clone();
                let entity = cx.entity().clone();
                let ime_bounds = self.active_ime_bounds();
                el.child(
                    canvas(
                        |_bounds, _w, _cx| {},
                        move |_bounds, (), window, cx| {
                            window.handle_input(
                                &fh,
                                ElementInputHandler::new(ime_bounds, entity.clone()),
                                cx,
                            );
                        },
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size(px(1.0)),
                )
            })
    }
}
