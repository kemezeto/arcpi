use super::*;
use crate::components::menu_row;

/// 右侧拓展栏标签拖拽载荷（用于轻量重排）。
#[derive(Clone)]
pub(crate) struct DraggedRightPanelTab {
    pub id: u64,
    pub title: SharedString,
}

struct RightPanelTabGhost {
    label: SharedString,
}

impl Render for RightPanelTabGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(palette_signal_fallback_bg())
            .border_1()
            .border_color(palette_signal_fallback_border())
            .text_size(px(FS_12))
            .text_color(palette_signal_fallback_fg())
            .child(self.label.clone())
    }
}

fn palette_signal_fallback_bg() -> gpui::Rgba {
    gpui::rgb(0x222326)
}

fn palette_signal_fallback_border() -> gpui::Rgba {
    gpui::rgb(0xfb923c)
}

fn palette_signal_fallback_fg() -> gpui::Rgba {
    gpui::rgb(0xcdd0d5)
}

fn close_running_terminal_notice(this: &mut ArcPiShell, stopped: usize) {
    if stopped > 0 {
        this.fm.toast = Some(ToastNotice {
            message: format!("已停止 {stopped} 个运行中的终端并关闭标签"),
            can_undo: false,
        });
    }
}

impl ArcPiShell {
    /// 关闭单个标签：先终止其终端进程，再清理焦点与弹窗状态。
    pub(super) fn close_right_panel_tab_clean(&mut self, idx: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.fm.right_panel.tabs.get(idx) else {
            return;
        };
        let tab_id = tab.id;
        let mut stopped = 0usize;
        if tab.mode == RightPanelMode::Terminal {
            if tab.term_running {
                stopped = 1;
            }
            self.stop_right_terminal_tab(tab_id);
            let prefix = format!("right-term-{tab_id}");
            self.right_terminal_scrolls
                .borrow_mut()
                .retain(|key, _| !key.starts_with(&prefix));
        }
        self.fm.close_right_panel_tab(idx);
        if !self.fm.right_panel.open {
            self.right_panel_drag = None;
            self.fm.right_terminal_focused = false;
            self.fm.overlay = None;
            self.fm.menu_anchor = None;
        } else {
            self.fm.right_terminal_focused =
                self.fm.right_panel.active_mode() == RightPanelMode::Terminal;
        }
        close_running_terminal_notice(self, stopped);
        cx.notify();
    }

    pub(super) fn close_other_right_panel_tabs(&mut self, keep_idx: usize, cx: &mut Context<Self>) {
        let Some(keep) = self.fm.right_panel.tabs.get(keep_idx).cloned() else {
            return;
        };
        let mut stopped = 0usize;
        let targets: Vec<(u64, RightPanelMode, bool)> = self
            .fm
            .right_panel
            .tabs
            .iter()
            .enumerate()
            .filter(|(idx, _)| *idx != keep_idx)
            .map(|(_, tab)| (tab.id, tab.mode, tab.term_running))
            .collect();
        for (tab_id, mode, running) in targets {
            if mode == RightPanelMode::Terminal {
                if running {
                    stopped += 1;
                }
                self.stop_right_terminal_tab(tab_id);
                let prefix = format!("right-term-{tab_id}");
                self.right_terminal_scrolls
                    .borrow_mut()
                    .retain(|key, _| !key.starts_with(&prefix));
            }
        }
        self.fm.close_right_panel_other_tabs(keep_idx);
        self.fm.right_terminal_focused = keep.mode == RightPanelMode::Terminal;
        close_running_terminal_notice(self, stopped);
        cx.notify();
    }

