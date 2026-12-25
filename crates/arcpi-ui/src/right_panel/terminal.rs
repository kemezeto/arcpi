use super::*;
use crate::components::menu_row;
use crate::shell::RightTerminalScrollState;
use crate::terminal_text::terminal_display_window;
use crate::text_selection::ChatTextSelection;
use gpui::{HighlightStyle, ScrollHandle, StyledText};

fn shell_label(shell: &str) -> &'static str {
    if shell == "powershell" {
        "PowerShell"
    } else {
        "cmd"
    }
}

impl ArcPiShell {
    pub(super) fn render_terminal_panel(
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
        let output = tab.term_output.clone();
        let running = tab.term_running;
        let started = tab.term_started;
        let exit_code = tab.term_exit_code;
        let input_focused = fm.right_terminal_focused;
        let search_open = tab.term_search_open;
        let search_focused = tab.term_search_focused;
        let search_query = tab.term_search.value.clone();
        let workdir = tab.term_cwd.clone().or_else(|| fm.active_project_path());
        let tab_shell = tab.term_shell.clone();
        let global_shell = fm.settings.terminal_shell.clone();
        let active_shell = tab_shell.clone().unwrap_or_else(|| global_shell.clone());
        let shell_chip_label = shell_label(&active_shell).to_owned();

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
        let status_text: String = if running {
            "运行中".to_owned()
        } else if started {
            "已停止".to_owned()
        } else if let Some(code) = exit_code {
            format!("已退出（{code}）")
        } else if !output.is_empty() {
            "已退出".to_owned()
        } else {
            "未启动".to_owned()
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
        let match_lines = if search_query.trim().is_empty() {
            0
        } else {
            display_source.lines().count()
        };
        let (display_output, hidden_lines) = terminal_display_window(&display_source, 1200);
        let pty_snapshot = tab.term_snapshot.clone();
        let pty_mode = pty_snapshot.is_some() && !show_search;
        let viewport_probe = self
            .right_terminal_viewports
            .borrow_mut()
            .entry(tab_id)
            .or_insert_with(|| std::rc::Rc::new(std::cell::Cell::new((0.0, 0.0))))
            .clone();

        let scroll_handle = {
            let mut map = self.right_terminal_scrolls.borrow_mut();
            let tab_follow = tab.term_follow;
            let entry = map
                .entry(tab_id)
                .or_insert_with(|| RightTerminalScrollState {
                    handle: ScrollHandle::new(),
                    last_len: output.len(),
                    was_bottom: tab_follow,
                });
            entry.handle.clone()
        };
        let show_jump = {
            let mut map = self.right_terminal_scrolls.borrow_mut();
            if let Some(st) = map.get_mut(&tab_id) {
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

        let workdir_copy = workdir.clone();
        let workdir_files = workdir.clone();
        let has_workdir = workdir.is_some();
        let status_color = if running {
            palette.signal()
        } else {
            palette.text_muted()
        };

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(44.0))
                    .w_full()
                    .flex_none()
                    .px(px(S_8))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_4))
                    .border_b_1()
                    .border_color(palette.line())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(S_2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(
                                        div()
                                            .text_size(px(FS_12))
                                            .text_color(status_color)
                                            .child(status_text),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-term-shell-{tab_id}"
                                            )))
                                            .px(px(S_4))
                                            .py(px(1.0))
                                            .rounded(px(R_4))
                                            .bg(palette.wash())
                                            .text_size(px(FS_11))
                                            .text_color(palette.text_muted())
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .on_click(cx.listener(
                                                move |this, ev: &gpui::ClickEvent, _, cx| {
                                                    cx.stop_propagation();
                                                    let pos = ev.position();
                                                    this.fm.menu_anchor =
                                                        Some((f32::from(pos.x), f32::from(pos.y)));
                                                    this.fm.overlay = Some(
                                                        FmOverlay::RightPanelTerminalShellMenu {
                                                            tab_id,
                                                        },
                                                    );
                                                    cx.notify();
                                                },
                                            ))
                                            .child(shell_chip_label.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_2))
                                    .min_w_0()
                                    .when(has_workdir, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "rp-term-cwd-{tab_id}"
                                                )))
                                                .flex_1()
                                                .min_w_0()
                                                .truncate()
                                                .mono_font()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_subtle())
                                                .cursor_pointer()
                                                .hover(|s| s.text_color(palette.text_muted()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(dir) = workdir_copy.clone() {
                                                        this.copy_path_to_clipboard(dir, cx);
                                                    }
                                                }))
                                                .child(workdir.clone().unwrap_or_default()),
                                        )
                                        .child(
                                            with_tooltip(
                                                icon_button(
                                                    format!("rp-term-cwd-open-{tab_id}"),
                                                    LucideIcon::Folder,
                                                    IconButtonSize::Small,
                                                    false,
                                                    true,
                                                    palette,
                                                ),
                                                "在文件面板打开当前工作目录",
                                                palette,
                                            )
                                            .aria_label("在文件面板打开当前工作目录")
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    if let Some(dir) = workdir_files.clone() {
                                                        this.open_path_in_right_files(dir, cx);
                                                    }
                                                }),
                                            ),
                                        )
                                    })
                                    .when(!has_workdir, |el| {
                                        el.child(
                                            div()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_subtle())
                                                .truncate()
                                                .child("默认工作目录"),
                                        )
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(1.0))
                            .child(
                                with_tooltip(
                                    icon_button(
                                        format!("rp-term-search-{tab_id}"),
                                        LucideIcon::Search,
                                        IconButtonSize::Compact,
                                        search_focused,
                                        true,
                                        palette,
                                    ),
                                    "搜索终端输出",
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                            tab.term_search_open = !tab.term_search_open;
                                            tab.term_search_focused = tab.term_search_open;
                                            if !tab.term_search_open {
                                                tab.term_search.clear();
                                            }
                                            if tab.term_search_open {
                                                this.fm.right_terminal_focused = false;
                                            }
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                with_tooltip(
                                    icon_button(
                                        format!("rp-term-menu-{tab_id}"),
                                        LucideIcon::Ellipsis,
                                        IconButtonSize::Compact,
                                        matches!(
                                            fm.overlay,
                                            Some(FmOverlay::RightPanelTerminalMenu { tab_id: id }) if id == tab_id
                                        ),
                                        true,
                                        palette,
                                    ),
                                    "更多终端操作",
                                    palette,
                                )
                                .on_click(cx.listener(
                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position();
                                        if matches!(
                                            this.fm.overlay,
                                            Some(FmOverlay::RightPanelTerminalMenu { tab_id: id }) if id == tab_id
                                        ) {
                                            this.fm.overlay = None;
                                            this.fm.menu_anchor = None;
                                        } else {
                                            this.fm.menu_anchor =
                                                Some((f32::from(pos.x), f32::from(pos.y)));
                                            this.fm.overlay = Some(
                                                FmOverlay::RightPanelTerminalMenu { tab_id },
                                            );
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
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
                                .border_color(if search_focused {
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
                                .when(!search_empty, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .text_size(px(FS_11))
                                            .text_color(palette.text_subtle())
                                            .child(format!("{match_lines} 行")),
                                    )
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
            .when_some(pty_snapshot.as_ref().filter(|_| !show_search), |el, snap| {
                el.child(crate::right_panel::terminal_pty::render_pty_terminal_canvas(
                    tab_id,
                    snap,
                    input_focused,
                    viewport_probe.clone(),
                    palette,
                    cx,
                ))
            })
            .when(!pty_mode, |el| {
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
                                            "点击启动交互式终端（支持 PowerShell / cmd / WSL 与 TUI 程序）",
                                        ))
                                        .child(
                                            button(
                                                format!("rp-term-start-{tab_id}"),
                                                "启动终端",
                                                Some(LucideIcon::Terminal),
                                                ButtonVariant::Primary,
                                                ButtonSize::Small,
                                                palette,
                                            )
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm.right_terminal_focused = true;
                                                this.ensure_right_terminal_started(tab_id, cx);
                                            })),
                                        ),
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
                                        this.right_terminal_scrolls.borrow_mut().get_mut(&tab_id)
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
            .when(!pty_mode, |el| {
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
            .into_any_element()
    }
}

/// 终端 Shell 选择菜单：跟随全局设置 / cmd / PowerShell。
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
    let global_label = shell_label(&fm.settings.terminal_shell).to_owned();
    let options: Vec<(Option<String>, String)> = vec![
        (None, format!("跟随全局设置（{global_label}）")),
        (Some("cmd".to_owned()), "cmd".to_owned()),
        (Some("powershell".to_owned()), "PowerShell".to_owned()),
    ];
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
                .child("终端 Shell（切换后下一次命令生效）"),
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
    let output_empty = tab.term_output.trim().is_empty();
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
