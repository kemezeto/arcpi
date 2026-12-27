use super::*;
use crate::components::menu_row;
use crate::shell::RightTerminalScrollState;
use crate::terminal_text::terminal_display_window;
use crate::text_selection::ChatTextSelection;
use gpui::{HighlightStyle, ScrollHandle, StyledText};

impl ArcPiShell {
    pub(super) fn render_terminal_panel(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let Some(tab) = self.fm.right_panel.active_tab() else {
            return div().into_any_element();
        };
        if !tab.is_terminal_split() {
            return self.render_terminal_active_pane_content(window, palette, cx);
        }
        let tab_id = tab.id;
        let axis_row = tab.term_split_axis.unwrap_or(true);
        let active_id = tab.term_pane_id;
        let order = tab.terminal_pane_ids();
        let ratios = tab.term_split_ratios.clone();
        let probe = self.term_split_probe.clone();
        let mut container = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .w_full()
            .flex()
            .when(axis_row, |el| el.flex_row())
            .when(!axis_row, |el| el.flex_col())
            .overflow_hidden()
            .child(
                canvas(
                    move |bounds, _w, _cx| {
                        probe.set(Some([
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
                .size_full(),
            );
        for (idx, pane_id) in order.iter().enumerate() {
            if idx > 0 {
                let divider_idx = idx - 1;
                container = container.child(
                    div()
                        .id(SharedString::from(format!(
                            "rp-term-split-divider-{tab_id}-{divider_idx}"
                        )))
                        .flex_none()
                        .when(axis_row, |el| el.w(px(4.0)).h_full())
                        .when(!axis_row, |el| el.h(px(4.0)).w_full())
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.term_split_drag = Some((tab_id, divider_idx));
                                cx.notify();
                            }),
                        )
                        .child(
                            div()
                                .when(axis_row, |el| el.w(px(2.0)).h(px(28.0)))
                                .when(!axis_row, |el| el.h(px(2.0)).w(px(28.0)))
                                .rounded_full()
                                .bg(palette.line_strong()),
                        ),
                );
            }
            let is_active = *pane_id == active_id;
            let ratio = ratios.get(idx).copied().unwrap_or(1.0).max(0.1);
            let mut cell = div()
                .flex_grow(ratio)
                .min_w_0()
                .min_h_0()
                .flex()
                .flex_col()
                .overflow_hidden()
                .when(axis_row, |el| el.h_full())
                .when(!axis_row, |el| el.w_full())
                .border_1()
                .border_color(if is_active {
                    palette.signal_line()
                } else {
                    palette.line()
                });
            if is_active {
                cell = cell.child(self.render_terminal_active_pane_content(window, palette, cx));
            } else if let Some(saved) = tab
                .term_extra_panes
                .iter()
                .find(|pane| pane.pane_id == *pane_id)
            {
                cell =
                    cell.child(self.render_inactive_terminal_pane(
                        tab_id, *pane_id, saved, window, palette, cx,
                    ));
            }
            container = container.child(cell);
        }
        container.into_any_element()
    }

    fn render_inactive_terminal_pane(
        &self,
        tab_id: u64,
        pane_id: u64,
        saved: &crate::fm_files::TerminalSavedPane,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let term_id = crate::shell::terminal_runtime_id(tab_id, pane_id);
        let row_cache = self
            .right_terminal_row_caches
            .borrow_mut()
            .entry(term_id)
            .or_insert_with(|| {
                std::rc::Rc::new(std::cell::RefCell::new(
                    crate::right_panel::terminal_canvas::TerminalRowCache::new(),
                ))
            })
            .clone();
        let shell = saved
            .term_shell
            .clone()
            .unwrap_or_else(|| self.fm.settings.terminal_shell.clone());
        let shell_label = crate::right_panel::terminal_pty::terminal_shell_label(&shell);
        let cwd = saved
            .term_cwd
            .clone()
            .or_else(|| self.fm.active_project_path())
            .unwrap_or_default();
        let cwd_label = std::path::Path::new(&cwd)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| cwd.clone());
        let font_size = self.fm.settings.terminal_font_size;
        let body: AnyElement = if let Some(snap) = saved.term_snapshot.as_ref() {
            crate::right_panel::terminal_pty::render_terminal_preview_canvas(
                tab_id,
                pane_id,
                snap,
                &saved.term_images,
                &saved.term_folded_blocks,
                palette,
                font_size,
                self.fm.settings.terminal_ligatures,
                row_cache,
                window,
            )
        } else if let Some(err) = &saved.term_start_error {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .p(px(S_12))
                .text_size(px(FS_12))
                .text_color(palette.danger)
                .child(err.clone())
                .into_any_element()
        } else {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("正在启动终端…")
                .into_any_element()
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.focus_right_terminal_pane(tab_id, pane_id, cx);
                }),
            )
            .child(
                div()
                    .h(px(24.0))
                    .flex_none()
                    .px(px(S_8))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_6))
                    .border_b_1()
                    .border_color(palette.line())
                    .bg(palette.wash())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(FS_11))
                            .text_color(palette.text_muted())
                            .child(format!(
                                "{shell_label} · {}",
                                if cwd_label.is_empty() {
                                    "默认目录".to_owned()
                                } else {
                                    cwd_label
                                }
                            )),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(FS_11))
                            .text_color(palette.text_subtle())
                            .child("点击聚焦"),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    fn render_terminal_active_pane_content(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let fm = &self.fm;
        let Some(tab) = fm.right_panel.active_tab() else {
            return div().into_any_element();
        };
        let tab_id = tab.id;
        let font_size = fm.settings.terminal_font_size;
        if tab.mode == RightPanelMode::Terminal
            && !tab.term_started
            && !tab.term_auto_started
            && tab.term_start_error.is_none()
        {
            cx.defer_in(window, move |this, _, cx| {
                this.ensure_right_terminal_started(tab_id, cx);
            });
        }
        let start_error = tab.term_start_error.clone();
        let started = tab.term_started;
        let output = tab.term_output.clone();
        let input_focused = fm.right_terminal_focused;
        let search_open = tab.term_search_open;
        let search_focused = tab.term_search_focused;
        let search_query = tab.term_search.value.clone();
        let search_case_sensitive = tab.term_search_case_sensitive;
        let search_whole_word = tab.term_search_whole_word;
        let search_regex = tab.term_search_regex;
        let search_invalid = tab.term_search_invalid
            || crate::right_panel::terminal_pty::search_regex_invalid(
                &search_query,
                search_case_sensitive,
                search_regex,
            );

        tab.term_input.prepare_layout(13.0);
        let layout_paint = tab.term_input.layout_cell();
        let input_empty = tab.term_input.value.is_empty();
        let inner: AnyElement = if input_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if input_focused {
                row = row.child(blinking_caret(
                    "rp-term-empty-caret",
                    16.0,
                    palette.signal(),
                ));
            }
            row.child(tab.term_input.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &tab.term_input,
                palette,
                input_focused,
                "rp-term-caret",
                16.0,
                13.0,
                window,
            )
            .into_any_element()
        };

        // 输出搜索栏（按需展开）
        tab.term_search.prepare_layout(13.0);
        let search_layout_paint = tab.term_search.layout_cell();
        let search_empty = tab.term_search.value.is_empty();
        let search_inner: AnyElement = if search_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if search_focused {
                row = row.child(blinking_caret(
                    "rp-term-search-empty-caret",
                    15.0,
                    palette.signal(),
                ));
            }
            row.child(tab.term_search.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &tab.term_search,
                palette,
                search_focused,
                "rp-term-search-caret",
                15.0,
                13.0,
                window,
            )
            .into_any_element()
        };
        let show_search = search_open || !search_query.trim().is_empty();
        let display_source = if search_query.trim().is_empty() {
            tab.term_snapshot
                .as_ref()
                .map(crate::right_panel::terminal_pty::snapshot_plain_text)
                .unwrap_or_else(|| output.clone())
        } else {
            let raw = tab
                .term_snapshot
                .as_ref()
                .map(crate::right_panel::terminal_pty::snapshot_plain_text)
                .unwrap_or_else(|| output.clone());
            filter_terminal_output(&raw, &search_query)
        };
        let (display_output, hidden_lines) = terminal_display_window(&display_source, 1200);
        let pty_snapshot = tab.term_snapshot.clone();
        let pty_mode = pty_snapshot.is_some();
        let visible_matches = pty_snapshot
            .as_ref()
            .map(|snap| {
                crate::right_panel::terminal_pty::find_search_matches(
                    snap,
                    &search_query,
                    search_case_sensitive,
                    search_whole_word,
                    search_regex,
                )
            })
            .unwrap_or_default();
        let pty_matches = if tab.term_search_history.is_some() {
            tab.term_search_matches.len()
        } else {
            visible_matches.len()
        };
        let match_lines = if search_query.trim().is_empty() {
            0
        } else if pty_mode {
            pty_matches
        } else {
            display_source.lines().count()
        };
        let search_match_idx = tab.term_search_match_idx;
        let search_active = if search_query.trim().is_empty() {
            None
        } else if !tab.term_search_matches.is_empty() {
            let current =
                &tab.term_search_matches[search_match_idx % tab.term_search_matches.len()];
            pty_snapshot.as_ref().and_then(|snap| {
                visible_matches.iter().position(|(row, range)| {
                    snap.first_line.saturating_add(*row as u64) == current.line
                        && *range == (current.start..current.end)
                })
            })
        } else if !visible_matches.is_empty() {
            Some(search_match_idx % visible_matches.len())
        } else {
            None
        };
        let term_selection = tab.term_selection;
        let term_ime_preedit = tab.term_ime_preedit.clone();
        let term_id = crate::shell::terminal_runtime_id(tab_id, tab.term_pane_id);
        let active_pane_id = tab.term_pane_id;
        let viewport_probe = self
            .right_terminal_viewports
            .borrow_mut()
            .entry(term_id.clone())
            .or_insert_with(|| std::rc::Rc::new(std::cell::Cell::new((0.0, 0.0))))
            .clone();
        let origin_probe = self
            .right_terminal_origins
            .borrow_mut()
            .entry(term_id.clone())
            .or_insert_with(|| std::rc::Rc::new(std::cell::Cell::new((0.0, 0.0))))
            .clone();
        let cell_probe = self
            .right_terminal_cells
            .borrow_mut()
            .entry(term_id.clone())
            .or_insert_with(|| {
                std::rc::Rc::new(std::cell::Cell::new((
                    crate::right_panel::terminal_pty::CELL_W,
                    crate::right_panel::terminal_pty::terminal_cell_height(font_size),
                )))
            })
            .clone();
        let row_cache = self
            .right_terminal_row_caches
            .borrow_mut()
            .entry(term_id.clone())
            .or_insert_with(|| {
                std::rc::Rc::new(std::cell::RefCell::new(
                    crate::right_panel::terminal_canvas::TerminalRowCache::new(),
                ))
            })
            .clone();

        let scroll_handle = {
            let mut map = self.right_terminal_scrolls.borrow_mut();
            let tab_follow = tab.term_follow;
            let entry = map
                .entry(term_id.clone())
                .or_insert_with(|| RightTerminalScrollState {
                    handle: ScrollHandle::new(),
                    last_len: output.len(),
                    was_bottom: tab_follow,
                });
            entry.handle.clone()
        };
        let show_jump = {
            let mut map = self.right_terminal_scrolls.borrow_mut();
            if let Some(st) = map.get_mut(&term_id) {
                let max_y = f32::from(st.handle.max_offset().y).max(0.0);
                let cur_y = f32::from(st.handle.offset().y).clamp(-max_y, 0.0);
                let at_bottom = max_y <= 1.0 || (max_y + cur_y) <= 8.0;
                let len = output.len();
                let changed = len != st.last_len;
                let mut followed = false;
                if changed && st.was_bottom {
                    st.handle.scroll_to_bottom();
                    followed = true;
                } else if !changed {
                    st.was_bottom = at_bottom;
                }
                st.last_len = len;
                !followed && !at_bottom
            } else {
                false
            }
        };
        let selection_block_id = format!("rp-term-text-{tab_id}");
        let selection_range = fm
            .chat_text_selection
            .as_ref()
            .filter(|selection| selection.block_id == selection_block_id)
            .map(ChatTextSelection::range);
        let text_probe = fm.text_block_probe(&selection_block_id);
        let probe_paint = text_probe.clone();
        let probe_down = text_probe;
        let block_id_down = selection_block_id.clone();
        let block_text_down = display_output.clone();
        let text_element: AnyElement = if display_output.is_empty() {
            div().into_any_element()
        } else if let Some(range) = selection_range {
            let len = display_output.len();
            let start = range.start.min(len);
            let end = range.end.min(len);
            if start < end {
                let highlight = HighlightStyle {
                    background_color: Some(palette.selection().into()),
                    ..Default::default()
                };
                StyledText::new(display_output.clone())
                    .with_highlights(vec![(start..end, highlight)])
                    .into_any_element()
            } else {
                div().child(display_output.clone()).into_any_element()
            }
        } else {
            div().child(display_output.clone()).into_any_element()
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .when(show_search, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px(px(S_8))
                        .py(px(S_6))
                        .border_b_1()
                        .border_color(palette.line())
                        .child(
                            div()
                                .id(SharedString::from(format!("rp-term-search-box-{tab_id}")))
                                .role(gpui::Role::TextInput)
                                .aria_label("筛选终端输出")
                                .relative()
                                .h(px(30.0))
                                .w_full()
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(if search_invalid {
                                    palette.danger
                                } else if search_focused {
                                    palette.signal_line()
                                } else {
                                    palette.line()
                                })
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_13))
                                .text_color(if search_empty {
                                    palette.text_subtle()
                                } else {
                                    palette.text()
                                })
                                .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
                                .child(
                                    canvas(
                                        move |bounds, _w, _cx| {
                                            let l = f32::from(bounds.origin.x) + 8.0;
                                            let t = f32::from(bounds.origin.y);
                                            let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                                            let h = f32::from(bounds.size.height);
                                            let mut info =
                                                search_layout_paint.get().unwrap_or_default();
                                            info.left = l;
                                            info.top = t;
                                            info.width = w;
                                            info.height = h;
                                            search_layout_paint.set(Some(info));
                                        },
                                        |_bounds, (), _w, _cx| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                                )
                                .child(div().flex_1().min_w_0().child(search_inner))
                                .when(pty_mode, |el| {
                                    el.child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-term-search-case-{tab_id}"
                                            )))
                                            .flex_none()
                                            .h(px(18.0))
                                            .px(px(S_4))
                                            .rounded(px(R_4))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(FS_11))
                                            .text_color(if search_case_sensitive {
                                                palette.text()
                                            } else {
                                                palette.text_subtle()
                                            })
                                            .bg(if search_case_sensitive {
                                                palette.wash_strong()
                                            } else {
                                                palette.clear().into()
                                            })
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .child("Aa")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.term_search_case_sensitive =
                                                        !search_case_sensitive;
                                                    tab.term_history_key.clear();
                                                    tab.term_search_history = None;
                                                    tab.term_search_matches.clear();
                                                    tab.term_search_match_idx = 0;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-term-search-word-{tab_id}"
                                            )))
                                            .flex_none()
                                            .h(px(18.0))
                                            .px(px(S_4))
                                            .rounded(px(R_4))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(FS_11))
                                            .text_color(if search_whole_word {
                                                palette.text()
                                            } else {
                                                palette.text_subtle()
                                            })
                                            .bg(if search_whole_word {
                                                palette.wash_strong()
                                            } else {
                                                palette.clear().into()
                                            })
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .child("W")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.term_search_whole_word =
                                                        !search_whole_word;
                                                    tab.term_history_key.clear();
                                                    tab.term_search_history = None;
                                                    tab.term_search_matches.clear();
                                                    tab.term_search_match_idx = 0;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-term-search-regex-{tab_id}"
                                            )))
                                            .flex_none()
                                            .h(px(18.0))
                                            .px(px(S_4))
                                            .rounded(px(R_4))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .text_size(px(FS_11))
                                            .text_color(if search_regex {
                                                palette.text()
                                            } else {
                                                palette.text_subtle()
                                            })
                                            .bg(if search_regex {
                                                palette.wash_strong()
                                            } else {
                                                palette.clear().into()
                                            })
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .child(".*")
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.term_search_regex = !search_regex;
                                                    tab.term_history_key.clear();
                                                    tab.term_search_history = None;
                                                    tab.term_search_matches.clear();
                                                    tab.term_search_match_idx = 0;
                                                }
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(!search_empty, |el| {
                                    let count_label = if search_invalid {
                                        "正则无效".to_owned()
                                    } else if pty_mode {
                                        if match_lines == 0 {
                                            "0/0".to_owned()
                                        } else {
                                            format!(
                                                "{}/{}",
                                                (search_match_idx % match_lines) + 1,
                                                match_lines
                                            )
                                        }
                                    } else {
                                        format!("{match_lines} 行")
                                    };
                                    el.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(FS_11))
                                            .text_color(if search_invalid {
                                                palette.danger
                                            } else {
                                                palette.text_subtle()
                                            })
                                            .child(count_label),
                                    )
                                    .when(pty_mode && match_lines > 0 && !search_invalid, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "rp-term-search-prev-{tab_id}"
                                                )))
                                                .size(px(18.0))
                                                .rounded(px(R_4))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.step_right_terminal_search(
                                                        tab_id, -1, cx,
                                                    );
                                                }))
                                                .child(icon(
                                                    LucideIcon::ChevronUp,
                                                    11.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "rp-term-search-next-{tab_id}"
                                                )))
                                                .size(px(18.0))
                                                .rounded(px(R_4))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .cursor_pointer()
                                                .hover(|s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.step_right_terminal_search(
                                                        tab_id, 1, cx,
                                                    );
                                                }))
                                                .child(icon(
                                                    LucideIcon::ChevronDown,
                                                    11.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                    })
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-term-search-clear-{tab_id}"
                                            )))
                                            .size(px(18.0))
                                            .rounded(px(R_4))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.term_search.clear();
                                                    tab.term_search_focused = true;
                                                }
                                                cx.notify();
                                            }))
                                            .child(icon(
                                                LucideIcon::X,
                                                11.0,
                                                palette.text_subtle(),
                                            )),
                                    )
                                })
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(
                                        move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.fm.right_terminal_focused = false;
                                            this.fm.chat_reply_focused = false;
                                            this.fm.new_chat.focused = false;
                                            this.fm.search_focused = false;
                                            this.fm.settings.search_focused = false;
                                            this.fm.overlay = None;
                                            this.text_menu = None;
                                            this.fm.chat_text_selection = None;
                                            if let Some(tab) = this
                                                .fm
                                                .right_panel
                                                .tabs
                                                .iter_mut()
                                                .find(|tab| tab.id == tab_id)
                                            {
                                                tab.term_search_open = true;
                                                tab.term_search_focused = true;
                                                let byte = tab
                                                    .term_search
                                                    .byte_at_point(
                                                        window,
                                                        f32::from(ev.position.x),
                                                        f32::from(ev.position.y),
                                                    )
                                                    .unwrap_or(tab.term_search.value.len());
                                                if ev.click_count >= 3 {
                                                    tab.term_search.select_all();
                                                } else if ev.click_count == 2 {
                                                    tab.term_search.select_word_at_byte(byte);
                                                } else {
                                                    tab.term_search
                                                        .set_caret_byte(byte, ev.modifiers.shift);
                                                }
                                                tab.term_search.dragging = true;
                                            }
                                            cx.notify();
                                        },
                                    ),
                                )
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(tab) = this
                                            .fm
                                            .right_panel
                                            .tabs
                                            .iter_mut()
                                            .find(|tab| tab.id == tab_id)
                                        {
                                            tab.term_search_focused = true;
                                        }
                                        this.fm.right_terminal_focused = false;
                                        this.fm.overlay = None;
                                        this.text_menu = Some((
                                            f32::from(ev.position.x),
                                            f32::from(ev.position.y),
                                        ));
                                        cx.notify();
                                    }),
                                ),
                        ),
                )
            })
            .when_some(pty_snapshot.as_ref(), |el, snap| {
                el.child(crate::right_panel::terminal_pty::render_pty_terminal_canvas(
                    crate::right_panel::terminal_pty::PtyCanvasProps {
                        tab_id,
                        snap,
                        focused: input_focused,
                        selection: term_selection,
                        search_query: &search_query,
                        search_case_sensitive,
                        search_whole_word,
                        search_regex,
                        search_active,
                        ime_preedit: &term_ime_preedit,
                        font_size,
                        cursor_blink_on: self.terminal_blink_on,
                        folded_blocks: &tab.term_folded_blocks,
                        images: &tab.term_images,
                        viewport_probe: viewport_probe.clone(),
                        origin_probe: origin_probe.clone(),
                        cell_probe: cell_probe.clone(),
                        row_cache: row_cache.clone(),
                        palette,
                        ligatures: fm.settings.terminal_ligatures,
                        hover_link: tab.term_hover_link.as_ref(),
                    },
                    window,
                    cx,
                ))
            })
            .when(!pty_mode && start_error.is_none() && !started, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("正在启动终端…"),
                )
            })
            .when_some(start_error.clone(), |el, message| {
                el.child(render_terminal_start_error(
                    tab_id, &message, palette, cx,
                ))
            })
            .when(!pty_mode && start_error.is_none() && started, |el| {
                el.child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-term-output-{tab_id}")))
                            .size_full()
                            .overflow_y_scroll()
                            .track_scroll(&scroll_handle)
                            .p(px(S_8))
                            .mono_font()
                            .text_size(px(FS_12))
                            .line_height(px(18.0))
                            .text_color(palette.text())
                            .when(hidden_lines > 0, |el| {
                                el.child(
                                    div()
                                        .mb(px(S_4))
                                        .px(px(S_6))
                                        .py(px(S_2))
                                        .rounded(px(R_4))
                                        .bg(palette.wash())
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child(format!(
                                            "已折叠更早的 {hidden_lines} 行输出（复制仍为完整内容）"
                                        )),
                                )
                            })
                            .when(display_output.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_start()
                                        .gap(px(S_8))
                                        .child(div().text_color(palette.text_subtle()).child(
                                            "终端已启动。可在此输入逐行命令，或点击右上角终端按钮使用交互式 PTY。",
                                        )),
                                )
                            })
                            .when(!display_output.is_empty(), |el| {
                                el.child(
                                    div()
                                        .relative()
                                        .w_full()
                                        .child(
                                            canvas(
                                                move |bounds, _w, _cx| {
                                                    probe_paint.set(Some([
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
                                            .size_full(),
                                        )
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(
                                                move |this,
                                                      ev: &gpui::MouseDownEvent,
                                                      window,
                                                      cx| {
                                                    let Some(rect) = probe_down.get() else {
                                                        return;
                                                    };
                                                    let mut selection = ChatTextSelection {
                                                        block_id: block_id_down.clone(),
                                                        text: block_text_down.clone(),
                                                        anchor: 0,
                                                        focus: 0,
                                                        dragging: true,
                                                        rect,
                                                        font_size: FS_12,
                                                        line_height: 18.0,
                                                        mono_font: true,
                                                    };
                                                    let byte = selection.byte_at_point(
                                                        window,
                                                        f32::from(ev.position.x),
                                                        f32::from(ev.position.y),
                                                    );
                                                    selection.anchor = byte;
                                                    selection.focus = byte;
                                                    this.fm.chat_text_selection = Some(selection);
                                                    this.fm.right_terminal_focused = false;
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                },
                                            ),
                                        )
                                        .child(text_element),
                                )
                            }),
                    )
                    .when(show_jump, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("rp-term-jump-{tab_id}")))
                                .absolute()
                                .right(px(S_12))
                                .bottom(px(S_12))
                                .px(px(S_8))
                                .py(px(S_4))
                                .rounded(px(R_8))
                                .bg(palette.overlay())
                                .border_1()
                                .border_color(palette.line())
                                .shadow(palette.elev_float())
                                .text_size(px(FS_11))
                                .text_color(palette.text())
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash_strong()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(tab) = this
                                        .fm
                                        .right_panel
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == tab_id)
                                    {
                                        tab.term_follow = true;
                                    }
                                    if let Some(st) =
                                        this.right_terminal_scrolls.borrow_mut().get_mut(&crate::shell::terminal_runtime_id(tab_id, active_pane_id))
                                    {
                                        st.was_bottom = true;
                                        st.handle.scroll_to_bottom();
                                    }
                                    cx.notify();
                                }))
                                .child("回到底部"),
                        )
                    }),
                )
            })
            .when(!pty_mode && start_error.is_none() && started, |el| {
                el.child(
                div()
                    .flex_none()
                    .w_full()
                    .p(px(S_8))
                    .border_t_1()
                    .border_color(palette.line())
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-term-input-{tab_id}")))
                            .role(gpui::Role::TextInput)
                            .aria_label("终端输入框")
                            .relative()
                            .h(px(34.0))
                            .w_full()
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .border_1()
                            .border_color(if input_focused {
                                palette.signal_line()
                            } else {
                                palette.line()
                            })
                            .flex()
                            .items_center()
                            .text_size(px(FS_13))
                            .text_color(if input_empty {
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
                                        let mut info = layout_paint.get().unwrap_or_default();
                                        info.left = l;
                                        info.top = t;
                                        info.width = w;
                                        info.height = h;
                                        layout_paint.set(Some(info));
                                    },
                                    |_bounds, (), _w, _cx| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .child(inner)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.fm.right_terminal_focused = true;
                                    this.fm.chat_reply_focused = false;
                                    this.fm.new_chat.focused = false;
                                    this.fm.search_focused = false;
                                    this.fm.settings.search_focused = false;
                                    this.fm.new_chat.project_search_focused = false;
                                    this.fm.overlay = None;
                                    this.text_menu = None;
                                    if let Some(tab) = this
                                        .fm
                                        .right_panel
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == tab_id)
                                    {
                                        tab.term_search_focused = false;
                                        tab.list_focused = false;
                                        let byte = tab
                                            .term_input
                                            .byte_at_point(
                                                window,
                                                f32::from(ev.position.x),
                                                f32::from(ev.position.y),
                                            )
                                            .unwrap_or(tab.term_input.value.len());
                                        if ev.click_count >= 3 {
                                            tab.term_input.select_all();
                                        } else if ev.click_count == 2 {
                                            tab.term_input.select_word_at_byte(byte);
                                        } else {
                                            tab.term_input.set_caret_byte(byte, ev.modifiers.shift);
                                        }
                                        tab.term_input.dragging = true;
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    this.fm.right_terminal_focused = true;
                                    if let Some(tab) = this
                                        .fm
                                        .right_panel
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == tab_id)
                                    {
                                        tab.term_search_focused = false;
                                    }
                                    this.fm.chat_reply_focused = false;
                                    this.fm.new_chat.focused = false;
                                    this.fm.overlay = None;
                                    this.text_menu =
                                        Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                    cx.notify();
                                }),
                            ),
                    ),
                )
            })
            .when_some(tab.term_paste_confirm.clone(), |el, pending| {
                let lines = pending.lines().count();
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px(px(S_8))
                        .py(px(S_6))
                        .border_t_1()
                        .border_color(palette.line())
                        .bg(palette.signal_wash())
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text())
                                .child(format!(
                                    "将粘贴 {lines} 行文本到终端（程序未开启括号粘贴，确认继续？）"
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .gap(px(S_4))
                                .child(
                                    button(
                                        format!("rp-term-paste-cancel-{tab_id}"),
                                        "取消",
                                        None,
                                        ButtonVariant::Quiet,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.cancel_terminal_paste(cx);
                                    })),
                                )
                                .child(
                                    button(
                                        format!("rp-term-paste-confirm-{tab_id}"),
                                        "粘贴",
                                        None,
                                        ButtonVariant::Primary,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_terminal_paste(cx);
                                    })),
                                ),
                        ),
                )
            })
            .child(render_terminal_status_bar(tab, fm, palette, cx))
            .into_any_element()
    }
}

