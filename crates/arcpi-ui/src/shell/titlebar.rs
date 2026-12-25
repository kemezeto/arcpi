//! `shell.rs` 拆分模块：titlebar（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    /// 在标题栏全局态势角标点击后循环跳转到下一个运行中或异常会话。
    pub(super) fn jump_to_next_status_session(&mut self, streaming: bool, cx: &mut Context<Self>) {
        let mut keys: Vec<String> = self
            .fm
            .chat_threads
            .iter()
            .filter(|(_, thread)| {
                if streaming {
                    thread.is_streaming
                } else {
                    !thread.is_streaming && thread.last_error.is_some()
                }
            })
            .map(|(key, _)| key.clone())
            .collect();
        keys.sort();
        if keys.is_empty() {
            return;
        }
        let current = self.fm.active_tab().chat_key();
        let next_idx = keys
            .iter()
            .position(|k| k.as_str() == current)
            .map(|i| (i + 1) % keys.len())
            .unwrap_or(0);
        let target_key = keys[next_idx].clone();
        if !self.open_chat_key(&target_key, cx) {
            self.fm.toast = Some(ToastNotice {
                message: if streaming {
                    "存在运行中的会话，请从侧栏打开".to_owned()
                } else {
                    "存在异常会话，请从侧栏打开".to_owned()
                },
                can_undo: false,
            });
            cx.notify();
        }
    }

    fn render_global_search_bar(
        &self,
        width: f32,
        in_settings: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let cur_path = self.fm.current_path();
        let search_placeholder = if in_settings {
            "查找设置".to_owned()
        } else {
            format!("搜索 \"{cur_path}\" (Ctrl+F)")
        };
        let search_value = if in_settings {
            self.fm.settings.search.value.clone()
        } else {
            self.fm.search_query.value.clone()
        };
        let search_active = if in_settings {
            self.fm.settings.search_focused
        } else {
            self.fm.search_focused
        };
        if !search_active && search_value.trim().is_empty() {
            let compact = div()
                .id("global-search-compact")
                .size(px(34.0))
                .rounded(px(R_8))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.fm.settings_open {
                        this.fm.settings.search_focused = true;
                        this.fm.search_focused = false;
                    } else {
                        this.fm.search_focused = true;
                    }
                    this.fm.overlay = None;
                    cx.notify();
                }))
                .child(icon(LucideIcon::Search, 15.0, palette.text_subtle()));
            return with_tooltip(compact, "搜索 (Ctrl+F)", &palette).into_any_element();
        }
        let count_label = if !in_settings
            && !search_value.trim().is_empty()
            && self.fm.active_tab().kind == TabKind::Workspace
            && self.fm.active_tab().agent.is_none()
        {
            let path = self.fm.current_path();
            let count = self
                .fm
                .visible_entries_for_display(
                    &path,
                    &search_value,
                    self.fm.search_include_subfolders,
                )
                .len();
            Some(format!("{count} 项"))
        } else {
            None
        };
        div()
            .id("global-search-bar")
            .w(px(width))
            .h(px(H_CTL))
            .px(px(S_12))
            .rounded(px(R_8))
            .bg(palette.wash())
            .border_1()
            .border_color(if search_active {
                palette.signal_line()
            } else {
                palette.line()
            })
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .cursor_pointer()
            .on_click(cx.listener(|this, _, _, cx| {
                if this.fm.settings_open {
                    this.fm.settings.search_focused = true;
                    this.fm.search_focused = false;
                } else {
                    this.fm.search_focused = true;
                }
                this.fm.overlay = None;
                cx.notify();
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .overflow_hidden()
                    .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_14))
                            .text_color(if search_value.is_empty() {
                                palette.text_subtle()
                            } else {
                                palette.text()
                            })
                            .truncate()
                            .child(if search_value.is_empty() {
                                search_placeholder
                            } else if search_active {
                                format!("{search_value}|")
                            } else {
                                search_value.clone()
                            }),
                    ),
            )
            .when_some(count_label, |el, label| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(label),
                )
            })
            .when(!search_value.is_empty(), |el| {
                el.child(
                    div()
                        .id("global-search-clear")
                        .size(px(18.0))
                        .rounded(px(4.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            if this.fm.settings_open {
                                this.fm.settings.search.clear();
                                this.fm.settings.search_focused = true;
                            } else {
                                this.fm.search_query.clear();
                                this.fm.search_focused = true;
                            }
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::X, 11.0, palette.text_subtle())),
                )
            })
            .when(!in_settings, |el| {
                el.child(
                    icon_button(
                        "search-opts-btn",
                        LucideIcon::ChevronDown,
                        IconButtonSize::Small,
                        matches!(self.fm.overlay, Some(FmOverlay::SearchOptions)),
                        true,
                        &palette,
                    )
                    .on_click(cx.listener(
                        |this, ev: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let pos = ev.position();
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::SearchOptions) => {
                                    this.fm.menu_anchor = None;
                                    None
                                }
                                _ => {
                                    this.fm.menu_anchor =
                                        Some((f32::from(pos.x), f32::from(pos.y)));
                                    Some(FmOverlay::SearchOptions)
                                }
                            };
                            cx.notify();
                        },
                    )),
                )
            })
            .into_any_element()
    }

    pub(crate) fn render_tab_strip(
        &self,
        in_title: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hover_bg = palette.wash();
        let tab_h = if in_title { 30.0 } else { 32.0 };
        let tab_min_w = if in_title { 104.0 } else { 148.0 };

        div()
            .w_full()
            .h(px(if in_title { H_BAR } else { 38.0 }))
            .flex()
            .when(in_title, |el| el.flex_1().min_w_0())
            .when(!in_title, |el| el.flex_none().pb(px(S_4)))
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(S_4))
                    .overflow_hidden()
                    .children(self.fm.tabs.iter().enumerate().map(|(idx, tab)| {
                        let is_active = idx == self.fm.active_tab_idx;
                        let title = tab.display_title();
                        let show_close = self.fm.tabs.len() > 1 || is_active;
                        let tab_icon = if tab.kind == TabKind::Settings {
                            icon(
                                LucideIcon::Settings,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        } else if tab.kind == TabKind::NewChat {
                            icon(
                                LucideIcon::MessageSquare,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        } else if let Some(agent) = tab.agent.as_deref() {
                            let lower = agent.to_lowercase();
                            let agent_color = if lower.contains("claude") {
                                rgb(0xd97757)
                            } else if lower.contains("pi") {
                                rgb(0xa78bfa)
                            } else {
                                palette.text_muted()
                            };
                            svg()
                                .path(agent_icon_path(agent))
                                .size(px(13.0))
                                .flex_none()
                                .text_color(agent_color)
                                .into_any_element()
                        } else {
                            icon(
                                LucideIcon::HardDrive,
                                14.0,
                                if is_active {
                                    palette.text()
                                } else {
                                    palette.text_subtle()
                                },
                            )
                            .into_any_element()
                        };

                        div()
                            .id(SharedString::from(format!("tab-{}", tab.id)))
                            .h(px(tab_h))
                            .min_w(px(tab_min_w))
                            .max_w(px(220.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if is_active {
                                palette.surface()
                            } else {
                                palette.clear().into()
                            })
                            .border_1()
                            .border_color(if is_active {
                                palette.line()
                            } else {
                                palette.clear().into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .cursor_pointer()
                            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.select_tab(idx);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .items_center()
                                    .gap(px(S_6))
                                    .overflow_hidden()
                                    .child(tab_icon)
                                    .child(
                                        div()
                                            .text_size(px(FS_13))
                                            .text_color(if is_active {
                                                palette.text()
                                            } else {
                                                palette.text_muted()
                                            })
                                            .truncate()
                                            .child(title),
                                    ),
                            )
                            .when(show_close, |el| {
                                el.child(
                                    icon_button_labeled(
                                        format!("tab-close-{}", tab.id),
                                        LucideIcon::X,
                                        "关闭标签页",
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.close_tab(idx);
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                    }))
                    .child(
                        icon_button(
                            "new-tab-btn",
                            LucideIcon::Plus,
                            IconButtonSize::Medium,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.open_new_chat_tab(None);
                            cx.notify();
                        })),
                    ),
            )
            .when(in_title, |el| {
                el.child(
                    div()
                        .flex_1()
                        .min_w(px(48.0))
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
    }
    pub(crate) fn render_sidebar_rail(
        &self,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur = self.fm.current_path();
        let rail_btn = |id: &'static str, glyph: LucideIcon, target: &'static str| {
            let active = cur == target;
            icon_button(id, glyph, IconButtonSize::Large, active, false, &palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    if target == "此电脑" || target == "WSL" {
                        this.fm.show_last_chat_or_new();
                    } else {
                        this.fm.navigate_current(target);
                    }
                    cx.notify();
                }),
            )
        };

        let rail_os_btn = |id: &'static str, brand: arcpi_kit::OsBrandIcon, label: &'static str| {
            let active = cur == label;
            let hover_bg = palette.wash_strong();
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(label)
                .aria_selected(active)
                .size(px(H_CTL))
                .rounded(px(R_8))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .bg(if active {
                    palette.wash_strong()
                } else {
                    palette.clear().into()
                })
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.show_last_chat_or_new();
                    cx.notify();
                }))
                .child(arcpi_kit::components::os_icon(brand, 16.0))
        };

        div()
            .relative()
            .w(px(RAIL_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_between()
            .py(px(S_8))
            .bg(palette.frame())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(S_4))
                    .child(rail_btn("rail-home", LucideIcon::House, "主页"))
                    .child(rail_btn("rail-fav", LucideIcon::FolderCode, "主页"))
                    .child(rail_btn("rail-bot", LucideIcon::Bot, "bot"))
                    .child(rail_os_btn(
                        "rail-pc",
                        arcpi_kit::OsBrandIcon::Windows,
                        "此电脑",
                    ))
                    .child(rail_os_btn(
                        "rail-wsl",
                        arcpi_kit::OsBrandIcon::Linux,
                        "WSL",
                    )),
            )
            .child(self.render_sidebar_splitter(true, RAIL_W, &palette, cx))
            .child(
                icon_button(
                    "rail-settings",
                    LucideIcon::Settings,
                    IconButtonSize::Large,
                    self.fm.settings_open,
                    false,
                    &palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.open_settings_page();
                    cx.notify();
                })),
            )
    }
    pub(crate) fn render_titlebar(
        &self,
        window: &Window,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tabs_in_title = self.fm.settings.tab_strip_place == TabStripPlace::TitleBar;
        let in_settings = self.fm.settings_open;
        let layout_menu_open = matches!(self.fm.overlay, Some(FmOverlay::LayoutMenu));
        let lead_w = self.effective_sidebar_w(window);
        let pending_approvals = self
            .fm
            .chat_threads
            .values()
            .filter(|thread| !thread.pending_approvals.is_empty())
            .count();
        let running_sessions = self
            .fm
            .chat_threads
            .values()
            .filter(|thread| thread.is_streaming)
            .count();
        let errored_sessions = self
            .fm
            .chat_threads
            .values()
            .filter(|thread| !thread.is_streaming && thread.last_error.is_some())
            .count();

        div()
            .h(px(H_BAR))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .bg(palette.frame())
            .child(
                div()
                    .w(px(lead_w))
                    .h_full()
                    .flex_none()
                    .pl(px(S_12))
                    .pr(px(S_8))
                    .flex()
                    .items_center()
                    .when(self.fm.sidebar_collapsed, |el| el.justify_center())
                    .when(!self.fm.sidebar_collapsed, |el| el.justify_between())
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(
                            div()
                                .size(px(28.0))
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .child(
                                    img("brand/arcpi-mark-small.svg")
                                        .w(px(24.0))
                                        .h(px(24.0))
                                        .flex_shrink_0(),
                                ),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_4))
                            .when(!self.fm.sidebar_collapsed, |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(
                                            icon_button(
                                                "global-sidebar-search-btn",
                                                LucideIcon::Search,
                                                IconButtonSize::Large,
                                                matches!(
                                                    self.fm.overlay,
                                                    Some(FmOverlay::SidebarSearchPopup)
                                                ),
                                                false,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(
                                                    |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        let same_open = matches!(
                                                            this.fm.overlay,
                                                            Some(FmOverlay::SidebarSearchPopup)
                                                        );
                                                        if same_open {
                                                            this.fm.overlay = None;
                                                            this.fm.menu_anchor = None;
                                                        } else {
                                                            this.fm.menu_anchor = Some((
                                                                f32::from(pos.x),
                                                                f32::from(pos.y),
                                                            ));
                                                            this.fm.overlay =
                                                                Some(FmOverlay::SidebarSearchPopup);
                                                            this.fm.sidebar_search.set_value("");
                                                            this.fm.sidebar_search_selected = 0;
                                                        }
                                                        cx.notify();
                                                    },
                                                ),
                                            ),
                                        )
                                        .child(
                                            icon_button(
                                                "tab-layout-btn",
                                                LucideIcon::Pencil,
                                                IconButtonSize::Large,
                                                layout_menu_open,
                                                false,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(
                                                    |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        this.fm.overlay = match this.fm.overlay {
                                                            Some(FmOverlay::LayoutMenu) => {
                                                                this.fm.menu_anchor = None;
                                                                None
                                                            }
                                                            _ => {
                                                                this.fm.menu_anchor = Some((
                                                                    f32::from(pos.x),
                                                                    f32::from(pos.y),
                                                                ));
                                                                Some(FmOverlay::LayoutMenu)
                                                            }
                                                        };
                                                        cx.notify();
                                                    },
                                                ),
                                            ),
                                        ),
                                )
                            })
                            .child(
                                icon_button(
                                    "nav-sidebar-toggle",
                                    LucideIcon::PanelLeft,
                                    IconButtonSize::Large,
                                    self.fm.sidebar_collapsed,
                                    false,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            .when(tabs_in_title, |el| {
                let viewport_w = f32::from(window.viewport_size().width);
                let search_w = if viewport_w < 1080.0 { 190.0 } else { 300.0 };
                el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pr(px(S_8))
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(self.render_tab_strip(true, palette, cx))
                        .child(self.render_global_search_bar(search_w, in_settings, palette, cx)),
                )
            })
            .when(!tabs_in_title && in_settings, |el| {
                el.child(
                    div()
                        .pl(px(S_12))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_8))
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(icon(LucideIcon::Settings, 15.0, palette.text_muted()))
                        .child("设置"),
                )
            })
            .when(!tabs_in_title, |el| {
                el.child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
                .child(self.render_global_search_bar(
                    if self.fm.settings_open {
                        if self.fm.settings.search_focused
                            || !self.fm.settings.search.value.is_empty()
                        {
                            460.0
                        } else {
                            34.0
                        }
                    } else if self.fm.search_focused || !self.fm.search_query.value.is_empty() {
                        460.0
                    } else {
                        34.0
                    },
                    in_settings,
                    palette,
                    cx,
                ))
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
            })
            .when(running_sessions > 0, |el| {
                el.child(
                    div()
                        .id("title-running-sessions")
                        .h(px(H_CTL_SM))
                        .px(px(S_8))
                        .mr(px(S_6))
                        .rounded(px(R_FULL))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_next_status_session(true, cx);
                        }))
                        .child(div().size(px(6.0)).rounded_full().bg(palette.signal()))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(format!("运行中 {running_sessions}")),
                        ),
                )
            })
            .when(errored_sessions > 0, |el| {
                el.child(
                    div()
                        .id("title-errored-sessions")
                        .h(px(H_CTL_SM))
                        .px(px(S_8))
                        .mr(px(S_6))
                        .rounded(px(R_FULL))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(palette.danger)
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_next_status_session(false, cx);
                        }))
                        .child(div().size(px(6.0)).rounded_full().bg(palette.danger))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.danger)
                                .child(format!("异常 {errored_sessions}")),
                        ),
                )
            })
            .when(pending_approvals > 0, |el| {
                el.child(
                    div()
                        .id("title-pending-approvals")
                        .h(px(H_CTL_SM))
                        .px(px(S_8))
                        .mr(px(S_6))
                        .rounded(px(R_FULL))
                        .bg(palette.signal_wash())
                        .border_1()
                        .border_color(palette.signal_line())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.signal_wash()))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.jump_to_first_pending_approval(cx);
                        }))
                        .child(icon(LucideIcon::Shield, 12.0, palette.signal()))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.signal())
                                .child(format!("待审批 {pending_approvals}")),
                        ),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .pl(px(S_4))
                    .pr(px(S_8))
                    .h_full()
                    .child(
                        div()
                            .id("win-min")
                            .relative()
                            .group("win-min-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .active(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _| window.minimize_window())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-min-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::Minus, 16.0, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-min-grp", |s| s.visible())
                                    .child(icon(LucideIcon::Minus, 16.0, palette.text())),
                            ),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .relative()
                            .group("win-max-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .active(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window())
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-max-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::Square, 12.5, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-max-grp", |s| s.visible())
                                    .child(icon(LucideIcon::Square, 12.5, palette.text())),
                            ),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .relative()
                            .group("win-close-grp")
                            .size(px(H_CTL))
                            .rounded(px(R_8))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.danger_wash(false)))
                            .active(|s| s.bg(palette.danger_wash(true)))
                            .window_control_area(WindowControlArea::Close)
                            .on_click(cx.listener(|this, _, window, cx| {
                                if this.fm.settings.keep_running_in_bg
                                    && this.fm.settings.show_tray_icon
                                {
                                    window.minimize_window();
                                    this.fm.toast = Some(ToastNotice {
                                        message: "已最小化到后台，可从系统托盘重新打开".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                } else {
                                    window.remove_window();
                                }
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .group_hover("win-close-grp", |s| s.invisible())
                                    .child(icon(LucideIcon::X, 16.0, palette.text_muted())),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .invisible()
                                    .group_hover("win-close-grp", |s| s.visible())
                                    .child(icon(LucideIcon::X, 16.0, palette.danger)),
                            ),
                    ),
            )
    }
}
