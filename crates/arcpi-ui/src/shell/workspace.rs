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
                            outline_scroll: &self.outline_rail.scroll_handle,
                            rail_compact: true,
                            fixed_content_w: None,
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
                                .child({
                                    let max_label = if is_max {
                                        "还原并排"
                                    } else {
                                        "最大化此分栏"
                                    };
                                    icon_button_labeled(
                                        format!("pane-max-{tab_id}"),
                                        LucideIcon::Columns2,
                                        max_label,
                                        IconButtonSize::Small,
                                        is_max,
                                        true,
                                        &palette,
                                    )
                                    .tooltip(move |_w, cx| {
                                        crate::components::tooltip_view(cx, max_label, palette)
                                    })
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.toggle_maximized_pane(tab_id);
                                            cx.notify();
                                        },
                                    ))
                                })
                                .child(
                                    icon_button_labeled(
                                        format!("pane-close-{tab_id}"),
                                        LucideIcon::X,
                                        "移出并排",
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .tooltip(move |_w, cx| {
                                        crate::components::tooltip_view(
                                            cx,
                                            "移出并排（保留会话标签）",
                                            palette,
                                        )
                                    })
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
        let is_usage_page = path == "用量";
        let is_extensions_page = path == "拓展";
        let hide_toolbar = is_usage_page || is_extensions_page || path == "主页";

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
            .when(!hide_toolbar, |el| {
                el.child(self.render_toolbar(path, &prefs, palette, window, is_secondary, cx))
            })
            .child(self.render_pane_canvas(
                id_prefix,
                path,
                entries,
                selected,
                (focused, is_secondary),
                palette,
                window,
                cx,
            ))
            .when(!is_usage_page && !is_extensions_page, |el| {
                el.child(self.render_status_bar(
                    entries.len(),
                    hidden_count,
                    selected_label.as_deref(),
                    dir_state.truncated,
                    search_active,
                    palette,
                    cx,
                ))
            })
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
                    .child(
                        with_tooltip(
                            icon_button(
                                format!("workspace-more-{is_secondary}"),
                                LucideIcon::Ellipsis,
                                IconButtonSize::Medium,
                                matches!(self.fm.overlay, Some(FmOverlay::WorkspaceMenu)),
                                true,
                                &palette,
                            ),
                            "更多操作",
                            &palette,
                        )
                        .on_click(cx.listener(
                            move |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
                                this.fm.focused_secondary = is_secondary;
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::WorkspaceMenu) => {
                                        this.fm.menu_anchor = None;
                                        None
                                    }
                                    _ => {
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        Some(FmOverlay::WorkspaceMenu)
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

    /// 触发当前文件工作区目录与递归搜索的后台加载（以及用量页后台日志扫描）。
    pub(crate) fn ensure_workspace_dir_loaded(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.fm.is_dir_cache_fresh(path) && self.fm.begin_dir_load(path) {
            let path_worker = path.to_owned();
            let path_done = path.to_owned();
            cx.spawn(async move |this, cx| {
                let result = cx
                    .background_executor()
                    .spawn(
                        async move { crate::fm_files::real_entries_for_path_limited(&path_worker) },
                    )
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.fm.finish_dir_load(&path_done, result);
                    cx.notify();
                });
            })
            .detach();
        }
    }

    pub(crate) fn ensure_workspace_data_loaded(&mut self, cx: &mut Context<Self>) {
        if (self.fm.settings_open
            && self.fm.settings.active == crate::fm_state::SettingsCategory::Usage)
            || (!self.fm.settings_open && self.fm.active_tab().path == "用量")
        {
            self.spawn_usage_scan(false, cx);
        }
        if !self.fm.settings_open
            && self.fm.active_tab().path == "拓展"
            && !self.fm.settings.extensions.loaded
        {
            self.refresh_extensions_overview(cx);
        }
        if self.fm.settings_open
            || self.fm.active_tab().kind != TabKind::Workspace
            || self.fm.active_tab().agent.is_some()
        {
            return;
        }
        let mut panes: Vec<(String, Option<String>)> = vec![(
            self.fm.active_tab().path.clone(),
            self.fm.active_tab().selected.clone(),
        )];
        if self.fm.dual_pane_enabled {
            panes.push((
                self.fm.secondary_path.clone(),
                self.fm.secondary_selected.clone(),
            ));
        }
        let paths: Vec<String> = panes.iter().map(|(path, _)| path.clone()).collect();
        for (path, selected) in &panes {
            if matches!(
                path.as_str(),
                "主页" | "拓展" | "用量" | "此电脑" | "WSL" | "bot"
            ) {
                continue;
            }
            self.ensure_workspace_dir_loaded(path, cx);
            if self.fm.prefs_for(path).view == ViewMode::Columns {
                if let Some(child_path) = selected.as_deref().and_then(|name| {
                    self.fm
                        .cached_entries_for_display(path)?
                        .into_iter()
                        .find(|entry| entry.is_dir && entry.name == name)
                        .map(|entry| entry.full_path())
                }) {
                    self.ensure_workspace_dir_loaded(&child_path, cx);
                }
            }
        }
        for path in &paths {
            if matches!(
                path.as_str(),
                "主页" | "拓展" | "用量" | "此电脑" | "WSL" | "bot"
            ) {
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
        if matches!(
            focused_path.as_str(),
            "主页" | "拓展" | "用量" | "此电脑" | "WSL" | "bot"
        ) || !std::path::Path::new(&focused_path).is_dir()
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
}