/// 终端底部 22px 状态条：Shell 徽章、工作目录、网格尺寸、字号与运行状态。
fn render_terminal_status_bar(
    tab: &crate::fm_files::RightPanelTab,
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let shell = tab
        .term_shell
        .clone()
        .unwrap_or_else(|| fm.settings.terminal_shell.clone());
    let shell_label = crate::right_panel::terminal_pty::terminal_shell_label(&shell);
    let cwd = tab
        .term_cwd
        .clone()
        .or_else(|| fm.active_project_path())
        .unwrap_or_default();
    let cwd_label = std::path::Path::new(&cwd)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| cwd.clone());
    let (cols, rows) = tab
        .term_snapshot
        .as_ref()
        .map(|snap| (snap.cols, snap.rows))
        .unwrap_or(tab.term_viewport_cells);
    let font_size = fm.settings.terminal_font_size;
    let tab_id = tab.id;
    let running = tab.term_running;
    let status_text = if running {
        "运行中".to_owned()
    } else if let Some(code) = tab.term_exit_code {
        format!("已退出 ({code})")
    } else if tab.term_start_error.is_some() {
        "启动失败".to_owned()
    } else if tab.term_started {
        "已停止".to_owned()
    } else {
        "启动中".to_owned()
    };
    let program_status = tab
        .term_snapshot
        .as_ref()
        .and_then(|snap| snap.program_status.as_ref())
        .and_then(|status| {
            if status.state == arcpi_contract::TerminalStatusState::Idle {
                return None;
            }
            let mut label = status.state.as_str().to_owned();
            if let Some(progress) = status.progress {
                label = format!("{label} {progress}%");
            }
            let color = match status.state {
                arcpi_contract::TerminalStatusState::Error => palette.danger,
                arcpi_contract::TerminalStatusState::Blocked => palette.warning,
                _ => palette.signal(),
            };
            Some((label, color))
        });

    div()
        .flex_none()
        .h(px(22.0))
        .w_full()
        .px(px(S_8))
        .border_t_1()
        .border_color(palette.line())
        .bg(palette.wash())
        .flex()
        .items_center()
        .gap(px(S_8))
        .text_size(px(FS_11))
        .text_color(palette.text_subtle())
        .child(
            div()
                .id(SharedString::from(format!("rp-term-shell-badge-{tab_id}")))
                .flex_none()
                .px(px(S_6))
                .py(px(1.0))
                .rounded(px(R_4))
                .bg(palette.wash_strong())
                .text_color(palette.text())
                .cursor_pointer()
                .hover(|style| style.bg(palette.line()))
                .child(shell_label)
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if this.fm.wsl_distros.is_empty()
                        && !this.fm.wsl_distros_loading
                        && this.fm.wsl_distros_error.is_none()
                    {
                        this.refresh_wsl_distros(cx);
                    }
                    this.ensure_runtime_poller(cx);
                    let pos = ev.position();
                    this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                    this.fm.overlay = Some(FmOverlay::RightPanelTerminalShellMenu { tab_id });
                    cx.notify();
                })),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .child(if cwd_label.is_empty() {
                    "默认目录".to_owned()
                } else {
                    cwd_label
                }),
        )
        .when_some(program_status, |el, (label, color)| {
            el.child(div().flex_none().text_color(color).child(label))
        })
        .child(format!("{cols}×{rows}"))
        .when((font_size - 13.0).abs() > f32::EPSILON, |el| {
            el.child(format!("{font_size:.0}px"))
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .child(div().size(px(6.0)).rounded_full().bg(if running {
                    palette.signal()
                } else {
                    palette.text_subtle()
                }))
                .child(status_text),
        )
        .child(
            div()
                .id(SharedString::from(format!("rp-term-external-{tab_id}")))
                .flex_none()
                .px(px(S_4))
                .rounded(px(R_4))
                .cursor_pointer()
                .hover(|style| style.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.open_active_right_terminal_external(cx);
                }))
                .child("外部"),
        )
        .child(
            div()
                .id(SharedString::from(format!("rp-term-more-{tab_id}")))
                .flex_none()
                .size(px(16.0))
                .rounded(px(R_4))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|style| style.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    let pos = ev.position();
                    this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                    this.fm.overlay = Some(FmOverlay::RightPanelTerminalMenu { tab_id });
                    cx.notify();
                }))
                .child(icon(LucideIcon::Ellipsis, 12.0, palette.text_subtle())),
        )
        .into_any_element()
}