    pub(super) fn close_right_panel_tabs_right_of(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx + 1 >= self.fm.right_panel.tabs.len() {
            return;
        }
        let mut stopped = 0usize;
        let removed: Vec<(u64, RightPanelMode, bool)> = self
            .fm
            .right_panel
            .tabs
            .iter()
            .skip(idx + 1)
            .map(|tab| (tab.id, tab.mode, tab.term_running))
            .collect();
        for (tab_id, mode, running) in &removed {
            if *mode == RightPanelMode::Terminal {
                if *running {
                    stopped += 1;
                }
                self.stop_right_terminal_tab(*tab_id);
            }
        }
        for (id, _, _) in removed {
            let prefix = format!("right-term-{id}");
            self.right_terminal_scrolls
                .borrow_mut()
                .retain(|key, _| !key.starts_with(&prefix));
        }
        self.fm.close_right_panel_tabs_to_right(idx);
        self.fm.right_terminal_focused =
            self.fm.right_panel.active_mode() == RightPanelMode::Terminal;
        close_running_terminal_notice(self, stopped);
        cx.notify();
    }

    pub(super) fn close_all_right_panel_tabs(&mut self, cx: &mut Context<Self>) {
        let stopped = self
            .fm
            .right_panel
            .tabs
            .iter()
            .filter(|tab| tab.mode == RightPanelMode::Terminal && tab.term_running)
            .count();
        self.stop_all_right_terminals();
        self.right_terminal_scrolls.borrow_mut().clear();
        self.fm.right_panel.tabs.clear();
        self.fm.right_panel.active_tab_idx = 0;
        self.fm.right_panel.open = false;
        self.fm.right_terminal_focused = false;
        self.right_panel_drag = None;
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        close_running_terminal_notice(self, stopped);
        cx.notify();
    }

    pub(super) fn reorder_right_panel_tabs_by_id(
        &mut self,
        dragged_id: u64,
        target_id: u64,
        cx: &mut Context<Self>,
    ) {
        let from = self
            .fm
            .right_panel
            .tabs
            .iter()
            .position(|tab| tab.id == dragged_id);
        let to = self
            .fm
            .right_panel
            .tabs
            .iter()
            .position(|tab| tab.id == target_id);
        if let (Some(from), Some(to)) = (from, to) {
            self.fm.reorder_right_panel_tab(from, to);
            cx.notify();
        }
    }

