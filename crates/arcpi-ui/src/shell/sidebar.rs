//! `shell.rs` 拆分模块：sidebar（由 ADR-012 记录）。

use super::*;
use crate::sidebar_model::{navigation_item_at, SidebarNavItem};
use crate::theme::FS_11;

impl ArcPiShell {
    pub(crate) fn sidebar_probe(&self, key: &str) -> SidebarRectProbe {
        self.sidebar_row_probes
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone()
    }

    pub(crate) fn sidebar_probe_canvas(probe: SidebarRectProbe) -> AnyElement {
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
        .size_full()
        .into_any_element()
    }

    pub(crate) fn render_sidebar_search_popup(
        &self,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let query = self.fm.sidebar_search.value.clone();
        let results = crate::sidebar_model::search_results(&self.fm, &query);
        let selected = self
            .fm
            .sidebar_search_selected
            .min(results.len().saturating_sub(1));
        let rows: Vec<AnyElement> = if results.is_empty() {
            vec![div()
                .px(px(S_12))
                .py(px(S_12))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("未找到匹配的项目或会话")
                .into_any_element()]
        } else {
            results
                .into_iter()
                .enumerate()
                .map(|(idx, result)| {
                    let is_selected = idx == selected;
                    let item = match &result {
                        crate::sidebar_model::SidebarSearchResult::Project { host, project_id } => {
                            crate::sidebar_model::SidebarNavItem::Project {
                                host: *host,
                                project_id: *project_id,
                            }
                        }
                        crate::sidebar_model::SidebarSearchResult::Session {
                            project_id,
                            session_id,
                        } => crate::sidebar_model::SidebarNavItem::Session {
                            project_id: *project_id,
                            session_id: *session_id,
                        },
                    };
                    let (glyph, title, subtitle) = match &result {
                        crate::sidebar_model::SidebarSearchResult::Project {
                            project_id, ..
                        } => {
                            let project = self
                                .fm
                                .host_projects
                                .iter()
                                .find(|project| project.id == *project_id);
                            (
                                LucideIcon::Folder,
                                project.map(|p| p.name.clone()).unwrap_or_default(),
                                project.map(|p| p.path.clone()).unwrap_or_default(),
                            )
                        }
                        crate::sidebar_model::SidebarSearchResult::Session {
                            project_id,
                            session_id,
                        } => {
                            let project = self
                                .fm
                                .host_projects
                                .iter()
                                .find(|project| project.id == *project_id);
                            let session = project
                                .and_then(|p| p.sessions.iter().find(|s| s.id == *session_id));
                            (
                                LucideIcon::MessageSquare,
                                session.map(|s| s.title.clone()).unwrap_or_default(),
                                format!(
                                    "{} · {}",
                                    session.map(|s| s.agent.as_str()).unwrap_or(""),
                                    project.map(|p| p.name.as_str()).unwrap_or("")
                                ),
                            )
                        }
                    };
                    div()
                        .id(SharedString::from(format!("sidebar-search-result-{idx}")))
                        .px(px(S_8))
                        .py(px(6.0))
                        .rounded(px(R_8))
                        .bg(if is_selected {
                            palette.selection()
                        } else {
                            palette.clear().into()
                        })
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.sidebar_search_selected = idx;
                            this.activate_sidebar_nav_item(&item, cx);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.fm.sidebar_search.set_value("");
                            cx.notify();
                        }))
                        .child(icon(glyph, 14.0, palette.text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.0))
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text())
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child(subtitle),
                                ),
                        )
                        .into_any_element()
                })
                .collect()
        };
        menu_surface(440.0, palette)
            .child(
                div()
                    .h(px(34.0))
                    .px(px(S_8))
                    .mx(px(S_4))
                    .my(px(S_4))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .border_1()
                    .border_color(palette.signal_line())
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_13))
                            .text_color(if query.is_empty() {
                                palette.text_subtle()
                            } else {
                                palette.text()
                            })
                            .child(if query.is_empty() {
                                "搜索项目或会话…".to_owned()
                            } else {
                                format!("{query}|")
                            }),
                    )
                    .child(keycap("Esc", palette)),
            )
            .child(
                div()
                    .id("sidebar-search-results")
                    .max_h(px(300.0))
                    .overflow_y_scroll()
                    .p(px(S_4))
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(rows),
            )
            .into_any_element()
    }

    pub(crate) fn activate_sidebar_nav_item(
        &mut self,
        item: &SidebarNavItem,
        cx: &mut Context<Self>,
    ) {
        match item {
            SidebarNavItem::Home => {
                self.fm.navigate_current("主页");
            }
            SidebarNavItem::Host(host) => {
                let section_id = host.section_id();
                if let Some(section) = self
                    .fm
                    .sidebar_sections
                    .iter_mut()
                    .find(|section| section.id == section_id)
                {
                    section.expanded = !section.expanded;
                }
                self.fm.show_last_chat_or_new();
            }
            SidebarNavItem::Project { project_id, .. } => {
                self.fm.toggle_host_project_expand(*project_id);
                self.fm.show_last_chat_or_new();
            }
            SidebarNavItem::Session {
                project_id,
                session_id,
            } => {
                let Some(project) = self
                    .fm
                    .host_projects
                    .iter()
                    .find(|project| project.id == *project_id)
                    .cloned()
                else {
                    return;
                };
                let Some(session) = project
                    .sessions
                    .iter()
                    .find(|session| session.id == *session_id)
                    .cloned()
                else {
                    return;
                };
                if let Some(db_id) = session.db_session_id.clone() {
                    self.open_persisted_session(
                        &project.name,
                        &session.title,
                        &session.agent,
                        &db_id,
                        cx,
                    );
                } else {
                    self.fm
                        .open_session_tab(&project.name, &session.title, &session.agent);
                    self.nav_open_spring.snap_to(0.0);
                    self.spawn_git_probe_if_needed(cx);
                }
            }
        }
        cx.notify();
    }

    /// 展开态左侧导航栏（默认 248px，支持拖动调宽；拖低于最小阈值自动收起为图标轨）。
    pub(crate) fn render_sidebar(
        &self,
        sidebar_w: f32,
        palette: FmPalette,
        glide: (f32, f32, f32),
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
        let list_w = (sidebar_w - S_12 - S_8).max(120.0);
        let keyboard_selected = if self.fm.sidebar_keyboard_active {
            navigation_item_at(&self.fm, self.fm.sidebar_nav_index)
        } else {
            None
        };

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
            .child(Self::sidebar_probe_canvas(self.sidebar_root_probe.clone()))
            .child(crate::glide_fill::render_glide_fill_layer_x(
                glide.0, glide.1, glide.2, S_12, S_8, hover_bg,
            ))
            .child(self.render_sidebar_splitter(true, sidebar_w, &palette, cx))
            .child(self.render_sidebar_host_switcher(palette, cx))
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            this.sidebar_glide.clear();
                            cx.notify();
                        }
                    }))
                    .children(sections.iter().enumerate().map(|(i, sec)| {
                        self.render_sidebar_section(
                            i,
                            sec,
                            list_w,
                            palette,
                            keyboard_selected.as_ref(),
                            cx,
                        )
                    }))
                    .children(
                        self.fm
                            .remote_peers
                            .iter()
                            .filter(|peer| {
                                crate::host_registry::remote_peer_section_visible(
                                    &self.fm.sidebar_host_filter,
                                    peer,
                                )
                            })
                            .map(|peer| {
                                let expanded = !self
                                    .fm
                                    .collapsed_remote_peers
                                    .contains(&peer.record.host_id);
                                self.render_host_section_inner(
                                    HostKind::ThisPc,
                                    Some(peer),
                                    expanded,
                                    palette,
                                    keyboard_selected.as_ref(),
                                    cx,
                                )
                            }),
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
                            ),
                    ),
            )
    }
    pub(crate) fn render_sidebar_section(
        &self,
        _idx: usize,
        sec: &SidebarSectionConfig,
        list_w: f32,
        palette: FmPalette,
        keyboard_selected: Option<&SidebarNavItem>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur = self.fm.current_path();
        let text_hi = palette.text();
        let glide_root = self.sidebar_root_probe.clone();
        match sec.id {
            SidebarSectionId::Home => {
                let is_home = cur == "主页";
                let is_extensions = cur == "拓展";
                let is_usage = cur == "用量";
                let home_probe = self.sidebar_probe("sidebar-home");
                let home_probe_draw = home_probe.clone();
                let ext_probe = self.sidebar_probe("sidebar-extensions");
                let ext_probe_draw = ext_probe.clone();
                let usage_probe = self.sidebar_probe("sidebar-usage");
                let usage_probe_draw = usage_probe.clone();
                let home_root = glide_root.clone();
                let ext_root = glide_root.clone();
                let usage_root = glide_root;
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .child(
                        div()
                            .id("sec-home")
                            .relative()
                            .child(Self::sidebar_probe_canvas(home_probe_draw))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    if is_home {
                                        this.sidebar_glide.clear();
                                    } else if let (Some(r), Some(rt)) =
                                        (home_probe.get(), home_root.get())
                                    {
                                        this.sidebar_glide.point_at(
                                            "sidebar-home",
                                            r[1] - rt[1],
                                            r[3],
                                        );
                                    }
                                    cx.notify();
                                }
                            }))
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_home {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_home {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_home, |el| el.hover(move |s| s.text_color(text_hi)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.navigate_current("主页");
                                cx.notify();
                            }))
                            .child(icon(
                                LucideIcon::House,
                                16.0,
                                if is_home {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child("主页"),
                    )
                    .child(
                        div()
                            .id("sec-extensions")
                            .relative()
                            .child(Self::sidebar_probe_canvas(ext_probe_draw))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    if is_extensions {
                                        this.sidebar_glide.clear();
                                    } else if let (Some(r), Some(rt)) =
                                        (ext_probe.get(), ext_root.get())
                                    {
                                        this.sidebar_glide.point_at(
                                            "sidebar-extensions",
                                            r[1] - rt[1],
                                            r[3],
                                        );
                                    }
                                    cx.notify();
                                }
                            }))
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_extensions {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_extensions {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_extensions, |el| {
                                el.hover(move |s| s.text_color(text_hi))
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.onboarding.explored_extensions_or_remote = true;
                                this.fm.navigate_current("拓展");
                                if !this.fm.settings.extensions.loaded {
                                    this.refresh_extensions_overview(cx);
                                }
                                cx.notify();
                            }))
                            .child(icon(
                                LucideIcon::ListPlus,
                                16.0,
                                if is_extensions {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child("拓展"),
                    )
                    .child(
                        div()
                            .id("sec-usage")
                            .relative()
                            .child(Self::sidebar_probe_canvas(usage_probe_draw))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    if is_usage {
                                        this.sidebar_glide.clear();
                                    } else if let (Some(r), Some(rt)) =
                                        (usage_probe.get(), usage_root.get())
                                    {
                                        this.sidebar_glide.point_at(
                                            "sidebar-usage",
                                            r[1] - rt[1],
                                            r[3],
                                        );
                                    }
                                    cx.notify();
                                }
                            }))
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_usage {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_usage {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_usage, |el| el.hover(move |s| s.text_color(text_hi)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.navigate_current("用量");
                                this.spawn_usage_scan(false, cx);
                                cx.notify();
                            }))
                            .child(icon(
                                LucideIcon::ChartColumn,
                                16.0,
                                if is_usage {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child("用量"),
                    )
                    .into_any_element()
            }
            SidebarSectionId::Favorites => {
                let pinned_projects = self.fm.global_pinned_projects();
                let pinned_sessions = self.fm.pinned_favorite_sessions.clone();
                let is_empty = pinned_projects.is_empty() && pinned_sessions.is_empty();
                let active_chat_key = self.fm.active_tab().chat_key().to_owned();
                let signal_wash = palette.signal_wash();
                let signal_line = palette.signal_line();
                let fav_probe = self.sidebar_probe("sidebar-fav-hdr");
                let fav_probe_draw = fav_probe.clone();
                let fav_root = glide_root;
                div()
                    .id("sec-fav-drop-zone")
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .rounded(px(R_8))
                    .border_1()
                    .border_color(palette.clear())
                    .drag_over::<crate::pinned_favorites::DraggedTopTab>(move |s, _, _, _| {
                        s.bg(signal_wash).border_color(signal_line)
                    })
                    .on_drop(cx.listener(
                        |this, dragged: &crate::pinned_favorites::DraggedTopTab, _, cx| {
                            let added = this.fm.pin_session_to_favorites(dragged.to_pinned());
                            this.fm.toast = Some(ToastNotice {
                                message: if added {
                                    format!("已固定「{}」到常用", dragged.title)
                                } else {
                                    format!("「{}」已在常用中", dragged.title)
                                },
                                can_undo: false,
                            });
                            cx.notify();
                        },
                    ))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sec-fav-hdr")
                            .relative()
                            .child(Self::sidebar_probe_canvas(fav_probe_draw))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    if let (Some(r), Some(rt)) = (fav_probe.get(), fav_root.get()) {
                                        this.sidebar_glide.point_at(
                                            "sidebar-fav-hdr",
                                            r[1] - rt[1],
                                            r[3],
                                        );
                                    }
                                    cx.notify();
                                }
                            }))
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
                    .when(!sec.expanded || is_empty, |el| {
                        self.fav_tile_glide.rest(None);
                        el
                    })
                    .when(sec.expanded && is_empty, |el| {
                        el.child(
                            div()
                                .h(px(30.0))
                                .mx(px(S_4))
                                .mb(px(S_2))
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(FS_12))
                                .text_color(palette.text_disabled())
                                .child("拖入会话标签固定到常用"),
                        )
                    })
                    .when(sec.expanded && !is_empty, |el| {
                        enum FavTileItem {
                            Project(String, String, String, Rgba),
                            Session(crate::pinned_favorites::PinnedFavoriteSession),
                        }
                        let cur_path = self.fm.current_path();
                        let mut tiles: Vec<FavTileItem> =
                            Vec::with_capacity(pinned_projects.len() + pinned_sessions.len());
                        for p in pinned_projects {
                            tiles.push(FavTileItem::Project(
                                format!("fav-pin-{}", p.id),
                                p.name.clone(),
                                p.path.clone(),
                                palette.signal(),
                            ));
                        }
                        for mut s in pinned_sessions {
                            s.title = self.fm.resolved_favorite_session_title(&s);
                            tiles.push(FavTileItem::Session(s));
                        }
                        let active_fav_key: Option<String> =
                            tiles.iter().find_map(|item| match item {
                                FavTileItem::Project(id, label, target_path, _)
                                    if cur_path == *target_path || cur_path == *label =>
                                {
                                    Some(id.clone())
                                }
                                FavTileItem::Session(sess) if active_chat_key == sess.chat_key => {
                                    Some(format!("fav-sess-{}", sess.chat_key))
                                }
                                _ => None,
                            });
                        self.fav_tile_glide.target(active_fav_key.as_deref());
                        self.fav_tile_reorder.frame(cx.has_active_drag());
                        let layout = crate::pinned_favorites::split_fav_tiles(list_w, tiles.len());
                        let per_row = layout.per_row();
                        let tile_w =
                            ((list_w - S_4 * (per_row.saturating_sub(1) as f32)) / per_row as f32)
                                .max(56.0);
                        let rows: Vec<Vec<(usize, FavTileItem)>> = {
                            let mut out = Vec::new();
                            let mut iter = tiles.into_iter().enumerate();
                            loop {
                                let mut chunk = Vec::with_capacity(per_row);
                                for _ in 0..per_row {
                                    if let Some(item) = iter.next() {
                                        chunk.push(item);
                                    } else {
                                        break;
                                    }
                                }
                                if chunk.is_empty() {
                                    break;
                                }
                                out.push(chunk);
                            }
                            out
                        };
                        el.child(
                            div()
                                .id("sec-fav-grid")
                                .relative()
                                .flex()
                                .flex_col()
                                .gap(px(S_4))
                                .on_drop(cx.listener(
                                    |this, drag: &crate::pinned_favorites::DragFavSession, window, cx| {
                                        this.fav_tile_reorder.settle(
                                            drag.chat_key.clone(),
                                            window.mouse_position(),
                                            crate::pinned_favorites::FAV_DRAG_SCALE,
                                        );
                                        this.fav_tile_reorder.end();
                                        this.persist_ui_state_if_dirty();
                                        cx.notify();
                                    },
                                ))
                                .child(self.fav_tile_glide.layer())
                                .children(rows.into_iter().map(|row| {
                                    let pad = per_row.saturating_sub(row.len());
                                    div()
                                        .flex()
                                        .gap(px(S_4))
                                        .children(row.into_iter().map(|(slot_idx, item)| match item {
                                            FavTileItem::Project(id, label, target_path, color) => {
                                                let active =
                                                    cur_path == target_path || cur_path == label;
                                                crate::pinned_favorites::render_fav_project_tile(
                                                    crate::pinned_favorites::FavProjectTile {
                                                        id,
                                                        label,
                                                        target_path,
                                                        icon_color: color,
                                                        is_active: active,
                                                    },
                                                    layout,
                                                    &self.fav_tile_glide,
                                                    palette,
                                                    cx,
                                                )
                                            }
                                            FavTileItem::Session(sess) => {
                                                let active = active_chat_key == sess.chat_key;
                                                crate::pinned_favorites::render_fav_session_tile(
                                                    &sess,
                                                    (slot_idx, tile_w),
                                                    active,
                                                    layout,
                                                    (&self.fav_tile_glide, &self.fav_tile_reorder),
                                                    palette,
                                                    cx,
                                                )
                                            }
                                        }))
                                        .children((0..pad).map(|_| div().flex_1()))
                                })),
                        )
                    })
                    .into_any_element()
            }
            SidebarSectionId::Bot => div().into_any_element(),
            SidebarSectionId::ThisPc => {
                if crate::host_registry::host_section_visible(
                    &self.fm.sidebar_host_filter,
                    HostKind::ThisPc,
                ) {
                    self.render_host_section(
                        HostKind::ThisPc,
                        sec.expanded,
                        palette,
                        keyboard_selected,
                        cx,
                    )
                    .into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            SidebarSectionId::Wsl => {
                let has_wsl = !self.fm.wsl_distros.is_empty()
                    || self
                        .fm
                        .host_projects
                        .iter()
                        .any(|p| p.host == HostKind::Wsl);
                if has_wsl
                    && crate::host_registry::host_section_visible(
                        &self.fm.sidebar_host_filter,
                        HostKind::Wsl,
                    )
                {
                    self.render_host_section(
                        HostKind::Wsl,
                        sec.expanded,
                        palette,
                        keyboard_selected,
                        cx,
                    )
                    .into_any_element()
                } else {
                    div().into_any_element()
                }
            }
        }
    }
}