/// 终端启动失败卡片：展示原因并允许重试（不自动循环拉起）。
fn render_terminal_start_error(
    tab_id: u64,
    message: &str,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .p(px(S_16))
        .child(
            div()
                .max_w(px(420.0))
                .rounded(px(R_8))
                .border_1()
                .border_color(palette.line())
                .bg(palette.wash())
                .p(px(S_16))
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .text_size(px(FS_13))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("终端启动失败"),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(message.to_owned()),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child("可在终端菜单切换 Shell，或确认 pwsh / WSL 发行版已安装后重试。"),
                )
                .child(
                    button(
                        format!("rp-term-retry-{tab_id}"),
                        "重试",
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Primary,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.right_terminal_focused = true;
                        if let Some(tab) = this
                            .fm
                            .right_panel
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.id == tab_id)
                        {
                            tab.term_start_error = None;
                            tab.term_auto_started = false;
                            tab.term_started = false;
                            tab.term_running = false;
                        }
                        this.ensure_right_terminal_started(tab_id, cx);
                    })),
                ),
        )
        .into_any_element()
}

/// 终端 Shell 选择菜单：跟随全局设置 / cmd / PowerShell / pwsh / WSL 发行版。
pub fn render_terminal_shell_menu(
    fm: &FmState,
    tab_id: u64,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(tab) = fm.right_panel.tabs.iter().find(|tab| tab.id == tab_id) else {
        return div().into_any_element();
    };
    let current = tab.term_shell.clone();
    let global_label =
        crate::right_panel::terminal_pty::terminal_shell_label(&fm.settings.terminal_shell);
    let mut options: Vec<(Option<String>, String)> = vec![
        (None, format!("跟随全局设置（{global_label}）")),
        (
            Some("powershell".to_owned()),
            "PowerShell（自动优先 pwsh）".to_owned(),
        ),
        (Some("pwsh".to_owned()), "pwsh 7".to_owned()),
        (Some("cmd".to_owned()), "cmd".to_owned()),
    ];
    for (value, label) in crate::right_panel::terminal_pty::detected_extra_shells() {
        options.push((Some(value), label));
    }
    for distro in fm.wsl_distros.iter().take(6) {
        options.push((
            Some(format!("wsl:{}", distro.name)),
            format!("WSL · {}", distro.name),
        ));
    }
    let rows: Vec<AnyElement> = options
        .into_iter()
        .enumerate()
        .map(|(idx, (value, label))| {
            let checked = current == value;
            let value_click = value.clone();
            menu_row(
                SharedString::from(format!("rp-term-shell-opt-{idx}")),
                label,
                None,
                checked,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.set_right_terminal_shell(tab_id, value_click.clone(), cx);
            }))
            .into_any_element()
        })
        .collect();
    menu_surface(236.0, palette)
        .child(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .text_size(px(FS_11))
                .text_color(palette.text_subtle())
                .child("终端 Shell（切换后立即重启当前终端）"),
        )
        .children(rows)
        .into_any_element()
}