    /// 顶栏：左侧 `+`、可滚动标签条、标签溢出菜单、右侧收起按钮。
    pub(super) fn render_right_panel_header(
        &self,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fm = &self.fm;
        let active_idx = fm.right_panel.active_tab_idx;
        let hover_bg = palette.wash();
        let close_hover_bg = palette.wash_strong();
        let text_hi = palette.text();
        let palette_tip = *palette;
        let tabs_len = fm.right_panel.tabs.len();
        let tabs: Vec<AnyElement> = fm
            .right_panel
            .tabs
            .iter()
            .enumerate()
            .map(|(idx, tab)| {
                let tab_id = tab.id;
                let tab_mode = tab.mode;
                let title = tab.title();
                let status_urgent = tab
                    .term_snapshot
                    .as_ref()
                    .and_then(|snap| snap.program_status.as_ref())
                    .is_some_and(|status| {
                        matches!(
                            status.state,
                            arcpi_contract::TerminalStatusState::Blocked
                                | arcpi_contract::TerminalStatusState::Error
                        )
                    });
                let term_dot = if tab.mode != RightPanelMode::Terminal {
                    None
                } else if status_urgent || (tab.term_unseen && idx != active_idx) {
                    Some(palette.danger)
                } else if tab.term_running {
                    Some(palette.signal())
                } else {
                    match tab.term_exit_code {
                        Some(0) => Some(palette.success),
                        Some(_) => Some(palette.danger),
                        None => None,
                    }
                };
                let is_active = idx == active_idx;
                let grp: SharedString = format!("rp-tab-grp-{tab_id}").into();
                let icon_color = if is_active {
                    palette.text()
                } else {
                    palette.text_subtle()
                };
                let drag_payload = DraggedRightPanelTab {
                    id: tab_id,
                    title: title.clone().into(),
                };
                let title_tip: SharedString = title.clone().into();
                let menu_drag_id = tab_id;
                div()
                    .id(SharedString::from(format!("rp-tab-{tab_id}")))
                    .group(grp.clone())
                    .h(px(28.0))
                    .max_w(px(136.0))
                    .flex_none()
                    .pl(px(S_8))
                    .pr(px(S_4))
                    .rounded(px(R_8))
                    .bg(if is_active {
                        palette.wash_strong()
                    } else {
                        palette.clear().into()
                    })
                    .text_size(px(FS_12))
                    .font_weight(if is_active {
                        FW_STRONG
                    } else {
                        gpui::FontWeight::NORMAL
                    })
                    .text_color(if is_active {
                        palette.text()
                    } else {
                        palette.text_muted()
                    })
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .cursor_pointer()
                    .when(!is_active, |el| {
                        el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                    })
                    .tooltip(move |_window, cx| {
                        crate::components::tooltip_view(cx, title_tip.clone(), palette_tip)
                    })
                    .on_drag(drag_payload, |dragged, _, _, cx| {
                        cx.new(|_| RightPanelTabGhost {
                            label: dragged.title.clone(),
                        })
                    })
                    .on_drop(
                        cx.listener(move |this, dragged: &DraggedRightPanelTab, _, cx| {
                            this.reorder_right_panel_tabs_by_id(dragged.id, menu_drag_id, cx);
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.select_right_panel_tab(idx);
                        let now_mode = this.fm.right_panel.active_mode();
                        this.fm.right_terminal_focused = now_mode == RightPanelMode::Terminal;
                        if now_mode == RightPanelMode::Git {
                            this.spawn_git_probe_if_needed(cx);
                        }
                        if now_mode == RightPanelMode::Files {
                            this.refresh_active_right_files_if_needed(cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Middle,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_right_panel_tab_clean(idx, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let pos = ev.position;
                            this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                            this.fm.overlay = Some(FmOverlay::RightPanelTabMenu { idx });
                            cx.notify();
                        }),
                    )
                    .child(icon(tab_mode_icon(tab_mode), 13.0, icon_color))
                    .when_some(term_dot, |el, color| {
                        el.child(div().size(px(6.0)).rounded_full().flex_none().bg(color))
                    })
                    .child(div().min_w_0().truncate().child(title))
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-tab-close-{tab_id}")))
                            .size(px(16.0))
                            .flex_none()
                            .rounded(px(4.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(!is_active, |el| {
                                el.invisible().group_hover(grp, |s| s.visible())
                            })
                            .hover(move |s| s.bg(close_hover_bg))
                            .tooltip(move |_window, cx| {
                                crate::components::tooltip_view(cx, "关闭标签", palette_tip)
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.close_right_panel_tab_clean(idx, cx);
                            }))
                            .child(icon(LucideIcon::X, 11.0, palette.text_subtle())),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .h(px(44.0))
            .w_full()
            .px(px(S_8))
            .border_b_1()
            .border_color(palette.line())
            .flex()
            .flex_none()
            .items_center()
            .gap(px(S_6))
            .child(
                with_tooltip(
                    icon_button(
                        "rp-new-launcher",
                        LucideIcon::Plus,
                        IconButtonSize::Medium,
                        matches!(fm.overlay, Some(FmOverlay::RightPanelNewTabMenu)),
                        true,
                        palette,
                    ),
                    "新建标签",
                    palette,
                )
                .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                    cx.stop_propagation();
                    if matches!(this.fm.overlay, Some(FmOverlay::RightPanelNewTabMenu)) {
                        this.fm.overlay = None;
                        this.fm.menu_anchor = None;
                    } else {
                        let pos = ev.position();
                        this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                        this.fm.overlay = Some(FmOverlay::RightPanelNewTabMenu);
                    }
                    cx.notify();
                })),
            )
            .child(
                div()
                    .id("rp-tabs-scroll")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_x_scroll()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .children(tabs),
            )
            .when(tabs_len > 3, |el| {
                el.child(
                    with_tooltip(
                        icon_button(
                            "rp-tabs-overflow",
                            LucideIcon::Ellipsis,
                            IconButtonSize::Medium,
                            matches!(fm.overlay, Some(FmOverlay::RightPanelTabListMenu)),
                            true,
                            palette,
                        ),
                        "全部标签",
                        palette,
                    )
                    .on_click(cx.listener(
                        |this, ev: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            if matches!(this.fm.overlay, Some(FmOverlay::RightPanelTabListMenu)) {
                                this.fm.overlay = None;
                                this.fm.menu_anchor = None;
                            } else {
                                let pos = ev.position();
                                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                                this.fm.overlay = Some(FmOverlay::RightPanelTabListMenu);
                            }
                            cx.notify();
                        },
                    )),
                )
            })
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .child(if fm.right_panel.solo_mode {
                        with_tooltip(
                            div()
                                .id("rp-solo-btn")
                                .h(px(26.0))
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .bg(palette.wash_strong())
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .text_size(px(FS_12))
                                .text_color(palette.text())
                                .cursor_pointer()
                                .hover(move |s| s.bg(close_hover_bg))
                                .child(icon(LucideIcon::Columns2, 13.0, palette.text()))
                                .child("显示对话"),
                            "恢复主会话视图",
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.toggle_right_panel_solo();
                            this.right_panel_drag = None;
                            cx.notify();
                        }))
                        .into_any_element()
                    } else {
                        with_tooltip(
                            icon_button(
                                "rp-solo-btn",
                                LucideIcon::Square,
                                IconButtonSize::Medium,
                                false,
                                true,
                                palette,
                            ),
                            "独享当前面板（隐藏主会话）",
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_panel_drag = None;
                            this.fm.toggle_right_panel_solo();
                            if this.fm.right_panel.active_mode() == RightPanelMode::Terminal {
                                this.fm.right_terminal_focused = true;
                                if let Some(tab_id) =
                                    this.fm.right_panel.active_tab().map(|tab| tab.id)
                                {
                                    this.ensure_right_terminal_started(tab_id, cx);
                                }
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                    })
                    .child(
                        with_tooltip(
                            icon_button(
                                "rp-close-btn",
                                LucideIcon::PanelRight,
                                IconButtonSize::Medium,
                                true,
                                true,
                                palette,
                            ),
                            "收起右侧面板",
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.right_panel_drag = None;
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            let running_count = this
                                .fm
                                .right_panel
                                .tabs
                                .iter()
                                .filter(|tab| {
                                    tab.mode == RightPanelMode::Terminal && tab.term_running
                                })
                                .count();
                            this.stop_all_right_terminals();
                            for tab in &mut this.fm.right_panel.tabs {
                                if tab.mode == RightPanelMode::Terminal {
                                    tab.term_auto_started = false;
                                }
                            }
                            this.right_terminal_scrolls.borrow_mut().clear();
                            this.fm.right_terminal_focused = false;
                            this.fm.close_right_panel();
                            if running_count > 0 {
                                this.fm.toast = Some(ToastNotice {
                                    message: format!(
                                        "已停止 {running_count} 个运行中的终端并收起面板"
                                    ),
                                    can_undo: false,
                                });
                            }
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }
}

fn menu_separator(palette: &FmPalette) -> AnyElement {
    div()
        .h(px(1.0))
        .mx(px(S_6))
        .my(px(S_4))
        .bg(palette.line())
        .into_any_element()
}

type TabMenuAction = Box<dyn Fn(&mut ArcPiShell, &mut Context<ArcPiShell>)>;

/// 标签右键菜单：关闭当前/其他/右侧/全部，以及左右移动排序。
pub fn render_right_panel_tab_menu(
    fm: &FmState,
    idx: usize,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let len = fm.right_panel.tabs.len();
    if idx >= len {
        return div().into_any_element();
    }
    let can_close_others = len > 1;
    let can_close_right = idx + 1 < len;
    let can_move_left = idx > 0;
    let can_move_right = idx + 1 < len;
    let item = |id: &'static str,
                label: &'static str,
                enabled: bool,
                cx: &mut Context<ArcPiShell>,
                action: TabMenuAction| {
        let mut row = menu_row(id, label, None, false, None, palette);
        if enabled {
            row = row.on_click(cx.listener(move |this, _, _, cx| {
                action(this, cx);
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                cx.notify();
            }));
        } else {
            row = row.opacity(0.45);
        }
        row.into_any_element()
    };
    menu_surface(176.0, palette)
        .child(item(
            "rp-tab-menu-close",
            "关闭标签",
            true,
            cx,
            Box::new(move |this, cx| this.close_right_panel_tab_clean(idx, cx)),
        ))
        .child(item(
            "rp-tab-menu-close-others",
            "关闭其他标签",
            can_close_others,
            cx,
            Box::new(move |this, cx| this.close_other_right_panel_tabs(idx, cx)),
        ))
        .child(item(
            "rp-tab-menu-close-right",
            "关闭右侧标签",
            can_close_right,
            cx,
            Box::new(move |this, cx| this.close_right_panel_tabs_right_of(idx, cx)),
        ))
        .child(item(
            "rp-tab-menu-close-all",
            "关闭全部标签",
            true,
            cx,
            Box::new(|this, cx| this.close_all_right_panel_tabs(cx)),
        ))
        .child(menu_separator(palette))
        .child(item(
            "rp-tab-menu-move-left",
            "向左移动",
            can_move_left,
            cx,
            Box::new(move |this, cx| {
                this.fm.reorder_right_panel_tab(idx, idx - 1);
                cx.notify();
            }),
        ))
        .child(item(
            "rp-tab-menu-move-right",
            "向右移动",
            can_move_right,
            cx,
            Box::new(move |this, cx| {
                this.fm.reorder_right_panel_tab(idx, idx + 1);
                cx.notify();
            }),
        ))
        .child(
            menu_row(
                "rp-tab-menu-rename",
                "重命名标签",
                Some(LucideIcon::Pencil),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let current = this
                    .fm
                    .right_panel
                    .tabs
                    .get(idx)
                    .map(|tab| tab.title())
                    .unwrap_or_default();
                let mut input = crate::input::TextFieldState::new("标签名称…");
                input.set_value(&current);
                this.fm.overlay = Some(FmOverlay::RenameRightPanelTabModal { idx, input });
                this.fm.menu_anchor = None;
                cx.notify();
            })),
        )
        .into_any_element()
}

/// 标签溢出列表：标签较多时快速定位切换。
pub fn render_right_panel_tab_list_menu(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let active_idx = fm.right_panel.active_tab_idx;
    let rows: Vec<AnyElement> = fm
        .right_panel
        .tabs
        .iter()
        .enumerate()
        .map(|(idx, tab)| {
            let is_active = idx == active_idx;
            let label = tab.title();
            let mode = tab.mode;
            menu_row(
                SharedString::from(format!("rp-tab-list-item-{idx}")),
                label,
                Some(tab_mode_icon(mode)),
                is_active,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.select_right_panel_tab(idx);
                let now_mode = this.fm.right_panel.active_mode();
                this.fm.right_terminal_focused = now_mode == RightPanelMode::Terminal;
                if now_mode == RightPanelMode::Git {
                    this.spawn_git_probe_if_needed(cx);
                }
                if now_mode == RightPanelMode::Files {
                    this.refresh_active_right_files_if_needed(cx);
                }
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                cx.notify();
            }))
            .into_any_element()
        })
        .collect();
    div()
        .id("rp-tab-list-scroll")
        .max_h(px(240.0))
        .overflow_y_scroll()
        .child(menu_surface(228.0, palette).children(rows))
        .into_any_element()
}
