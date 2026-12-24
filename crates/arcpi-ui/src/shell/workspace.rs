//! `shell.rs` 拆分模块：workspace（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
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
                .child(render_right_panel(
                    &self.fm,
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
        let entries_primary = self.fm.visible_entries_for(&self.fm.active_tab().path);
        let active_path = self.fm.active_tab().path.clone();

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
                &entries_primary,
                self.fm.active_tab().selected.as_deref(),
                !self.fm.focused_secondary,
                false,
                palette,
                window,
                cx,
            ))
            .when(self.fm.dual_pane_enabled, |el| {
                let sec_entries = self.fm.visible_entries_for(&self.fm.secondary_path);
                el.child(self.render_paper_pane(
                    "secondary",
                    &self.fm.secondary_path,
                    &sec_entries,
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
                el.child(render_operations_panel(&self.fm, &palette))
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
        let hidden_count = self.fm.hidden_count_for(path);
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
            .child(self.render_toolbar(path, &prefs, palette, window, cx))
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
            .child(self.render_status_bar(entries.len(), hidden_count, palette, cx))
    }
    /// 纸面内工具栏（44px Arke `h_ctx`，含地址栏 + Quiet 操作 + 凹陷轨道分段视图切换器）。
    pub(crate) fn render_toolbar(
        &self,
        cur_path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumb = cur_path.trim_end_matches('\\');
        let segments: Vec<String> = crumb
            .split('\\')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        let hover_bg = palette.wash();
        let path_focused = self.fm.path_input_focused;
        let path_for_edit = cur_path.to_owned();
        let can_back = self
            .fm
            .tabs
            .get(self.fm.active_tab_idx)
            .is_some_and(|tab| tab.can_back());
        let can_forward = self
            .fm
            .tabs
            .get(self.fm.active_tab_idx)
            .is_some_and(|tab| tab.can_forward());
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
                    cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                        cx.stop_propagation();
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
                    this.fm.path_input_focused = true;
                    this.fm.path_input.set_value(path_for_edit.clone());
                    this.fm.path_input.focus_end();
                    this.fm.search_focused = false;
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .min_w_0()
                        .items_center()
                        .gap(px(S_2))
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .overflow_hidden()
                        .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
                        .children(segments.iter().enumerate().map(|(i, seg)| {
                            let target = if i == 0 && seg.ends_with(':') {
                                format!("{seg}\\")
                            } else {
                                segments[..=i].join("\\")
                            };
                            div()
                                .id(SharedString::from(format!("crumb-{i}")))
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
                                    this.fm.navigate_current(target.clone());
                                    cx.notify();
                                }))
                                .child(seg.clone())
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
                        button(
                            "path-back",
                            "←",
                            None,
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .when(!can_back, |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.fm.active_tab_mut().go_back() {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        button(
                            "path-forward",
                            "→",
                            None,
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .when(!can_forward, |el| el.opacity(0.4))
                        .on_click(cx.listener(|this, _, _, cx| {
                            if this.fm.active_tab_mut().go_forward() {
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        icon_button(
                            "path-up",
                            LucideIcon::ArrowUp,
                            IconButtonSize::Large,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_up();
                            cx.notify();
                        })),
                    )
                    .child(address_bar)
                    .child(
                        icon_button(
                            "path-refresh",
                            LucideIcon::RefreshCw,
                            IconButtonSize::Medium,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.refresh_active_file_workspace(cx);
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
                        button(
                            "act-paste",
                            "粘贴",
                            Some(LucideIcon::ClipboardPaste),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.record_paste_unavailable();
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "act-new-folder",
                            "新建文件夹",
                            Some(LucideIcon::FolderPlus),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.create_folder(None);
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(S_4)).bg(palette.line()))
                    .child(
                        icon_button(
                            "act-sort",
                            LucideIcon::ArrowUpDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::SortMenu)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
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
                    .child(
                        segmented_track(&palette)
                            .child(self.view_seg(
                                "vw-details",
                                LucideIcon::List,
                                ViewMode::Details,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-compact",
                                LucideIcon::TextAlignJustify,
                                ViewMode::Compact,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-grid",
                                LucideIcon::LayoutGrid,
                                ViewMode::Grid,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-columns",
                                LucideIcon::Columns3,
                                ViewMode::Columns,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-tiles",
                                LucideIcon::LayoutList,
                                ViewMode::Tiles,
                                prefs.view,
                                palette,
                                cx,
                            )),
                    )
                    .child(
                        icon_button(
                            "vw-more",
                            LucideIcon::ChevronDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                let pos = ev.position();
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
        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_context = cx.entity().clone();
        let entity_sort = cx.entity().clone();
        let entity_nav = cx.entity().clone();

        let on_select = move |name: String, _: &mut Window, cx: &mut gpui::App| {
            entity_sel.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                if is_secondary {
                    this.fm.secondary_selected = Some(name);
                } else {
                    this.fm.active_tab_mut().selected = Some(name);
                }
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
                    if is_secondary {
                        this.fm.secondary_selected = Some(entry.name.clone());
                    } else {
                        this.fm.active_tab_mut().selected = Some(entry.name.clone());
                    }
                    this.fm.menu_anchor = Some((x, y));
                    this.fm.overlay = Some(FmOverlay::FileEntryMenu { entry, x, y });
                    cx.notify();
                });
            };

        let is_home = path == "主页" && self.fm.search_query.value.trim().is_empty();

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.fm.dual_pane_enabled && focused, |el| {
                el.bg(palette.active_paper_tint())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(is_home, |el| {
                let home_projects: Vec<(String, String)> = self
                    .fm
                    .host_projects
                    .iter()
                    .filter(|p| !p.archived && p.host == HostKind::ThisPc)
                    .take(6)
                    .map(|p| (p.name.clone(), p.path.clone()))
                    .collect();
                el.child(render_home_view(
                    id_prefix,
                    &home_projects,
                    &palette,
                    on_nav,
                ))
            })
            .when(!is_home && prefs.view == ViewMode::Details, |el| {
                el.child(render_details_view(
                    id_prefix,
                    entries,
                    &prefs,
                    selected,
                    focused,
                    &palette,
                    on_select.clone(),
                    on_open.clone(),
                    on_context.clone(),
                    on_sort,
                ))
            })
            .when(!is_home && prefs.view != ViewMode::Details, |el| {
                el.child(render_alt_view(
                    id_prefix, prefs.view, entries, selected, focused, &palette, on_select,
                    on_open, on_context,
                ))
            })
    }
}
