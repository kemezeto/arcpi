//! `shell.rs` 拆分模块：sidebar（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    /// 展开态左侧导航栏（默认 248px，支持拖动调宽；拖低于最小阈值自动收起为图标轨）。
    pub(crate) fn render_sidebar(
        &self,
        sidebar_w: f32,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let sections: Vec<SidebarSectionConfig> = self
            .fm
            .sidebar_sections
            .iter()
            .filter(|s| s.visible)
            .cloned()
            .collect();
        let hover_bg = palette.wash();
        let text_hi = palette.text();

        div()
            .relative()
            .w(px(sidebar_w))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .justify_between()
            .pl(px(S_12))
            .pr(px(S_8))
            .pt(px(S_4))
            .pb(px(S_12))
            .bg(palette.frame())
            .child(self.render_sidebar_splitter(true, sidebar_w, &palette, cx))
            .child(
                div().flex().flex_col().gap(px(S_2)).children(
                    sections
                        .iter()
                        .enumerate()
                        .map(|(i, sec)| self.render_sidebar_section(i, sec, palette, cx)),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sidebar-settings-btn")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .justify_between()
                            .bg(if self.fm.settings_open {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if self.fm.settings_open {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!self.fm.settings_open, |el| {
                                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.open_settings_page();
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_8))
                                    .child(icon(
                                        LucideIcon::Settings,
                                        16.0,
                                        if self.fm.settings_open {
                                            palette.signal()
                                        } else {
                                            palette.text_muted()
                                        },
                                    ))
                                    .child("设置"),
                            )
                            .child(keycap("Ctrl+T", &palette)),
                    ),
            )
    }
    pub(crate) fn render_sidebar_section(
        &self,
        _idx: usize,
        sec: &SidebarSectionConfig,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur = self.fm.current_path();
        let hover_bg = palette.wash();
        match sec.id {
            SidebarSectionId::Home => div()
                .id("sec-home")
                .h(px(H_ROW_SIDE))
                .px(px(S_8))
                .rounded(px(R_ROW))
                .flex()
                .items_center()
                .gap(px(S_8))
                .bg(if cur == "主页" {
                    palette.selection()
                } else {
                    palette.clear().into()
                })
                .text_size(px(FS_14))
                .text_color(if cur == "主页" {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .when(cur != "主页", |el| el.hover(move |s| s.bg(hover_bg)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.navigate_current("主页");
                    cx.notify();
                }))
                .child(icon(
                    LucideIcon::House,
                    16.0,
                    if cur == "主页" {
                        palette.signal()
                    } else {
                        palette.text_muted()
                    },
                ))
                .child("主页")
                .into_any_element(),
            SidebarSectionId::Favorites => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sec-fav-hdr")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .text_size(px(FS_14))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(s) = this
                                    .fm
                                    .sidebar_sections
                                    .iter_mut()
                                    .find(|x| x.id == SidebarSectionId::Favorites)
                                {
                                    s.expanded = !s.expanded;
                                }
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::Pin, 15.0, palette.text_muted()))
                            .child("常用"),
                    )
                    .when(sec.expanded, |el| {
                        let mut tiles: Vec<(String, String, Rgba)> = vec![
                            (
                                "fav-proj-1".to_owned(),
                                "项目1".to_owned(),
                                palette.fav_desktop,
                            ),
                            (
                                "fav-proj-2".to_owned(),
                                "项目2".to_owned(),
                                palette.fav_downloads,
                            ),
                            (
                                "fav-proj-3".to_owned(),
                                "项目3".to_owned(),
                                palette.fav_docs,
                            ),
                            (
                                "fav-proj-4".to_owned(),
                                "项目4".to_owned(),
                                palette.fav_pictures,
                            ),
                            (
                                "fav-proj-5".to_owned(),
                                "项目5".to_owned(),
                                palette.fav_music,
                            ),
                            (
                                "fav-proj-6".to_owned(),
                                "项目6".to_owned(),
                                palette.fav_videos,
                            ),
                        ];
                        for p in self.fm.global_pinned_projects() {
                            tiles.push((format!("fav-pin-{}", p.id), p.name, palette.signal()));
                        }
                        let rows: Vec<Vec<(String, String, Rgba)>> =
                            tiles.chunks(3).map(|chunk| chunk.to_vec()).collect();
                        el.child(div().flex().flex_col().gap(px(S_4)).children(
                            rows.into_iter().map(|row| {
                                let pad = 3usize.saturating_sub(row.len());
                                div()
                                    .flex()
                                    .gap(px(S_4))
                                    .children(row.into_iter().map(|(id, label, color)| {
                                        self.fav_tile_dyn(id, label, color, palette, cx)
                                    }))
                                    .children((0..pad).map(|_| div().flex_1()))
                            }),
                        ))
                    })
                    .into_any_element()
            }
            SidebarSectionId::Bot => self
                .sidebar_link("sec-bot", LucideIcon::Bot, "bot", "bot", false, palette, cx)
                .into_any_element(),
            SidebarSectionId::ThisPc => self
                .render_host_section(HostKind::ThisPc, sec.expanded, palette, cx)
                .into_any_element(),
            SidebarSectionId::Wsl => self
                .render_host_section(HostKind::Wsl, sec.expanded, palette, cx)
                .into_any_element(),
        }
    }
    /// 全局主机区块（`此电脑` / `WSL`）：顶层无箭头，右侧包含「排序」与「打开项目」两个按钮。
    pub(crate) fn render_host_section(
        &self,
        host: HostKind,
        expanded: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let hover_bg = palette.wash();
        let text_hi = palette.text();
        let host_label = host.label();
        let host_brand = match host {
            HostKind::ThisPc => arcpi_kit::OsBrandIcon::Windows,
            HostKind::Wsl => arcpi_kit::OsBrandIcon::Linux,
        };
        let is_active = cur_path == host_label;
        let sort_mode = self.fm.host_sort_mode(host);
        let projects = self.fm.visible_host_projects(host);
        let id_prefix = match host {
            HostKind::ThisPc => "pc",
            HostKind::Wsl => "wsl",
        };

        div()
            .flex()
            .flex_col()
            .gap(px(S_2))
            .when(host == HostKind::ThisPc, |el| el.child(side_rule(&palette)))
            // 顶层主机行（无箭头）+ 右侧 2 个按钮：排序、打开项目
            .child(
                div()
                    .h(px(H_ROW_SIDE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_2))
                    .child(
                        div()
                            .id(SharedString::from(format!("sec-{id_prefix}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_active {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_active {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_active, |el| {
                                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = this
                                    .fm
                                    .sidebar_sections
                                    .iter_mut()
                                    .find(|x| x.id == host.section_id())
                                {
                                    s.expanded = !s.expanded;
                                }
                                this.fm.show_last_chat_or_new();
                                cx.notify();
                            }))
                            .child(arcpi_kit::components::os_icon(
                                host_brand,
                                15.0,
                                if is_active {
                                    palette.signal()
                                } else {
                                    host_brand.brand_color(&palette)
                                },
                            ))
                            .child(host_label),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_2))
                            .child(
                                icon_button(
                                    format!("host-sort-{id_prefix}"),
                                    LucideIcon::ArrowUpDown,
                                    IconButtonSize::Compact,
                                    matches!(
                                        self.fm.overlay,
                                        Some(FmOverlay::HostSortMenu { host: h }) if h == host
                                    ),
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position();
                                        let same_open = matches!(
                                            this.fm.overlay,
                                            Some(FmOverlay::HostSortMenu { host: h }) if h == host
                                        );
                                        if same_open {
                                            this.fm.overlay = None;
                                            this.fm.menu_anchor = None;
                                        } else {
                                            this.fm.menu_anchor =
                                                Some((f32::from(pos.x), f32::from(pos.y)));
                                            this.fm.overlay =
                                                Some(FmOverlay::HostSortMenu { host });
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    format!("host-add-{id_prefix}"),
                                    LucideIcon::FolderPlus,
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.open_project_picker(host, cx);
                                    },
                                )),
                            ),
                    ),
            )
            // 展开的项目列表（每行左侧带箭头 + 拖动手柄，右侧放「置顶 + ···」）
            .when(expanded, |el| {
                el.children(projects.into_iter().map(|proj| {
                    let proj_id = proj.id;
                    let proj_name: SharedString = proj.name.clone().into();
                    let is_proj_active = cur_path == proj.path || cur_path == proj.name;
                    let menu_open = matches!(
                        self.fm.overlay,
                        Some(FmOverlay::ProjectMenu { project_id, .. }) if project_id == proj_id
                    );
                    let row_group: SharedString = format!("proj-row-{proj_id}").into();
                    let drag_payload = DraggedHostProject {
                        host,
                        id: proj_id,
                        name: proj_name.clone(),
                    };

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .id(SharedString::from(format!("host-proj-{proj_id}")))
                                .group(row_group.clone())
                                .h(px(28.0))
                                .pl(px(S_8))
                                .pr(px(S_4))
                                .rounded(px(R_ROW))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_2))
                                .bg(if is_proj_active {
                                    palette.selection()
                                } else {
                                    palette.clear().into()
                                })
                                .text_size(px(FS_14))
                                .text_color(if is_proj_active {
                                    palette.text()
                                } else {
                                    palette.text_muted()
                                })
                                .cursor_pointer()
                                .when(!is_proj_active, |el| {
                                    el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                })
                                .on_drag(drag_payload, |dragged, _, _, cx| {
                                    cx.new(|_| DragProjectGhost {
                                        label: dragged.name.clone(),
                                    })
                                })
                                .on_drop(cx.listener(
                                    move |this, dragged: &DraggedHostProject, _, cx| {
                                        if dragged.host == host {
                                            this.fm.reorder_host_project(host, dragged.id, proj_id);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.toggle_host_project_expand(proj_id);
                                    this.fm.show_last_chat_or_new();
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(sort_mode == ProjectSortMode::Manual, |el| {
                                            el.child(
                                                div()
                                                    .flex_none()
                                                    .invisible()
                                                    .group_hover(row_group.clone(), |s| s.visible())
                                                    .child(icon(
                                                        LucideIcon::GripVertical,
                                                        12.0,
                                                        palette.text_disabled(),
                                                    )),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "host-proj-arrow-{proj_id}"
                                                )))
                                                .size(px(18.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .flex_none()
                                                .items_center()
                                                .justify_center()
                                                .hover(move |s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.toggle_host_project_expand(proj_id);
                                                    cx.notify();
                                                }))
                                                .child(icon(
                                                    if proj.expanded {
                                                        LucideIcon::ChevronDown
                                                    } else {
                                                        LucideIcon::ChevronRight
                                                    },
                                                    12.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                        .child(if proj.expanded {
                                            render_folder_open_icon(&palette, 15.0)
                                                .into_any_element()
                                        } else {
                                            render_folder_icon(&palette, 15.0, false)
                                                .into_any_element()
                                        })
                                        .child(div().ml(px(S_6)).truncate().child(proj_name)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(!menu_open, |el| {
                                            el.invisible()
                                                .group_hover(row_group.clone(), |s| s.visible())
                                        })
                                        .child(
                                            icon_button(
                                                format!("proj-more-{proj_id}"),
                                                LucideIcon::Ellipsis,
                                                IconButtonSize::Small,
                                                menu_open,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(
                                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        let same_open = matches!(
                                                            this.fm.overlay,
                                                            Some(FmOverlay::ProjectMenu {
                                                                project_id,
                                                                ..
                                                            }) if project_id == proj_id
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
                                                                Some(FmOverlay::ProjectMenu {
                                                                    project_id: proj_id,
                                                                    sort_submenu_open: false,
                                                                });
                                                        }
                                                        cx.notify();
                                                    },
                                                ),
                                            ),
                                        )
                                        .child(
                                            icon_button(
                                                format!("proj-new-sess-{proj_id}"),
                                                LucideIcon::Plus,
                                                IconButtonSize::Small,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.open_new_chat_tab(Some(proj_id));
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .when(proj.expanded, |el| {
                            let sessions = FmState::visible_sessions_for(&proj);
                            el.children(sessions.into_iter().map(|sess| {
                                let sess_id = sess.id;
                                let target = FmState::session_chat_key(
                                    &proj.name,
                                    &sess.title,
                                    sess.db_session_id.as_ref(),
                                );
                                let is_sess_active = !self.fm.settings_open
                                    && self.fm.active_tab().chat_key() == target;
                                let waiting_approval = self
                                    .fm
                                    .chat_threads
                                    .get(&target)
                                    .is_some_and(|t| !t.pending_approvals.is_empty());
                                let proj_name_tab = proj.name.clone();
                                let sess_title_tab = sess.title.clone();
                                let sess_agent_tab = sess.agent.clone();
                                let sess_db_id_tab = sess.db_session_id.clone();
                                let sess_menu_open = matches!(
                                    self.fm.overlay,
                                    Some(FmOverlay::SessionMenu {
                                        project_id,
                                        session_id,
                                    }) if project_id == proj_id && session_id == sess_id
                                );
                                let sess_group: SharedString =
                                    format!("sess-row-{proj_id}-{sess_id}").into();
                                let lower = sess.agent.to_lowercase();
                                let agent_color = if lower.contains("claude") {
                                    rgb(0xd97757)
                                } else if lower.contains("pi") {
                                    rgb(0xa78bfa)
                                } else {
                                    palette.text_muted()
                                };
                                let drag_session = DraggedSession {
                                    project_name: proj_name_tab.clone(),
                                    title: sess_title_tab.clone(),
                                    agent: sess_agent_tab.clone(),
                                    db_session_id: sess_db_id_tab.clone(),
                                };
                                div()
                                    .id(SharedString::from(format!(
                                        "host-sess-{proj_id}-{sess_id}"
                                    )))
                                    .role(gpui::Role::ListItem)
                                    .aria_label(sess.title.clone())
                                    .aria_selected(is_sess_active)
                                    .group(sess_group.clone())
                                    .on_drag(drag_session, |dragged, _, _, cx| {
                                        cx.new(|_| DragSessionGhost {
                                            label: dragged.title.clone().into(),
                                        })
                                    })
                                    .h(px(26.0))
                                    .pl(px(30.0))
                                    .pr(px(S_4))
                                    .rounded(px(R_ROW))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(S_4))
                                    .bg(if is_sess_active {
                                        palette.selection()
                                    } else {
                                        palette.clear().into()
                                    })
                                    .text_size(px(FS_13))
                                    .text_color(if sess.archived {
                                        palette.text_disabled()
                                    } else if is_sess_active {
                                        palette.text()
                                    } else {
                                        palette.text_subtle()
                                    })
                                    .cursor_pointer()
                                    .when(!is_sess_active, |el| {
                                        el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(db_id) = sess_db_id_tab.clone() {
                                            this.open_persisted_session(
                                                &proj_name_tab,
                                                &sess_title_tab,
                                                &sess_agent_tab,
                                                &db_id,
                                                cx,
                                            );
                                        } else {
                                            this.fm.open_session_tab(
                                                &proj_name_tab,
                                                &sess_title_tab,
                                                &sess_agent_tab,
                                            );
                                            this.nav_open_spring.snap_to(0.0);
                                            this.spawn_git_probe_if_needed(cx);
                                            cx.notify();
                                        }
                                    }))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_6))
                                            .overflow_hidden()
                                            .when(waiting_approval, |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_none()
                                                        .bg(palette.signal()),
                                                )
                                            })
                                            .child(
                                                svg()
                                                    .path(agent_icon_path(&sess.agent))
                                                    .size(px(13.0))
                                                    .flex_none()
                                                    .text_color(agent_color),
                                            )
                                            .child(div().truncate().child(sess.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .gap(px(S_2))
                                            .when(!sess_menu_open, |el| {
                                                el.invisible()
                                                    .group_hover(sess_group, |s| s.visible())
                                            })
                                            .child(
                                                icon_button(
                                                    format!("sess-more-{sess_id}"),
                                                    LucideIcon::Ellipsis,
                                                    IconButtonSize::Small,
                                                    sess_menu_open,
                                                    true,
                                                    &palette,
                                                )
                                                .on_click(cx.listener(
                                                    move |this, ev: &gpui::ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        let pos = ev.position();
                                                        let same_open = matches!(
                                                            this.fm.overlay,
                                                            Some(FmOverlay::SessionMenu {
                                                                project_id,
                                                                session_id,
                                                            }) if project_id == proj_id
                                                                && session_id == sess_id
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
                                                                Some(FmOverlay::SessionMenu {
                                                                    project_id: proj_id,
                                                                    session_id: sess_id,
                                                                });
                                                        }
                                                        cx.notify();
                                                    },
                                                )),
                                            )
                                            .child(
                                                icon_button(
                                                    format!("sess-pin-{sess_id}"),
                                                    LucideIcon::Pin,
                                                    IconButtonSize::Small,
                                                    sess.pinned,
                                                    true,
                                                    &palette,
                                                )
                                                .when(sess.pinned, |b| {
                                                    b.text_color(palette.signal())
                                                })
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.toggle_session_pin_persisted(
                                                        proj_id, sess_id,
                                                    );
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                            }))
                        })
                }))
            })
    }
}