/// 右侧终端「更多」菜单：复制输出、重启、清空与停止。
pub fn render_terminal_menu(
    fm: &FmState,
    tab_id: u64,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(tab) = fm.right_panel.tabs.iter().find(|tab| tab.id == tab_id) else {
        return div().into_any_element();
    };
    let started = tab.term_started;
    let running = tab.term_running;
    let output_empty = tab.term_output.trim().is_empty()
        && tab
            .term_snapshot
            .as_ref()
            .is_none_or(|snap| snap.lines.is_empty());
    menu_surface(220.0, palette)
        .child(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("终端操作"),
        )
        .child({
            let mut row = menu_row(
                "rp-term-menu-copy",
                "复制全部输出",
                Some(LucideIcon::Copy),
                false,
                None,
                palette,
            );
            if output_empty {
                row = row.opacity(0.45);
            } else {
                row = row.on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                    this.copy_active_right_terminal_output(cx);
                }));
            }
            row
        })
        .child(
            menu_row(
                "rp-term-menu-external",
                "在外部终端打开",
                Some(LucideIcon::Terminal),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.open_active_right_terminal_external(cx);
            })),
        )
        .child(
            menu_row(
                "rp-term-menu-split-right",
                "向右拆分终端",
                Some(LucideIcon::Columns2),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.split_active_right_terminal(true, cx);
            })),
        )
        .child(
            menu_row(
                "rp-term-menu-split-down",
                "向下拆分终端",
                Some(LucideIcon::LayoutList),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.split_active_right_terminal(false, cx);
            })),
        )
        .when(tab.is_terminal_split(), |el| {
            el.child(
                menu_row(
                    "rp-term-menu-next-pane",
                    "切换到下一窗格",
                    Some(LucideIcon::WorkflowGraph),
                    false,
                    None,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                    this.focus_next_right_terminal_pane(cx);
                })),
            )
            .child(
                menu_row(
                    "rp-term-menu-close-pane",
                    "关闭当前窗格",
                    Some(LucideIcon::X),
                    false,
                    None,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                    this.close_active_right_terminal_pane(cx);
                })),
            )
        })
        .child(
            menu_row(
                "rp-term-menu-rerun",
                "重新运行上一条命令",
                Some(LucideIcon::Undo2),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.rerun_last_right_terminal_block(cx);
            })),
        )
        .child(
            menu_row(
                "rp-term-menu-fold",
                "折叠命令输出",
                Some(LucideIcon::ChevronUp),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.fold_right_terminal_output(true, cx);
            })),
        )
        .child(
            menu_row(
                "rp-term-menu-unfold",
                "展开折叠输出",
                Some(LucideIcon::ChevronDown),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.fold_right_terminal_output(false, cx);
            })),
        )
        .child(
            menu_row(
                "rp-term-menu-restart",
                "重启终端",
                Some(LucideIcon::RefreshCw),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.restart_active_right_terminal(cx);
            })),
        )
        .child({
            let mut row = menu_row(
                "rp-term-menu-clear",
                "清空输出",
                Some(LucideIcon::Trash),
                false,
                None,
                palette,
            );
            if output_empty {
                row = row.opacity(0.45);
            } else {
                row = row.on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                    this.clear_active_right_terminal(cx);
                }));
            }
            row
        })
        .child({
            let mut row = menu_row(
                "rp-term-menu-stop",
                "停止终端",
                Some(LucideIcon::Square),
                running,
                None,
                palette,
            );
            if started || running {
                row = row.on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                    this.stop_active_right_terminal(cx);
                }));
            } else {
                row = row.opacity(0.45);
            }
            row
        })
        .into_any_element()
}
