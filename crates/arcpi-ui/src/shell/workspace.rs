//! `shell.rs` 拆分模块：workspace（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    fn view_mode_icon(mode: ViewMode) -> LucideIcon {
        match mode {
            ViewMode::Details => LucideIcon::List,
            ViewMode::Compact => LucideIcon::TextAlignJustify,
            ViewMode::Grid => LucideIcon::LayoutGrid,
            ViewMode::Columns => LucideIcon::Columns3,
            ViewMode::Tiles => LucideIcon::LayoutList,
            ViewMode::Architecture => LucideIcon::WorkflowGraph,
        }
    }

    /// 左右 2~4 栏并排分屏舞台（最大化时仅渲染聚焦栏，其余栏保持比例待还原）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_split_stage(
        &self,
        window: &Window,
        palette: FmPalette,
        show_right_panel: bool,
        splitter_w: f32,
        right_panel_w: f32,
        rp_fixed_inner_w: Option<f32>,
        nav_wave_center: f32,
        nav_open_t: f32,
        changes_anim: &[(usize, ChangeAnimState)],
        trace_anim: &[(u64, TraceAnimState)],
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let pane_indices = self.fm.tiled_pane_indices();
        let maximized = self.fm.maximized_pane;
        let visible: Vec<(usize, u64)> = if let Some(max_id) = maximized {
            pane_indices
                .iter()
                .copied()
                .filter(|(_, id)| *id == max_id)
                .collect()
        } else {
            pane_indices
        };
        let container_w = self.chat_area_width(window);
        let right_reserve = if show_right_panel {
            right_panel_w + splitter_w
        } else {
            0.0
        };
        let avail = (container_w - right_reserve - PAPER_GAP).max(240.0);
        let split_gap = 8.0;
        let mut visible = visible;
        let mut narrow_focus_only = false;
        if visible.len() > 1 {
            let needed =
                220.0 * visible.len() as f32 + split_gap * (visible.len().saturating_sub(1)) as f32;
            if avail < needed {
                if let Some(focused) = visible
                    .iter()
                    .copied()
                    .find(|(idx, _)| *idx == self.fm.active_tab_idx)
                {
                    visible = vec![focused];
                } else {
                    visible.truncate(1);
                }
                narrow_focus_only = true;
            }
        }
        let n = visible.len().max(1);
        let usable = (avail - split_gap * (n.saturating_sub(1)) as f32).max(160.0);
        let mut weights: Vec<f32> = visible
            .iter()
            .map(|(_, tab_id)| {
                self.fm
                    .tiled_panes
                    .iter()
                    .position(|id| id == tab_id)
                    .and_then(|idx| self.fm.pane_ratios.get(idx).copied())
                    .unwrap_or(1.0)
            })
            .collect();
        if weights.is_empty() {
            weights.push(1.0);
        }
        let weight_sum: f32 = weights.iter().sum::<f32>().max(0.001);

        let mut row = div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .pr(px(PAPER_GAP))
            .pb(px(PAPER_GAP));

        for (pos, (tab_idx, tab_id)) in visible.into_iter().enumerate() {
            let weight = weights.get(pos).copied().unwrap_or(1.0);
            let pane_w = usable * weight / weight_sum;
            let focused = self.fm.active_tab_idx == tab_idx;
            let is_max = maximized == Some(tab_id);
            let tab = &self.fm.tabs[tab_idx];
            let tab_title = if narrow_focus_only {
                format!("{} · 窗口较窄，仅显示聚焦会话", tab.display_title())
            } else {
                tab.display_title()
            };
            let tab_key = tab.chat_key().to_owned();
            let pane_status = self.fm.chat_threads.get(&tab_key).and_then(|thread| {
                if !thread.pending_approvals.is_empty() {
                    Some(("待审批", palette.danger))
                } else if thread.is_streaming {
                    Some(("运行中", palette.signal()))
                } else if thread.last_error.is_some() {
                    Some(("错误", palette.danger))
                } else {
                    None
                }
            });
            let changes: &[(usize, ChangeAnimState)] = if focused { changes_anim } else { &[] };
            let traces: &[(u64, TraceAnimState)] = if focused { trace_anim } else { &[] };
            let wave = if focused { nav_wave_center } else { 12.0 };
            let open_t = if focused { nav_open_t } else { 0.0 };
            let page: AnyElement = match tab.kind {
                TabKind::NewChat => render_new_chat_page(
                    &self.fm,
                    self.composer_probes.clone(),
                    window,
                    palette,
                    cx,
                )
                .into_any_element(),
                TabKind::Workspace if tab.agent.is_some() => {
                    let pane_scroll = if focused {
                        self.chat_scroll.clone()
                    } else {
                        self.pane_scroll_handles
                            .get(&tab_key)
                            .cloned()
                            .unwrap_or_default()
                    };
                    render_active_chat_page(
                        &self.fm,
                        &tab_key,
                        focused,
                        &pane_scroll,
                        self.composer_probes.clone(),
                        ChatAnimFrame {
                            nav_wave_center: wave,
                            nav_spread_t: open_t,
                            nav_open_t: open_t,
                            outline_glide: (0.0, 0.0, 0.0),
                            rail_compact: true,
                            changes,
                            traces,
                            find: &self.session_find,
                            decision_selections: &self.decision_selections,
                        },
                        window,
                        palette,
                        cx,
                    )
                    .into_any_element()
                }
                _ => div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(palette.text_subtle())
                    .child("该标签页不支持分屏显示")
                    .into_any_element(),
            };
            let header_icon = if tab.is_chat_tab() {
                LucideIcon::MessageSquare
            } else {
                LucideIcon::Folder
            };
            let pane = div()
                .id(SharedString::from(format!("split-pane-{tab_id}")))
                .w(px(pane_w))
                .h_full()
                .flex_none()
                .min_w_0()
                .flex()
                .flex_col()
                .rounded(px(R_PAPER))
                .overflow_hidden()
                .border_1()
                .border_color(if focused {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.fm.focus_pane_tab(tab_id);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .h(px(28.0))
                        .w_full()
                        .flex_none()
                        .px(px(S_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .bg(palette.surface())
                        .border_b_1()
                        .border_color(palette.line())
                        .child(
                            div()
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .gap(px(S_6))
                                .child(icon(header_icon, 12.0, palette.text_subtle()))
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(FS_12))
                                        .text_color(if focused {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .child(tab_title),
                                ),
                        )
                        .when_some(pane_status, |el, (label, color)| {
                            el.child(
                                div()
                                    .flex_none()
                                    .px(px(S_6))
                                    .py(px(1.0))
                                    .rounded(px(R_FULL))
                                    .bg(color.alpha(0.14))
                                    .text_size(px(11.0))
                                    .text_color(color)
                                    .child(label),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_2))
                                .child(
                                    icon_button(
                                        format!("pane-broadcast-{tab_id}"),
                                        LucideIcon::MessageSquare,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.focus_pane_tab(tab_id);
                                            if this.fm.chat_reply_input.value.trim().is_empty() {
                                                this.fm.toast = Some(ToastNotice {
                                                    message: "请先在下方输入要广播的消息"
                                                        .to_owned(),
                                                    can_undo: false,
                                                });
                                            } else {
                                                this.submit_active_chat_reply_with_broadcast(
                                                    true, cx,
                                                );
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        format!("pane-max-{tab_id}"),
                                        LucideIcon::Columns2,
                                        IconButtonSize::Small,
                                        is_max,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.toggle_maximized_pane(tab_id);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    icon_button(
                                        format!("pane-close-{tab_id}"),
                                        LucideIcon::X,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.close_pane_tab(tab_id);
                                            cx.notify();
                                        },
                                    )),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .w_full()
                        .flex()
                        .child(page),
                );
            row = row.child(pane);
            if pos + 1 < n {
                let splitter_idx = pos;
                row = row.child(
                    div()
                        .id(SharedString::from(format!("pane-splitter-{splitter_idx}")))
                        .w(px(split_gap))
                        .h_full()
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_col_resize()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                                let container_w = this.chat_area_width(window);
                                let right_reserve = if this.fm.right_panel.open {
                                    clamp_right_panel_width(
                                        this.fm
                                            .right_panel
                                            .custom_width
                                            .unwrap_or(RIGHT_PANEL_WIDTH),
                                        container_w,
                                    ) + SPLITTER_W
                                } else {
                                    0.0
                                };
                                let stage_w = (container_w - right_reserve - PAPER_GAP).max(240.0);
                                this.pane_drag = Some(PaneDrag {
                                    splitter_idx,
                                    start_x: f32::from(ev.position.x),
                                    start_ratios: this.fm.pane_ratios.clone(),
                                    stage_w,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .w(px(2.0))
                                .h(px(36.0))
                                .rounded_full()
                                .bg(palette.line_strong()),
                        ),
                );
            }
        }
        if show_right_panel {
            row = row
                .child(self.render_right_splitter(splitter_w, right_panel_w, &palette, cx))
                .child(self.render_right_panel(
                    right_panel_w,
                    rp_fixed_inner_w,
                    crate::git_panel_ext::GitPanelView {
                        diff_view: self.git_diff_view.as_ref(),
                        worktrees: &self.git_worktrees,
                    },
                    window,
                    &palette,
                    cx,
                ));
        }
        row.into_any_element()
    }
    /// 右侧工作区纸面区域（标签栏已在主布局中统一置于对话页与设置页上方或标题栏内）。
    pub(crate) fn render_workspace(
        &self,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let query = self.fm.search_query.value.clone();
        let active_path = self.fm.active_tab().path.clone();
        let primary_query = if self.fm.dual_pane_enabled && self.fm.focused_secondary {
            ""
        } else {
            query.as_str()
        };
        let primary_entries = self.fm.visible_entries_for_display(
            &active_path,
            primary_query,
            self.fm.search_include_subfolders,
        );
        let secondary_path = self.fm.secondary_path.clone();
        let secondary_query = if self.fm.dual_pane_enabled && !self.fm.focused_secondary {
            query.as_str()
        } else {
            ""
        };
        let secondary_entries = if self.fm.dual_pane_enabled {
            self.fm.visible_entries_for_display(
                &secondary_path,
                secondary_query,
                self.fm.search_include_subfolders,
            )
        } else {
            Vec::new()
        };
        let _ = window;

        div()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .gap(px(PAPER_GAP))
            .pr(px(PAPER_GAP))
            .pb(px(PAPER_GAP))
            .child(self.render_paper_pane(
                "primary",
                &active_path,
                &primary_entries,
                self.fm.active_tab().selected.as_deref(),
                !self.fm.focused_secondary,
                false,
                palette,
                window,
                cx,
            ))
            .when(self.fm.dual_pane_enabled, |el| {
                el.child(self.render_paper_pane(
                    "secondary",
                    &secondary_path,
                    &secondary_entries,
                    self.fm.secondary_selected.as_deref(),
                    self.fm.focused_secondary,
                    true,
                    palette,
                    window,
                    cx,
                ))
            })
            .when(self.fm.aux_panel == AuxiliaryPanel::Preview, |el| {
                let sel = self.fm.selected_entry();
                el.child(render_preview_panel(sel.as_ref(), &palette))
            })
            .when(self.fm.aux_panel == AuxiliaryPanel::Operations, |el| {
                el.child(self.render_workspace_operations_panel(&palette, cx))
            })
    }

    /// 独立圆角纸面画布（无外框与外阴影，直接与底色区分）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_paper_pane(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let hidden_count = self.fm.hidden_count_for_display(path);
        let dir_state = self.fm.dir_ui_state(path);
        let selected_label = selected
            .and_then(|name| entries.iter().find(|e| e.name == name))
            .map(|e| e.name.clone());
        let search_active = !self.fm.search_query.value.trim().is_empty()
            && (if self.fm.dual_pane_enabled {
                (is_secondary && self.fm.focused_secondary)
                    || (!is_secondary && !self.fm.focused_secondary)
            } else {
                !is_secondary
            });
        let show_active_ring = self.fm.dual_pane_enabled && focused;

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(R_PAPER))
            .bg(palette.surface())
            .border_1()
            .border_color(if show_active_ring {
                palette.signal_line()
            } else {
                palette.line()
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(self.render_toolbar(path, &prefs, palette, window, is_secondary, cx))
            .child(self.render_pane_canvas(
                id_prefix,
                path,
                entries,
                selected,
                focused,
                is_secondary,
                palette,
                cx,
            ))
            .child(self.render_status_bar(
                entries.len(),
                hidden_count,
                selected_label.as_deref(),
                dir_state.truncated,
                search_active,
                palette,
                cx,
            ))
    }

    /// 纸面内工具栏（44px Arke `h_ctx`，含地址栏 + Quiet 操作 + 凹陷轨道分段视图切换器）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_toolbar(
        &self,
        cur_path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        palette: FmPalette,
        window: &Window,
        is_secondary: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumbs = crate::fm_files::path_crumbs(cur_path);
        let hover_bg = palette.wash();
        let path_focused = self.fm.path_input_focused;
        let path_for_edit = cur_path.to_owned();
        let can_back = self.fm.workspace_can_back(is_secondary);
        let can_forward = self.fm.workspace_can_forward(is_secondary);
        self.fm.path_input.prepare_layout(14.0);
        let path_layout_paint = self.fm.path_input.layout_cell();
        let path_empty = self.fm.path_input.value.is_empty();
        let path_edit_inner: AnyElement = if path_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if path_focused {
                row = row.child(blinking_caret("path-empty-caret", 16.0, palette.signal()));
            }
            row.child(self.fm.path_input.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &self.fm.path_input,
                &palette,
                path_focused,
                "path-caret",
                16.0,
                14.0,
                window,
            )
            .into_any_element()
        };
        let address_bar: AnyElement = if path_focused {
            div()
                .id("path-editor")
                .role(gpui::Role::TextInput)
                .aria_label("工作区地址栏")
                .relative()
                .flex_1()
                .min_w_0()
                .h(px(H_CTL))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.signal_line())
                .flex()
                .items_center()
                .text_size(px(FS_14))
                .text_color(if path_empty {
                    palette.text_subtle()
                } else {
                    palette.text()
                })
                .child(
                    canvas(
                        move |bounds, _w, _cx| {
                            let l = f32::from(bounds.origin.x) + 8.0;
                            let t = f32::from(bounds.origin.y);
                            let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                            let h = f32::from(bounds.size.height);
                            let mut info = path_layout_paint.get().unwrap_or_default();
                            info.left = l;
                            info.top = t;
                            info.width = w;
                            info.height = h;
                            path_layout_paint.set(Some(info));
                        },
                        |_bounds, (), _w, _cx| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(div().flex_1().min_w_0().child(path_edit_inner))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.fm.focused_secondary = is_secondary;
                        this.fm.path_input_focused = true;
                        this.fm.search_focused = false;
                        this.fm.chat_reply_focused = false;
                        this.fm.new_chat.focused = false;
                        let byte = this
                            .fm
                            .path_input
                            .byte_at_point(
                                window,
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                            )
                            .unwrap_or(this.fm.path_input.value.len());
                        if ev.click_count >= 3 {
                            this.fm.path_input.select_all();
                        } else if ev.click_count == 2 {
                            this.fm.path_input.select_word_at_byte(byte);
                        } else {
                            this.fm.path_input.set_caret_byte(byte, ev.modifiers.shift);
                        }
                        this.fm.path_input.dragging = true;
                        cx.notify();
                    }),
                )
                .into_any_element()
        } else {
            div()
                .id("path-crumbs")
                .flex_1()
                .min_w_0()
                .h(px(H_CTL))
                .px(px(S_8))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .cursor_text()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.path_input_focused = true;
                    this.fm.path_input.set_value(path_for_edit.clone());
                    this.fm.path_input.focus_end();
                    this.fm.search_focused = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .id("path-crumb-scroll")
                        .flex_1()
                        .min_w_0()
                        .overflow_x_scroll()
                        .flex()
                        .items_center()
                        .gap(px(S_2))
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
                        .children(crumbs.into_iter().enumerate().map(|(i, (target, label))| {
                            div()
                                .id(SharedString::from(format!("{is_secondary}-crumb-{i}")))
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .px(px(S_6))
                                .py(px(S_2))
                                .rounded(px(4.0))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.fm.focused_secondary = is_secondary;
                                    this.fm.navigate_current(target.clone());
                                    cx.notify();
                                }))
                                .child(label)
                                .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
                        })),
                )
                .child(icon(LucideIcon::Pencil, 12.0, palette.text_subtle()))
                .into_any_element()
        };

        let pane_idx = if is_secondary { 1 } else { 0 };
        let narrow_toolbar = self.workspace_pane_widths[pane_idx].get() < 560.0;

        div()
            .h(px(44.0))
            .w_full()
            .px(px(S_12))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .border_b_1()
            .border_color(palette.line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        with_tooltip(
                            button(
                                "path-back",
                                "←",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                &palette,
                            ),
                            "后退",
                            &palette,
                        )
                        .when(!can_back, |el| el.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.focused_secondary = is_secondary;
                            if this.fm.workspace_go_back(is_secondary) {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        with_tooltip(
                            button(
                                "path-forward",
                                "→",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                &palette,
                            ),
                            "前进",
                            &palette,
                        )
                        .when(!can_forward, |el| el.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.focused_secondary = is_secondary;
                            if this.fm.workspace_go_forward(is_secondary) {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        with_tooltip(
                            icon_button(
                                "path-up",
                                LucideIcon::ArrowUp,
                                IconButtonSize::Large,
                                false,
                                true,
                                &palette,
                            ),
                            "返回上级目录",
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.focused_secondary = is_secondary;
                            this.fm.workspace_go_up(is_secondary);
                            cx.notify();
                        })),
                    )
                    .child(address_bar)
                    .child(
                        with_tooltip(
                            icon_button(
                                "path-refresh",
                                LucideIcon::RefreshCw,
                                IconButtonSize::Medium,
                                false,
                                true,
                                &palette,
                            ),
                            "刷新当前目录 (F5)",
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.focused_secondary = is_secondary;
                            this.refresh_workspace_dir(is_secondary, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        with_tooltip(
                            icon_button(
                                "act-paste",
                                LucideIcon::ClipboardPaste,
                                IconButtonSize::Medium,
                                false,
                                true,
                                &palette,
                            ),
                            "只读模式：暂不支持粘贴写入",
                            &palette,
                        )
                        .opacity(0.45),
                    )
                    .child(
                        with_tooltip(
                            icon_button(
                                "act-new-folder",
                                LucideIcon::FolderPlus,
                                IconButtonSize::Medium,
                                false,
                                true,
                                &palette,
                            ),
                            "新建文件夹",
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.focused_secondary = is_secondary;
                            this.fm.create_folder(None);
                            this.refresh_workspace_dir(is_secondary, cx);
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(S_4)).bg(palette.line()))
                    .child(
                        with_tooltip(
                            icon_button(
                                "act-sort",
                                LucideIcon::ArrowUpDown,
                                IconButtonSize::Medium,
                                matches!(self.fm.overlay, Some(FmOverlay::SortMenu)),
                                true,
                                &palette,
                            ),
                            "排序方式",
                            &palette,
                        )
                        .on_click(cx.listener(
                            move |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
                                this.fm.focused_secondary = is_secondary;
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::SortMenu) => {
                                        this.fm.menu_anchor = None;
                                        None
                                    }
                                    _ => {
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        Some(FmOverlay::SortMenu)
                                    }
                                };
                                cx.notify();
                            },
                        )),
                    )
                    .when(!narrow_toolbar, |el| {
                        el.child(
                            segmented_track(&palette)
                                .child(self.view_seg(
                                    "vw-details",
                                    LucideIcon::List,
                                    ViewMode::Details,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                ))
                                .child(self.view_seg(
                                    "vw-compact",
                                    LucideIcon::TextAlignJustify,
                                    ViewMode::Compact,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                ))
                                .child(self.view_seg(
                                    "vw-grid",
                                    LucideIcon::LayoutGrid,
                                    ViewMode::Grid,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                ))
                                .child(self.view_seg(
                                    "vw-columns",
                                    LucideIcon::Columns3,
                                    ViewMode::Columns,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                ))
                                .child(self.view_seg(
                                    "vw-tiles",
                                    LucideIcon::LayoutList,
                                    ViewMode::Tiles,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                ))
                                .child(self.view_seg(
                                    "vw-arch",
                                    LucideIcon::WorkflowGraph,
                                    ViewMode::Architecture,
                                    prefs.view,
                                    palette,
                                    is_secondary,
                                    cx,
                                )),
                        )
                    })
                    .when(narrow_toolbar, |el| {
                        el.child(
                            with_tooltip(
                                icon_button(
                                    format!("vw-current-{is_secondary}"),
                                    Self::view_mode_icon(prefs.view),
                                    IconButtonSize::Medium,
                                    matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                                    true,
                                    &palette,
                                ),
                                "视图与列选项",
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, ev: &gpui::ClickEvent, _, cx| {
                                    let pos = ev.position();
                                    this.fm.focused_secondary = is_secondary;
                                    this.fm.overlay = match this.fm.overlay {
                                        Some(FmOverlay::ViewMenu) => {
                                            this.fm.menu_anchor = None;
                                            None
                                        }
                                        _ => {
                                            this.fm.menu_anchor =
                                                Some((f32::from(pos.x), f32::from(pos.y)));
                                            Some(FmOverlay::ViewMenu)
                                        }
                                    };
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(
                        with_tooltip(
                            icon_button(
                                "vw-more",
                                LucideIcon::ChevronDown,
                                IconButtonSize::Medium,
                                matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                                true,
                                &palette,
                            ),
                            "更多视图选项",
                            &palette,
                        )
                        .on_click(cx.listener(
                            move |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
                                this.fm.focused_secondary = is_secondary;
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::ViewMenu) => {
                                        this.fm.menu_anchor = None;
                                        None
                                    }
                                    _ => {
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        Some(FmOverlay::ViewMenu)
                                    }
                                };
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    pub(crate) fn workspace_file_list_active(&self) -> bool {
        self.fm.active_tab().kind == TabKind::Workspace && self.fm.active_tab().agent.is_none()
    }

    pub(crate) fn fm_width_for(&self, pane: usize) -> f32 {
        self.workspace_pane_widths[pane.min(1)].get()
    }

    /// 工作区行悬停：更新该窗格独立的 Glide 滑块位置。
    pub(crate) fn workspace_row_hover(
        &mut self,
        is_secondary: bool,
        idx: usize,
        hovered: bool,
        cx: &mut Context<Self>,
    ) {
        let pane = if is_secondary { 1 } else { 0 };
        if !hovered {
            self.workspace_glides[pane].clear();
            cx.notify();
            return;
        }
        let row = self.workspace_row_probes[pane]
            .borrow()
            .get(&idx)
            .and_then(|probe| probe.get());
        let root = self.workspace_root_probes[pane].get();
        if let (Some(row), Some(root)) = (row, root) {
            self.workspace_glides[pane].point_at(
                format!("ws-{pane}-{idx}"),
                row[1] - root[1],
                row[3],
            );
            cx.notify();
        }
    }

    /// 键盘移动选中项时将对应条目滚动到可视区域（支持详情/紧凑/网格/平铺/分栏与虚拟列表）。
    pub(crate) fn scroll_workspace_selection_into_view(
        &self,
        is_secondary: bool,
        path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        index: usize,
        total: usize,
    ) {
        let pane = if is_secondary { 1 } else { 0 };
        let handle = if is_secondary {
            &self.workspace_secondary_scroll
        } else {
            &self.workspace_primary_scroll
        };
        let view_h = self.workspace_root_probes[pane]
            .get()
            .map(|rect| rect[3])
            .unwrap_or(600.0);
        let (row_h, row_index) = match prefs.view {
            ViewMode::Details => (crate::theme::H_ROW, index),
            ViewMode::Compact => (crate::theme::H_ROW_COMPACT + S_2, index),
            ViewMode::Columns => (crate::theme::H_ROW, index),
            ViewMode::Grid | ViewMode::Tiles => {
                let width = self.workspace_pane_widths[pane].get();
                let (tile, gap, card_h) = if prefs.view == ViewMode::Grid {
                    (116.0, 8.0, 128.0)
                } else {
                    (232.0, 8.0, 72.0)
                };
                let inner = (width - LIST_INSET * 2.0).max(tile);
                let cols = (((inner + gap) / (tile + gap)).floor() as usize).max(1);
                (card_h + gap, index / cols)
            }
            ViewMode::Architecture => return,
        };
        let total_h = total as f32 * row_h;
        let cur_off = f32::from(handle.offset().y);
        let item_top = row_index as f32 * row_h;
        let item_bottom = item_top + row_h;
        let visible_top = -cur_off;
        let visible_bottom = visible_top + view_h;
        let target_top = if item_top < visible_top + row_h * 0.5 {
            (item_top - row_h * 3.0).max(0.0)
        } else if item_bottom > visible_bottom - row_h * 0.5 {
            (item_bottom - view_h + row_h * 3.0).max(0.0)
        } else {
            visible_top
        };
        let max_scroll = (total_h - view_h).max(0.0);
        let target_top = target_top.clamp(0.0, max_scroll);
        let _ = path;
        handle.set_offset(point(px(0.0), px(-target_top)));
    }

    fn workspace_probe_canvas(root: SidebarRectProbe, width: Rc<Cell<f32>>) -> AnyElement {
        canvas(
            move |bounds, _w, _cx| {
                width.set(f32::from(bounds.size.width));
                root.set(Some([
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                ]));
            },
            |_bounds, (), _w, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    /// 异步刷新指定窗格目录（后台读取，完成后更新缓存并重绘）。
    pub(crate) fn refresh_workspace_dir(&mut self, is_secondary: bool, cx: &mut Context<Self>) {
        let path = if is_secondary {
            self.fm.secondary_path.clone()
        } else {
            self.fm.active_tab().path.clone()
        };
        self.fm.invalidate_dir_cache(Some(path.as_str()));
        self.fm.search_cache.borrow_mut().remove(&path);
        self.architecture_cache.borrow_mut().remove(&path);
        self.fm.toast = Some(ToastNotice {
            message: "正在刷新当前目录…".to_owned(),
            can_undo: false,
        });
        self.ensure_workspace_data_loaded(cx);
        cx.notify();
    }

    /// 触发当前文件工作区目录与递归搜索的后台加载。
    pub(crate) fn ensure_workspace_data_loaded(&mut self, cx: &mut Context<Self>) {
        if self.fm.settings_open
            || self.fm.active_tab().kind != TabKind::Workspace
            || self.fm.active_tab().agent.is_some()
        {
            return;
        }
        let mut paths = vec![self.fm.active_tab().path.clone()];
        if self.fm.dual_pane_enabled {
            paths.push(self.fm.secondary_path.clone());
        }
        for path in &paths {
            if matches!(path.as_str(), "主页" | "此电脑" | "WSL" | "bot") {
                continue;
            }
            if !self.fm.is_dir_cache_fresh(path) && self.fm.begin_dir_load(path) {
                let path_worker = path.clone();
                let path_done = path.clone();
                cx.spawn(async move |this, cx| {
                    let result = cx
                        .background_executor()
                        .spawn(async move {
                            crate::fm_files::real_entries_for_path_limited(&path_worker)
                        })
                        .await;
                    let _ = this.update(cx, |this, cx| {
                        this.fm.finish_dir_load(&path_done, result);
                        cx.notify();
                    });
                })
                .detach();
            }
        }
        for path in &paths {
            if matches!(path.as_str(), "主页" | "此电脑" | "WSL" | "bot") {
                continue;
            }
            if self.fm.prefs_for(path).view != ViewMode::Architecture {
                continue;
            }
            if self.architecture_cache.borrow().contains_key(path) {
                continue;
            }
            if !self.architecture_pending.borrow_mut().insert(path.clone()) {
                continue;
            }
            let path_worker = path.clone();
            let path_done = path.clone();
            cx.spawn(async move |this, cx| {
                let overview = cx
                    .background_executor()
                    .spawn(
                        async move { crate::code_architecture::analyze_architecture(&path_worker) },
                    )
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.architecture_pending.borrow_mut().remove(&path_done);
                    this.architecture_cache
                        .borrow_mut()
                        .insert(path_done.clone(), overview);
                    cx.notify();
                });
            })
            .detach();
        }
        let query = self.fm.search_query.value.trim().to_owned();
        if query.is_empty() || !self.fm.search_include_subfolders {
            return;
        }
        let focused_path = self.fm.focused_workspace_path();
        if matches!(focused_path.as_str(), "主页" | "此电脑" | "WSL" | "bot")
            || !std::path::Path::new(&focused_path).is_dir()
        {
            return;
        }
        let key = FmState::workspace_search_key(
            &focused_path,
            &query,
            self.fm.search_include_subfolders,
            self.fm.search_folders_only,
            self.fm.show_hidden,
        );
        let ready = self
            .fm
            .search_cache
            .borrow()
            .get(&focused_path)
            .is_some_and(|(cached_key, _)| cached_key == &key);
        if ready || !self.fm.begin_workspace_search(&key) {
            return;
        }
        let prefs = self.fm.prefs_for(&focused_path);
        let folders_only = self.fm.search_folders_only;
        let show_hidden = self.fm.show_hidden;
        let path_worker = focused_path.clone();
        let path_done = focused_path;
        let key_done = key;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            let results = cx
                .background_executor()
                .spawn(async move {
                    let mut found = Vec::new();
                    crate::fm_files::recursive_search_entries(
                        std::path::Path::new(&path_worker),
                        &query,
                        show_hidden,
                        folders_only,
                        0,
                        400,
                        &mut found,
                    );
                    FmState::sort_workspace_entries(&mut found, &prefs);
                    found
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.fm
                    .finish_workspace_search(&path_done, &key_done, results);
                cx.notify();
            });
        })
        .detach();
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_pane_canvas(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let pane = if is_secondary { 1 } else { 0 };
        let scroll_handle = if is_secondary {
            self.workspace_secondary_scroll.clone()
        } else {
            self.workspace_primary_scroll.clone()
        };
        {
            let mut paths = self.workspace_scroll_paths.borrow_mut();
            let stored = if is_secondary {
                &mut paths.1
            } else {
                &mut paths.0
            };
            if stored.as_str() != path {
                *stored = path.to_owned();
                scroll_handle.set_offset(point(px(0.0), px(0.0)));
            }
        }
        let glide_frame = self.workspace_glide_frames[pane].get();
        let pane_width_now = self.workspace_pane_widths[pane].get();
        let (glide_left, glide_right) = match prefs.view {
            ViewMode::Details | ViewMode::Grid | ViewMode::Tiles => (LIST_INSET, LIST_INSET),
            ViewMode::Compact => (S_12, S_12),
            ViewMode::Columns => (S_8, (pane_width_now - 260.0 + S_8).max(S_8)),
            ViewMode::Architecture => (S_12, S_12),
        };
        let root_probe = self.workspace_root_probes[pane].clone();
        let width_probe = self.workspace_pane_widths[pane].clone();
        let row_probes: Vec<SidebarRectProbe> = {
            let mut map = self.workspace_row_probes[pane].borrow_mut();
            (0..entries.len())
                .map(|i| map.entry(i).or_default().clone())
                .collect()
        };
        let selected_entry = selected
            .and_then(|name| entries.iter().find(|e| e.name == name))
            .cloned();
        let column_children = if prefs.view == ViewMode::Columns {
            selected_entry
                .as_ref()
                .filter(|entry| entry.is_dir)
                .map(|entry| {
                    crate::fm_files::real_entries_for_path(&entry.full_path()).unwrap_or_default()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_context = cx.entity().clone();
        let entity_sort = cx.entity().clone();
        let entity_nav = cx.entity().clone();
        let entity_hover = cx.entity().clone();
        let entity_resize = cx.entity().clone();

        let on_select = move |name: String, _: &mut Window, cx: &mut gpui::App| {
            entity_sel.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.fm.set_workspace_selected(Some(name));
                this.fm.search_focused = false;
                cx.notify();
            });
        };
        let on_open = move |entry: MockEntry, _: &mut Window, cx: &mut gpui::App| {
            entity_open.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.open_entry(entry, cx);
            });
        };
        let on_sort = move |field: SortField, _: &mut Window, cx: &mut gpui::App| {
            entity_sort.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.toggle_sort(field, cx);
            });
        };
        let on_nav = move |target: String, _: &mut Window, cx: &mut gpui::App| {
            entity_nav.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.fm.navigate_current(target);
                cx.notify();
            });
        };
        let on_context =
            move |entry: MockEntry, x: f32, y: f32, _: &mut Window, cx: &mut gpui::App| {
                entity_context.update(cx, |this, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.set_workspace_selected(Some(entry.name.clone()));
                    this.fm.menu_anchor = Some((x, y));
                    this.fm.overlay = Some(FmOverlay::FileEntryMenu { entry, x, y });
                    cx.notify();
                });
            };
        let on_hover = Rc::new(
            move |idx: usize, hovered: bool, _w: &mut Window, cx: &mut gpui::App| {
                entity_hover.update(cx, |this, cx| {
                    this.workspace_row_hover(is_secondary, idx, hovered, cx);
                });
            },
        );
        let on_column_resize = Rc::new(
            move |field: SortField,
                  start_x: f32,
                  start_w: f32,
                  _w: &mut Window,
                  cx: &mut gpui::App| {
                entity_resize.update(cx, |this, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.column_drag = Some(ColumnDrag {
                        field,
                        start_x,
                        start_w,
                        secondary: is_secondary,
                    });
                    this.fm.search_focused = false;
                    cx.notify();
                });
            },
        );
        let view_height = self.workspace_root_probes[pane]
            .get()
            .map(|rect| rect[3])
            .unwrap_or(600.0);
        let view_ctx = crate::fm_views::WorkspaceViewContext {
            scroll_handle,
            view_height,
            row_probes,
            hover: on_hover,
            column_resize: on_column_resize,
            column_children,
        };

        let is_home = path == "主页";
        let is_this_pc = path == "此电脑";
        let is_wsl = path == "WSL";
        let is_bot = path == "bot";
        let is_place = is_home || is_this_pc || is_wsl || is_bot;
        let dir_state = self.fm.dir_ui_state(path);
        let has_cache = self.fm.cached_entries_for_display(path).is_some();
        let query = self.fm.search_query.value.trim().to_owned();
        let search_active = !query.is_empty()
            && (if self.fm.dual_pane_enabled {
                (is_secondary && self.fm.focused_secondary)
                    || (!is_secondary && !self.fm.focused_secondary)
            } else {
                !is_secondary
            });
        let search_loading = if search_active && self.fm.search_include_subfolders && !is_place {
            let key = FmState::workspace_search_key(
                path,
                &query,
                true,
                self.fm.search_folders_only,
                self.fm.show_hidden,
            );
            let ready = self
                .fm
                .search_cache
                .borrow()
                .get(path)
                .is_some_and(|(cached_key, _)| cached_key == &key);
            !ready
        } else {
            false
        };

        let home_projects: Vec<crate::workspace_places::HomeProject> = if is_home {
            self.fm
                .host_projects
                .iter()
                .filter(|p| !p.archived)
                .map(|p| crate::workspace_places::HomeProject {
                    name: p.name.clone(),
                    path: p.path.clone(),
                    is_wsl: p.host == HostKind::Wsl,
                    pinned: p.pinned_local || p.pinned_global,
                })
                .collect()
        } else {
            Vec::new()
        };
        let recent_sessions: Vec<crate::workspace_places::HomeRecentSession> = if is_home {
            let mut items: Vec<(u64, crate::workspace_places::HomeRecentSession)> = self
                .fm
                .host_projects
                .iter()
                .filter(|p| !p.archived)
                .flat_map(|project| {
                    project
                        .sessions
                        .iter()
                        .filter(|s| !s.archived)
                        .map(move |session| {
                            (
                                session.active_rank,
                                crate::workspace_places::HomeRecentSession {
                                    project_id: project.id,
                                    session_id: session.id,
                                    title: session.title.clone(),
                                    project_name: project.name.clone(),
                                    agent: session.agent.clone(),
                                },
                            )
                        })
                })
                .collect();
            items.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
            items
                .into_iter()
                .take(6)
                .map(|(_, session)| session)
                .collect()
        } else {
            Vec::new()
        };
        let entity_home_session = cx.entity().clone();
        let on_home_session =
            move |project_id: u64, session_id: u64, _w: &mut Window, cx: &mut gpui::App| {
                entity_home_session.update(cx, |this, cx| {
                    let item = crate::sidebar_model::SidebarNavItem::Session {
                        project_id,
                        session_id,
                    };
                    this.activate_sidebar_nav_item(&item, cx);
                });
            };
        let wsl_projects: Vec<crate::workspace_places::HomeProject> = if is_wsl {
            self.fm
                .host_projects
                .iter()
                .filter(|p| !p.archived && p.host == HostKind::Wsl)
                .map(|p| crate::workspace_places::HomeProject {
                    name: p.name.clone(),
                    path: p.path.clone(),
                    is_wsl: true,
                    pinned: p.pinned_local || p.pinned_global,
                })
                .collect()
        } else {
            Vec::new()
        };
        let drives = if is_this_pc {
            crate::workspace_places::local_drives()
        } else {
            Vec::new()
        };
        let profiles = self.fm.profiles.clone();
        let distros = self.fm.wsl_distros.clone();
        let wsl_loading = self.fm.wsl_distros_loading;
        let wsl_error = self.fm.wsl_distros_error.clone();
        let on_nav_home = on_nav.clone();
        let entity_arch_nav = cx.entity().clone();
        let arch_path = path.to_owned();
        let on_arch_nav = move |target: String, _w: &mut Window, cx: &mut gpui::App| {
            entity_arch_nav.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                let _ = &arch_path;
                this.fm.navigate_current(target);
                cx.notify();
            });
        };
        let entity_arch_open = cx.entity().clone();
        let on_arch_open = move |full_path: String, _w: &mut Window, cx: &mut gpui::App| {
            entity_arch_open.update(cx, |this, cx| {
                this.open_right_panel_file_preview(full_path, cx);
            });
        };
        let entity_arch_details = cx.entity().clone();
        let on_arch_details = move |_w: &mut Window, cx: &mut gpui::App| {
            entity_arch_details.update(cx, |this, cx| {
                let path = this.fm.focused_workspace_path();
                this.fm.prefs_mut(&path).view = ViewMode::Details;
                this.fm.toast = Some(ToastNotice {
                    message: "已切换为文件列表视图".to_owned(),
                    can_undo: false,
                });
                cx.notify();
            });
        };
        let arch_overview = self.architecture_cache.borrow().get(path).cloned();

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.fm.dual_pane_enabled && focused, |el| {
                el.bg(palette.active_paper_tint())
            })
            .child(Self::workspace_probe_canvas(root_probe, width_probe))
            .child(crate::glide_fill::render_glide_fill_layer_x(
                glide_frame.0,
                glide_frame.1,
                glide_frame.2,
                glide_left,
                glide_right,
                palette.wash(),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(!is_place && prefs.view == ViewMode::Architecture, |el| {
                if let Some(overview) = arch_overview.clone() {
                    el.child(crate::workspace_architecture::render_architecture_view(
                        id_prefix,
                        &overview,
                        &palette,
                        on_arch_nav.clone(),
                        on_arch_open.clone(),
                        on_arch_details.clone(),
                    ))
                } else {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::WorkflowGraph, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在分析项目架构…"),
                            ),
                    )
                }
            })
            .when(is_home, |el| {
                el.child(crate::workspace_places::render_home_view(
                    id_prefix,
                    &home_projects,
                    &recent_sessions,
                    &profiles,
                    &distros,
                    &palette,
                    on_nav_home.clone(),
                    on_home_session.clone(),
                ))
            })
            .when(is_this_pc, |el| {
                el.child(crate::workspace_places::render_this_pc_view(
                    id_prefix,
                    &drives,
                    &palette,
                    on_nav.clone(),
                ))
            })
            .when(is_wsl, |el| {
                let entity_probe = cx.entity().clone();
                el.child(crate::workspace_places::render_wsl_place_view(
                    id_prefix,
                    &distros,
                    &wsl_projects,
                    wsl_loading,
                    wsl_error.as_deref(),
                    &palette,
                    on_nav.clone(),
                    move |_w, cx| {
                        entity_probe.update(cx, |this, cx| {
                            this.refresh_wsl_distros(cx);
                        });
                    },
                ))
            })
            .when(is_bot, |el| {
                let entity_settings = cx.entity().clone();
                el.child(crate::workspace_places::render_bot_place_view(
                    id_prefix,
                    &profiles,
                    &palette,
                    move |_w, cx| {
                        entity_settings.update(cx, |this, cx| {
                            this.fm.open_settings_page();
                            this.fm.settings.active = crate::fm_state::SettingsCategory::Agents;
                            cx.notify();
                        });
                    },
                ))
            })
            .when(!is_place && dir_state.error.is_some(), |el| {
                let msg = dir_state.error.clone().unwrap_or_default();
                el.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(S_12))
                        .px(px(S_24))
                        .child(icon(LucideIcon::Info, 24.0, palette.text_subtle()))
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("无法读取此目录"),
                        )
                        .child(
                            div()
                                .max_w(px(320.0))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child(msg),
                        )
                        .child(
                            button(
                                format!("{id_prefix}-dir-retry"),
                                "重试",
                                Some(LucideIcon::RefreshCw),
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.focused_secondary = is_secondary;
                                    this.refresh_workspace_dir(is_secondary, cx);
                                },
                            )),
                        ),
                )
            })
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && !has_cache,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::Folder, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在读取目录…"),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && has_cache
                    && entries.is_empty()
                    && search_loading,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::Search, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在搜索子目录…"),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && has_cache
                    && entries.is_empty()
                    && !search_loading,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .px(px(S_24))
                            .child(icon(
                                if search_active {
                                    LucideIcon::Search
                                } else {
                                    LucideIcon::Folder
                                },
                                24.0,
                                palette.text_subtle(),
                            ))
                            .child(
                                div()
                                    .text_size(px(FS_14))
                                    .text_color(palette.text_muted())
                                    .child(if search_active {
                                        format!("没有匹配“{query}”的项目")
                                    } else {
                                        "此目录为空".to_owned()
                                    }),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && dir_state.error.is_none()
                    && has_cache
                    && !entries.is_empty()
                    && prefs.view == ViewMode::Details,
                |el| {
                    el.child(render_details_view(
                        id_prefix,
                        entries,
                        &prefs,
                        selected,
                        focused,
                        &palette,
                        &view_ctx,
                        on_select.clone(),
                        on_open.clone(),
                        on_context.clone(),
                        on_sort,
                    ))
                },
            )
            .when(
                !is_place
                    && dir_state.error.is_none()
                    && has_cache
                    && !entries.is_empty()
                    && prefs.view != ViewMode::Details
                    && prefs.view != ViewMode::Architecture,
                |el| {
                    el.child(render_alt_view(
                        id_prefix, prefs.view, entries, selected, focused, &palette, &view_ctx,
                        on_select, on_open, on_context,
                    ))
                },
            )
    }
}
