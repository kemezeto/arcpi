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

                        let fav_drag = self.fm.pinned_session_for_tab(idx);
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
                            .when_some(fav_drag, |el, fav| {
                                let payload =
                                    crate::pinned_favorites::DraggedTopTab::from_pinned(fav);
                                el.on_drag(payload, |dragged, _, _, cx| {
                                    cx.new(|_| {
                                        crate::pinned_favorites::DragTopTabGhost::from_dragged(
                                            dragged,
                                        )
                                    })
                                })
                            })
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    let pos = ev.position;
                                    this.fm.menu_anchor =
                                        Some((f32::from(pos.x), f32::from(pos.y)));
                                    this.fm.overlay = Some(FmOverlay::TopTabMenu { idx });
                                    cx.notify();
                                }),
                            )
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
        const RAIL_BTN: f32 = 36.0;
        let cur = self.fm.current_path();
        let active_chat_key = self.fm.active_tab().chat_key().to_owned();
        let in_settings = self.fm.settings_open;
        let wash = palette.wash();
        let selection = palette.selection();
        let text_hi = palette.text();
        let text_muted = palette.text_muted();
        let signal = palette.signal();

        let pinned_projects = self.fm.global_pinned_projects();
        let pinned_sessions = self.fm.pinned_favorite_sessions.clone();
        let has_favs = !pinned_projects.is_empty() || !pinned_sessions.is_empty();
        let has_wsl = !self.fm.wsl_distros.is_empty()
            || self
                .fm
                .host_projects
                .iter()
                .any(|p| p.host == HostKind::Wsl);

        let rail_divider = || {
            div()
                .flex_none()
                .w(px(24.0))
                .h(px(1.0))
                .my(px(S_4))
                .bg(palette.line())
        };

        let make_rail_btn = |id: SharedString, label: String, active: bool, glyph: AnyElement| {
            div()
                .id(id)
                .role(gpui::Role::Button)
                .aria_label(label.clone())
                .aria_selected(active)
                .tooltip(move |_window, cx| {
                    crate::components::tooltip_view(cx, label.clone(), palette)
                })
                .size(px(RAIL_BTN))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(R_8))
                .cursor_pointer()
                .when(active, |d| d.bg(selection))
                .when(!active, |d| d.hover(move |s| s.bg(wash)))
                .child(glyph)
        };

        let search_open = matches!(self.fm.overlay, Some(FmOverlay::SidebarSearchPopup));
        let home_active = !in_settings && cur == "主页";

        let fav_items: Vec<AnyElement> = {
            let mut items: Vec<AnyElement> =
                Vec::with_capacity(pinned_projects.len() + pinned_sessions.len());
            for proj in pinned_projects {
                let target_path = proj.path.clone();
                let label = proj.name.clone();
                let active = !in_settings && (cur == proj.path || cur == proj.name);
                let glyph = icon(
                    LucideIcon::Folders,
                    16.0,
                    if active { signal } else { text_muted },
                )
                .into_any_element();
                items.push(
                    make_rail_btn(
                        SharedString::from(format!("rail-fav-proj-{}", proj.id)),
                        label,
                        active,
                        glyph,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.fm.navigate_current(target_path.clone());
                        cx.notify();
                    }))
                    .into_any_element(),
                );
            }
            for sess in pinned_sessions {
                let active = !in_settings && active_chat_key == sess.chat_key;
                let tip = format!("{} · {} · {}", sess.title, sess.project_name, sess.agent);
                let tint = if active {
                    signal
                } else {
                    crate::pinned_favorites::agent_tint(&sess.agent)
                };
                let glyph = svg()
                    .path(agent_icon_path(&sess.agent))
                    .size(px(16.0))
                    .flex_none()
                    .text_color(tint)
                    .into_any_element();
                let chat_key_click = sess.chat_key.clone();
                let chat_key_menu = sess.chat_key.clone();
                let project_name = sess.project_name.clone();
                let title_click = sess.title.clone();
                let agent_click = sess.agent.clone();
                let db_sid = sess.db_session_id.clone();
                items.push(
                    make_rail_btn(
                        SharedString::from(format!("rail-fav-sess-{}", sess.chat_key)),
                        tip,
                        active,
                        glyph,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(raw_sid) = db_sid.as_deref().filter(|s| !s.trim().is_empty()) {
                            let sid = SessionId::from_raw(raw_sid);
                            this.open_persisted_session(
                                &project_name,
                                &title_click,
                                &agent_click,
                                &sid,
                                cx,
                            );
                        } else {
                            this.open_chat_key(&chat_key_click, cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            let pos = ev.position;
                            this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                            this.fm.overlay = Some(FmOverlay::FavoriteSessionMenu {
                                chat_key: chat_key_menu.clone(),
                            });
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
                );
            }
            items
        };

        let host_btn = |id: &'static str,
                        brand: arcpi_kit::OsBrandIcon,
                        label: &'static str,
                        section_id: SidebarSectionId| {
            make_rail_btn(
                SharedString::from(id),
                format!("{label} · 展开侧栏"),
                false,
                arcpi_kit::components::os_icon(brand, 16.0).into_any_element(),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.sidebar_collapsed = false;
                if let Some(sec) = this
                    .fm
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == section_id)
                {
                    sec.expanded = true;
                }
                cx.notify();
            }))
        };

        div()
            .relative()
            .w(px(RAIL_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .gap(px(S_2))
            .pt(px(S_4))
            .pb(px(PAPER_GAP))
            .bg(palette.frame())
            .child(
                div()
                    .id("rail-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(S_2))
                    .child(
                        make_rail_btn(
                            SharedString::from("rail-new-chat"),
                            "新建对话".to_owned(),
                            false,
                            icon(LucideIcon::Plus, 16.0, text_muted).into_any_element(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.open_new_chat_tab(None);
                            cx.notify();
                        })),
                    )
                    .child(
                        make_rail_btn(
                            SharedString::from("rail-search"),
                            "搜索项目与会话".to_owned(),
                            search_open,
                            icon(
                                LucideIcon::Search,
                                16.0,
                                if search_open { text_hi } else { text_muted },
                            )
                            .into_any_element(),
                        )
                        .on_click(cx.listener(
                            |this, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let pos = ev.position();
                                let same_open =
                                    matches!(this.fm.overlay, Some(FmOverlay::SidebarSearchPopup));
                                if same_open {
                                    this.fm.overlay = None;
                                    this.fm.menu_anchor = None;
                                } else {
                                    this.fm.menu_anchor =
                                        Some((f32::from(pos.x), f32::from(pos.y)));
                                    this.fm.overlay = Some(FmOverlay::SidebarSearchPopup);
                                    this.fm.sidebar_search.set_value("");
                                    this.fm.sidebar_search_selected = 0;
                                }
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        make_rail_btn(
                            SharedString::from("rail-home"),
                            "主页".to_owned(),
                            home_active,
                            icon(
                                LucideIcon::House,
                                16.0,
                                if home_active { text_hi } else { text_muted },
                            )
                            .into_any_element(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.navigate_current("主页");
                            cx.notify();
                        })),
                    )
                    .child({
                        let usage_active = !in_settings && cur == "用量";
                        make_rail_btn(
                            SharedString::from("rail-usage"),
                            "用量".to_owned(),
                            usage_active,
                            icon(
                                LucideIcon::ChartColumn,
                                16.0,
                                if usage_active { text_hi } else { text_muted },
                            )
                            .into_any_element(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.navigate_current("用量");
                            this.spawn_usage_scan(false, cx);
                            cx.notify();
                        }))
                    })
                    .when(has_favs, |el| el.child(rail_divider()).children(fav_items))
                    .child(rail_divider())
                    .child(host_btn(
                        "rail-pc",
                        arcpi_kit::OsBrandIcon::Windows,
                        "此电脑",
                        SidebarSectionId::ThisPc,
                    ))
                    .when(has_wsl, |el| {
                        el.child(host_btn(
                            "rail-wsl",
                            arcpi_kit::OsBrandIcon::Linux,
                            "WSL",
                            SidebarSectionId::Wsl,
                        ))
                    }),
            )
            .child(self.render_sidebar_splitter(true, RAIL_W, &palette, cx))
            .child(
                make_rail_btn(
                    SharedString::from("rail-settings"),
                    "设置".to_owned(),
                    in_settings,
                    icon(
                        LucideIcon::Settings,
                        16.0,
                        if in_settings { text_hi } else { text_muted },
                    )
                    .into_any_element(),
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.fm.settings_open {
                        this.fm.settings_open = false;
                    } else {
                        this.fm.open_settings_page();
                    }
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
                    .flex()
                    .items_center()
                    .when(self.fm.sidebar_collapsed, |el| el.justify_center())
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.pl(px(S_12)).pr(px(S_8)).justify_between()
                    })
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
                                .tooltip({
                                    let tip = if self.fm.sidebar_collapsed {
                                        "展开侧边栏"
                                    } else {
                                        "收起侧边栏"
                                    };
                                    move |_window, cx| {
                                        crate::components::tooltip_view(cx, tip, palette)
                                    }
                                })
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
                el.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pr(px(S_8))
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(self.render_tab_strip(true, palette, cx)),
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
