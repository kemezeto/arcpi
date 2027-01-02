//! `sidebar.rs` 拆分模块：主机区块渲染（本机 / WSL / 远端统一渲染）。

use super::*;
use crate::components::animated_pulse_dot;
use crate::fm_state::HostProject;
use crate::sidebar_model::{
    project_matches_query, project_status_summary, project_visible, session_key_matches,
    session_matches, session_status_for, SidebarFilter, SidebarNavItem,
};

impl ArcPiShell {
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
        let remote_host_id_empty = remote_host_id.clone();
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
                            if let Some(ref rid) = remote_host_id_empty {
                                this.refresh_remote_peer(rid, cx);
                            } else if !is_remote {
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
                        palette,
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
                                        palette: dragged.palette,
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
                                    palette,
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
                                            palette: dragged.palette,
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
