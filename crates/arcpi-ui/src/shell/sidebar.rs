//! `shell.rs` 拆分模块：sidebar（由 ADR-012 记录）。

use super::*;
use crate::components::animated_pulse_dot;
use crate::fm_state::HostProject;
use crate::sidebar_model::{
    navigation_item_at, project_matches_query, project_status_summary, project_visible,
    session_key_matches, session_matches, session_status_for, SidebarFilter, SidebarNavItem,
};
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
    /// 全局主机区块（`此电脑` / `WSL`）：顶层无箭头，右侧包含「排序」与「打开项目」两个按钮。
    pub(crate) fn render_host_section(
        &self,
        host: HostKind,
        expanded: bool,
        palette: FmPalette,
        keyboard_selected: Option<&SidebarNavItem>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        self.render_host_section_inner(host, None, expanded, palette, keyboard_selected, cx)
    }

    /// 统一主机区块渲染（ADR-028 D8）：本机、WSL 与远端主机 100% 共享同一套侧栏交互与视觉。
    pub(crate) fn render_host_section_inner(
        &self,
        host: HostKind,
        remote_peer: Option<&arcpi_host::RemotePeerView>,
        expanded: bool,
        palette: FmPalette,
        keyboard_selected: Option<&SidebarNavItem>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let text_hi = palette.text();
        let is_remote = remote_peer.is_some();
        let remote_host_id = remote_peer.map(|p| p.record.host_id.clone());
        let remote_host_id_toggle = remote_host_id.clone();
        let remote_host_id_refresh = remote_host_id.clone();
        let host_label: String = match remote_peer {
            Some(peer) => peer.record.name.clone(),
            None => host.label().to_owned(),
        };
        let host_brand: Option<arcpi_kit::OsBrandIcon> = match remote_peer {
            Some(peer) => match peer.record.os.trim().to_ascii_lowercase().as_str() {
                "windows" => Some(arcpi_kit::OsBrandIcon::Windows),
                "linux" => Some(arcpi_kit::OsBrandIcon::Linux),
                _ => None,
            },
            None => Some(match host {
                HostKind::ThisPc => arcpi_kit::OsBrandIcon::Windows,
                HostKind::Wsl => arcpi_kit::OsBrandIcon::Linux,
            }),
        };
        let is_active = !is_remote && cur_path == host_label;
        let sort_mode = self.fm.host_sort_mode(host);
        let search_query = String::new();
        let sidebar_filter = SidebarFilter::All;
        let keyboard_selected = if is_remote { None } else { keyboard_selected };
        let projects: Vec<&HostProject> = match remote_peer {
            Some(peer) => self
                .fm
                .visible_remote_host_projects(&peer.record.host_id)
                .into_iter()
                .filter(|project| project_visible(&self.fm, project, &search_query, sidebar_filter))
                .collect(),
            None => self
                .fm
                .visible_host_projects(host)
                .into_iter()
                .filter(|project| {
                    crate::host_registry::project_matches_host_filter(
                        &self.fm.sidebar_host_filter,
                        project,
                    ) && project_visible(&self.fm, project, &search_query, sidebar_filter)
                })
                .collect(),
        };
        let id_prefix: String = match remote_peer {
            Some(peer) => format!("remote-{}", peer.record.host_id),
            None => match host {
                HostKind::ThisPc => "pc".to_owned(),
                HostKind::Wsl => "wsl".to_owned(),
            },
        };
        let show_online_dot =
            remote_peer.is_some_and(|peer| peer.status == arcpi_host::RemotePeerStatus::Online);
        let show_offline_dot =
            remote_peer.is_some_and(|peer| peer.status != arcpi_host::RemotePeerStatus::Online);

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
                    .child({
                        let host_key = format!("sidebar-host-{id_prefix}");
                        let host_probe = self.sidebar_probe(&host_key);
                        let host_probe_draw = host_probe.clone();
                        let host_root = self.sidebar_root_probe.clone();
                        div()
                            .id(SharedString::from(format!("sec-{id_prefix}")))
                            .relative()
                            .child(Self::sidebar_probe_canvas(host_probe_draw))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered {
                                    if is_active {
                                        this.sidebar_glide.clear();
                                    } else if let (Some(r), Some(rt)) =
                                        (host_probe.get(), host_root.get())
                                    {
                                        this.sidebar_glide.point_at(
                                            host_key.clone(),
                                            r[1] - rt[1],
                                            r[3],
                                        );
                                    }
                                    cx.notify();
                                }
                            }))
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
                            .when(!is_active, |el| el.hover(move |s| s.text_color(text_hi)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(ref rid) = remote_host_id_toggle {
                                    if !this.fm.collapsed_remote_peers.insert(rid.clone()) {
                                        this.fm.collapsed_remote_peers.remove(rid);
                                    }
                                    cx.notify();
                                    return;
                                }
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
                            .child(icon(
                                if expanded {
                                    LucideIcon::ChevronDown
                                } else {
                                    LucideIcon::ChevronRight
                                },
                                12.0,
                                palette.text_subtle(),
                            ))
                            .child(match host_brand {
                                Some(b) => arcpi_kit::components::os_icon(b, 15.0).into_any_element(),
                                None => icon(LucideIcon::Globe, 14.0, palette.text_muted())
                                    .into_any_element(),
                            })
                            .child(div().truncate().child(host_label))
                            .when(show_online_dot, |el| {
                                el.child(
                                    div()
                                        .size(px(6.0))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(palette.success),
                                )
                            })
                            .when(show_offline_dot, |el| {
                                el.child(
                                    div()
                                        .size(px(6.0))
                                        .flex_none()
                                        .rounded_full()
                                        .bg(palette.text_disabled()),
                                )
                            })
                    })
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_2))
                            .when(!is_remote, |el| {
                                el.child(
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
                                        LucideIcon::FolderInput,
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
                                )
                            })
                            .when_some(remote_host_id_refresh, |el, rid| {
                                el.child(
                                    icon_button(
                                        format!("host-refresh-{id_prefix}"),
                                        LucideIcon::RefreshCw,
                                        IconButtonSize::Compact,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.refresh_remote_peer(&rid, cx);
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            // 展开的项目列表（每行左侧带箭头 + 拖动手柄，右侧放「置顶 + ···」）
            .when(expanded && projects.is_empty(), |el| {
                let empty_key = format!("sidebar-empty-proj-{id_prefix}");
                let empty_probe = self.sidebar_probe(&empty_key);
                let empty_probe_draw = empty_probe.clone();
                let empty_root = self.sidebar_root_probe.clone();
                el.child(
                    div()
                        .id(SharedString::from(format!("host-empty-{id_prefix}")))
                        .relative()
                        .child(Self::sidebar_probe_canvas(empty_probe_draw))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                if let (Some(r), Some(rt)) = (empty_probe.get(), empty_root.get()) {
                                    this.sidebar_glide.point_at(
                                        empty_key.clone(),
                                        r[1] - rt[1],
                                        r[3],
                                    );
                                }
                                cx.notify();
                            }
                        }))
                        .h(px(26.0))
                        .pl(px(28.0))
                        .pr(px(S_8))
                        .rounded(px(R_ROW))
                        .flex()
                        .items_center()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .cursor_pointer()
                        .hover(move |s| s.text_color(text_hi))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !is_remote {
                                this.open_project_picker(host, cx);
                            }
                        }))
                        .child(if is_remote {
                            "暂无远程项目 · 点击刷新"
                        } else {
                            "暂无项目 · 打开目录"
                        }),
                )
            })
            .when(expanded, |el| {
                el.children(projects.into_iter().map(|proj| {
                    let proj_id = proj.id;
                    let proj_name: SharedString = proj.name.clone().into();
                    let is_proj_active = cur_path == proj.path || cur_path == proj.name;
                    let is_proj_keyboard = keyboard_selected
                        == Some(&SidebarNavItem::Project {
                            host,
                            project_id: proj_id,
                        });
                    let menu_open = matches!(
                        self.fm.overlay,
                        Some(FmOverlay::ProjectMenu { project_id, .. }) if project_id == proj_id
                    );
                    let row_group: SharedString = format!("proj-row-{proj_id}").into();
                    let status_summary = project_status_summary(&self.fm, proj);
                    let glide_key = format!("sidebar-proj-{proj_id}");
                    let glide_probe = self.sidebar_probe(&glide_key);
                    let glide_probe_draw = glide_probe.clone();
                    let glide_root = self.sidebar_root_probe.clone();
                    let sidebar_glide = self.sidebar_glide.snapshot();
                    let proj_action_opacity = match (glide_probe.get(), glide_root.get()) {
                        (Some(row), Some(root)) => crate::glide_fill::glide_row_action_opacity(
                            sidebar_glide.0,
                            sidebar_glide.1,
                            sidebar_glide.2,
                            row[1] - root[1],
                            row[3],
                        ),
                        _ => 0.0,
                    };
                    let drag_payload = DraggedHostProject {
                        host,
                        id: proj_id,
                        name: proj_name.clone(),
                    };
                    let proj_tip = format!("{} · {}", proj_name, proj.path);

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .id(SharedString::from(format!("host-proj-{proj_id}")))
                                .group(row_group.clone())
                                .tooltip(move |_window, cx| {
                                    crate::components::tooltip_view(cx, proj_tip.clone(), palette)
                                })
                                .relative()
                                .child(Self::sidebar_probe_canvas(glide_probe_draw))
                                .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                    if *hovered {
                                        if is_proj_active {
                                            this.sidebar_glide.clear();
                                        } else if let (Some(row), Some(root)) =
                                            (glide_probe.get(), glide_root.get())
                                        {
                                            this.sidebar_glide.point_at(
                                                glide_key.clone(),
                                                row[1] - root[1],
                                                row[3],
                                            );
                                        }
                                        cx.notify();
                                    }
                                }))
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
                                } else if is_proj_keyboard {
                                    palette.wash_strong()
                                } else {
                                    palette.clear().into()
                                })
                                .text_size(px(FS_14))
                                .text_color(if is_proj_active || is_proj_keyboard {
                                    palette.text()
                                } else {
                                    palette.text_muted()
                                })
                                .cursor_pointer()
                                .when(!is_proj_active, |el| {
                                    el.hover(move |s| s.text_color(text_hi))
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
                                .on_mouse_down(
                                    MouseButton::Right,
                                    cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                        cx.stop_propagation();
                                        let pos = ev.position;
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        this.fm.overlay = Some(FmOverlay::ProjectMenu {
                                            project_id: proj_id,
                                            sort_submenu_open: false,
                                        });
                                        cx.notify();
                                    }),
                                )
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
                                                    .when(is_proj_active, |d| {
                                                        d.invisible()
                                                            .group_hover(row_group.clone(), |s| {
                                                                s.visible()
                                                            })
                                                    })
                                                    .when(!is_proj_active, |d| {
                                                        d.when(proj_action_opacity <= 0.01, |x| {
                                                            x.invisible()
                                                        })
                                                        .when(proj_action_opacity > 0.01, |x| {
                                                            x.opacity(proj_action_opacity)
                                                        })
                                                    })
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
                                        .child(div().ml(px(S_6)).truncate().child(proj_name))
                                        .when(proj.pinned_local || proj.pinned_global, |el| {
                                            el.child(div().flex_none().ml(px(S_4)).child(icon(
                                                LucideIcon::Pin,
                                                11.0,
                                                if proj.pinned_global {
                                                    palette.signal()
                                                } else {
                                                    palette.text_subtle()
                                                },
                                            )))
                                        })
                                        .when(status_summary.any(), |el| {
                                            el.child(
                                                div()
                                                    .flex()
                                                    .flex_none()
                                                    .items_center()
                                                    .gap(px(3.0))
                                                    .ml(px(S_4))
                                                    .when(status_summary.approval > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .size(px(5.0))
                                                                .rounded_full()
                                                                .bg(palette.signal()),
                                                        )
                                                    })
                                                    .when(status_summary.running > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .size(px(5.0))
                                                                .rounded_full()
                                                                .bg(palette.success),
                                                        )
                                                    })
                                                    .when(status_summary.error > 0, |el| {
                                                        el.child(
                                                            div()
                                                                .size(px(5.0))
                                                                .rounded_full()
                                                                .bg(palette.danger),
                                                        )
                                                    }),
                                            )
                                        }),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(!menu_open, |el| {
                                            el.when(is_proj_active, |d| {
                                                d.invisible()
                                                    .group_hover(row_group.clone(), |s| s.visible())
                                            })
                                            .when(
                                                !is_proj_active,
                                                |d| {
                                                    d.when(proj_action_opacity <= 0.01, |x| {
                                                        x.invisible()
                                                    })
                                                    .when(proj_action_opacity > 0.01, |x| {
                                                        x.opacity(proj_action_opacity)
                                                    })
                                                },
                                            )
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
                            let show_all_sessions = (search_query.is_empty()
                                && sidebar_filter == SidebarFilter::All)
                                || (project_matches_query(proj, &search_query)
                                    && sidebar_filter == SidebarFilter::All);
                            let sessions: Vec<&crate::fm_state::ProjectSession> =
                                FmState::visible_sessions_for(proj)
                                    .into_iter()
                                    .filter(|session| {
                                        show_all_sessions
                                            || session_matches(
                                                &self.fm,
                                                proj,
                                                session,
                                                &search_query,
                                                sidebar_filter,
                                            )
                                    })
                                    .collect();
                            let no_sessions = sessions.is_empty();
                            el.when(no_sessions, |el| {
                                let empty_key = format!("sidebar-empty-sess-{proj_id}");
                                let empty_probe = self.sidebar_probe(&empty_key);
                                let empty_probe_draw = empty_probe.clone();
                                let empty_root = self.sidebar_root_probe.clone();
                                el.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "proj-empty-sess-{proj_id}"
                                        )))
                                        .relative()
                                        .child(Self::sidebar_probe_canvas(empty_probe_draw))
                                        .on_hover(cx.listener(
                                            move |this, hovered: &bool, _, cx| {
                                                if *hovered {
                                                    if let (Some(r), Some(rt)) =
                                                        (empty_probe.get(), empty_root.get())
                                                    {
                                                        this.sidebar_glide.point_at(
                                                            empty_key.clone(),
                                                            r[1] - rt[1],
                                                            r[3],
                                                        );
                                                    }
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .h(px(24.0))
                                        .pl(px(30.0))
                                        .pr(px(S_8))
                                        .rounded(px(R_ROW))
                                        .flex()
                                        .items_center()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .cursor_pointer()
                                        .hover(move |s| s.text_color(text_hi))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm.open_new_chat_tab(Some(proj_id));
                                            cx.notify();
                                        }))
                                        .child("暂无会话 · 点击新建"),
                                )
                            })
                            .children(sessions.into_iter().map(|sess| {
                                let sess_id = sess.id;
                                let is_sess_active = !self.fm.settings_open
                                    && session_key_matches(
                                        &proj.name,
                                        &sess.title,
                                        sess.db_session_id.as_ref(),
                                        self.fm.active_tab().chat_key(),
                                    );
                                let status = session_status_for(&self.fm, proj, sess);
                                let is_sess_keyboard = keyboard_selected
                                    == Some(&SidebarNavItem::Session {
                                        project_id: proj_id,
                                        session_id: sess_id,
                                    });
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
                                let drag_session = DraggedSession {
                                    project_name: proj_name_tab.clone(),
                                    title: sess_title_tab.clone(),
                                    agent: sess_agent_tab.clone(),
                                    db_session_id: sess_db_id_tab.clone(),
                                };
                                let sess_tip = format!("{} · {}", sess.title, sess.agent);
                                let glide_key = format!("sidebar-sess-{proj_id}-{sess_id}");
                                let glide_probe = self.sidebar_probe(&glide_key);
                                let glide_probe_draw = glide_probe.clone();
                                let glide_root = self.sidebar_root_probe.clone();
                                let sidebar_glide = self.sidebar_glide.snapshot();
                                let sess_action_opacity =
                                    match (glide_probe.get(), glide_root.get()) {
                                        (Some(row), Some(root)) => {
                                            crate::glide_fill::glide_row_action_opacity(
                                                sidebar_glide.0,
                                                sidebar_glide.1,
                                                sidebar_glide.2,
                                                row[1] - root[1],
                                                row[3],
                                            )
                                        }
                                        _ => 0.0,
                                    };
                                div()
                                    .id(SharedString::from(format!(
                                        "host-sess-{proj_id}-{sess_id}"
                                    )))
                                    .role(gpui::Role::ListItem)
                                    .aria_label(sess.title.clone())
                                    .aria_selected(is_sess_active)
                                    .group(sess_group.clone())
                                    .tooltip(move |_window, cx| {
                                        crate::components::tooltip_view(
                                            cx,
                                            sess_tip.clone(),
                                            palette,
                                        )
                                    })
                                    .relative()
                                    .child(Self::sidebar_probe_canvas(glide_probe_draw))
                                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                        if *hovered {
                                            if is_sess_active {
                                                this.sidebar_glide.clear();
                                            } else if let (Some(row), Some(root)) =
                                                (glide_probe.get(), glide_root.get())
                                            {
                                                this.sidebar_glide.point_at(
                                                    glide_key.clone(),
                                                    row[1] - root[1],
                                                    row[3],
                                                );
                                            }
                                            cx.notify();
                                        }
                                    }))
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
                                    } else if is_sess_keyboard {
                                        palette.wash_strong()
                                    } else {
                                        palette.clear().into()
                                    })
                                    .text_size(px(FS_13))
                                    .text_color(if sess.archived {
                                        palette.text_disabled()
                                    } else if is_sess_active || is_sess_keyboard {
                                        palette.text()
                                    } else {
                                        palette.text_subtle()
                                    })
                                    .cursor_pointer()
                                    .when(!is_sess_active, |el| {
                                        el.hover(move |s| s.text_color(text_hi))
                                    })
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                            cx.stop_propagation();
                                            let pos = ev.position;
                                            this.fm.menu_anchor =
                                                Some((f32::from(pos.x), f32::from(pos.y)));
                                            this.fm.overlay = Some(FmOverlay::SessionMenu {
                                                project_id: proj_id,
                                                session_id: sess_id,
                                            });
                                            cx.notify();
                                        }),
                                    )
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
                                            .when(status.approval, |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_none()
                                                        .bg(palette.signal()),
                                                )
                                            })
                                            .when(status.running, |el| {
                                                el.child(animated_pulse_dot(
                                                    format!("sidebar-run-{proj_id}-{sess_id}"),
                                                    6.0,
                                                    palette.success,
                                                ))
                                            })
                                            .when(status.error, |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_none()
                                                        .bg(palette.danger),
                                                )
                                            })
                                            .child(crate::components::agent_icon(
                                                &sess.agent,
                                                13.0,
                                                &palette,
                                            ))
                                            .child(div().truncate().child(sess.title.clone())),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .gap(px(S_2))
                                            .child(
                                                div()
                                                    .when(!sess_menu_open, |el| {
                                                        el.when(is_sess_active, |d| {
                                                            d.invisible().group_hover(
                                                                sess_group.clone(),
                                                                |s| s.visible(),
                                                            )
                                                        })
                                                        .when(!is_sess_active, |d| {
                                                            d.when(
                                                                sess_action_opacity <= 0.01,
                                                                |x| x.invisible(),
                                                            )
                                                            .when(
                                                                sess_action_opacity > 0.01,
                                                                |x| x.opacity(sess_action_opacity),
                                                            )
                                                        })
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
                                                            move |this,
                                                                  ev: &gpui::ClickEvent,
                                                                  _,
                                                                  cx| {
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
                                                                    this.fm.overlay = Some(
                                                                        FmOverlay::SessionMenu {
                                                                            project_id: proj_id,
                                                                            session_id: sess_id,
                                                                        },
                                                                    );
                                                                }
                                                                cx.notify();
                                                            },
                                                        )),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .when(!sess.pinned && !sess_menu_open, |el| {
                                                        el.when(is_sess_active, |d| {
                                                            d.invisible()
                                                                .group_hover(sess_group, |s| {
                                                                    s.visible()
                                                                })
                                                        })
                                                        .when(!is_sess_active, |d| {
                                                            d.when(
                                                                sess_action_opacity <= 0.01,
                                                                |x| x.invisible(),
                                                            )
                                                            .when(
                                                                sess_action_opacity > 0.01,
                                                                |x| x.opacity(sess_action_opacity),
                                                            )
                                                        })
                                                    })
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
                                                        .on_click(cx.listener(
                                                            move |this, _, _, cx| {
                                                                cx.stop_propagation();
                                                                this.toggle_session_pin_persisted(
                                                                    proj_id, sess_id,
                                                                );
                                                                cx.notify();
                                                            },
                                                        )),
                                                    ),
                                            ),
                                    )
                            }))
                        })
                }))
            })
    }
}
