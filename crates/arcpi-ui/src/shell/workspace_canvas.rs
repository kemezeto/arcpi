//! `workspace.rs` 拆分模块：工作区画布渲染与启动目录打开逻辑。

use super::*;

impl ArcPiShell {
    fn workspace_probe_canvas(root: SidebarRectProbe, width: Rc<Cell<f32>>) -> AnyElement {
        canvas(
            move |bounds, _w, _cx| {
                width.set(f32::from(bounds.size.width));
                root.set(Some([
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

    /// 异步刷新指定窗格目录（后台读取，完成后更新缓存并重绘）。
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn render_pane_canvas(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        (focused, is_secondary): (bool, bool),
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let pane = if is_secondary { 1 } else { 0 };
        let scroll_handle = if is_secondary {
            self.workspace_secondary_scroll.clone()
        } else {
            self.workspace_primary_scroll.clone()
        };
        {
            let mut paths = self.workspace_scroll_paths.borrow_mut();
            let stored = if is_secondary {
                &mut paths.1
            } else {
                &mut paths.0
            };
            if stored.as_str() != path {
                *stored = path.to_owned();
                scroll_handle.set_offset(point(px(0.0), px(0.0)));
            }
        }
        let glide_frame = self.workspace_glide_frames[pane].get();
        let pane_width_now = self.workspace_pane_widths[pane].get();
        let (glide_left, glide_right) = match prefs.view {
            ViewMode::Details | ViewMode::Grid | ViewMode::Tiles => (LIST_INSET, LIST_INSET),
            ViewMode::Compact => (S_12, S_12),
            ViewMode::Columns => (S_8, (pane_width_now - 260.0 + S_8).max(S_8)),
            ViewMode::Architecture => (S_12, S_12),
        };
        let root_probe = self.workspace_root_probes[pane].clone();
        let width_probe = self.workspace_pane_widths[pane].clone();
        let row_probes: Vec<SidebarRectProbe> = {
            let mut map = self.workspace_row_probes[pane].borrow_mut();
            (0..entries.len())
                .map(|i| map.entry(i).or_default().clone())
                .collect()
        };
        let selected_entry = selected
            .and_then(|name| entries.iter().find(|e| e.name == name))
            .cloned();
        let column_children = if prefs.view == ViewMode::Columns {
            selected_entry
                .as_ref()
                .filter(|entry| entry.is_dir)
                .and_then(|entry| self.fm.cached_entries_for_display(&entry.full_path()))
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_context = cx.entity().clone();
        let entity_sort = cx.entity().clone();
        let entity_nav = cx.entity().clone();
        let entity_hover = cx.entity().clone();
        let entity_resize = cx.entity().clone();

        let on_select = move |name: String, _: &mut Window, cx: &mut gpui::App| {
            entity_sel.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.fm.set_workspace_selected(Some(name));
                this.fm.search_focused = false;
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
                    this.fm.set_workspace_selected(Some(entry.name.clone()));
                    this.fm.menu_anchor = Some((x, y));
                    this.fm.overlay = Some(FmOverlay::FileEntryMenu { entry, x, y });
                    cx.notify();
                });
            };
        let on_hover = Rc::new(
            move |idx: usize, hovered: bool, _w: &mut Window, cx: &mut gpui::App| {
                entity_hover.update(cx, |this, cx| {
                    this.workspace_row_hover(is_secondary, idx, hovered, cx);
                });
            },
        );
        let on_column_resize = Rc::new(
            move |field: SortField,
                  start_x: f32,
                  start_w: f32,
                  _w: &mut Window,
                  cx: &mut gpui::App| {
                entity_resize.update(cx, |this, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.column_drag = Some(ColumnDrag {
                        field,
                        start_x,
                        start_w,
                        secondary: is_secondary,
                    });
                    this.fm.search_focused = false;
                    cx.notify();
                });
            },
        );
        let view_height = self.workspace_root_probes[pane]
            .get()
            .map(|rect| rect[3])
            .unwrap_or(600.0);
        let view_ctx = crate::fm_views::WorkspaceViewContext {
            scroll_handle,
            view_height,
            row_probes,
            hover: on_hover,
            column_resize: on_column_resize,
            column_children,
        };

        let is_home = path == "主页";
        let is_extensions = path == "拓展";
        let is_usage = path == "用量";
        let is_this_pc = path == "此电脑";
        let is_wsl = path == "WSL";
        let is_bot = path == "bot";
        let is_place = is_home || is_extensions || is_usage || is_this_pc || is_wsl || is_bot;
        let dir_state = self.fm.dir_ui_state(path);
        let has_cache = self.fm.cached_entries_for_display(path).is_some();
        let query = self.fm.search_query.value.trim().to_owned();
        let search_active = !query.is_empty()
            && (if self.fm.dual_pane_enabled {
                (is_secondary && self.fm.focused_secondary)
                    || (!is_secondary && !self.fm.focused_secondary)
            } else {
                !is_secondary
            });
        let search_loading = if search_active && self.fm.search_include_subfolders && !is_place {
            let key = FmState::workspace_search_key(
                path,
                &query,
                true,
                self.fm.search_folders_only,
                self.fm.show_hidden,
            );
            let ready = self
                .fm
                .search_cache
                .borrow()
                .get(path)
                .is_some_and(|(cached_key, _)| cached_key == &key);
            !ready
        } else {
            false
        };

        let home_projects: Vec<crate::workspace_places::HomeProject> = if is_home {
            self.fm
                .host_projects
                .iter()
                .filter(|p| !p.archived)
                .map(|p| crate::workspace_places::HomeProject {
                    name: p.name.clone(),
                    path: p.path.clone(),
                    is_wsl: p.host == HostKind::Wsl,
                    pinned: p.pinned_local || p.pinned_global,
                })
                .collect()
        } else {
            Vec::new()
        };
        let recent_sessions: Vec<crate::workspace_places::HomeRecentSession> = if is_home {
            let mut items: Vec<(u64, crate::workspace_places::HomeRecentSession)> = self
                .fm
                .host_projects
                .iter()
                .filter(|p| !p.archived)
                .flat_map(|project| {
                    project
                        .sessions
                        .iter()
                        .filter(|s| !s.archived)
                        .map(move |session| {
                            (
                                session.active_rank,
                                crate::workspace_places::HomeRecentSession {
                                    project_id: project.id,
                                    session_id: session.id,
                                    title: session.title.clone(),
                                    project_name: project.name.clone(),
                                    agent: session.agent.clone(),
                                },
                            )
                        })
                })
                .collect();
            items.sort_by_key(|(rank, _)| std::cmp::Reverse(*rank));
            items
                .into_iter()
                .take(6)
                .map(|(_, session)| session)
                .collect()
        } else {
            Vec::new()
        };
        let entity_home_session = cx.entity().clone();
        let on_home_session =
            move |project_id: u64, session_id: u64, _w: &mut Window, cx: &mut gpui::App| {
                entity_home_session.update(cx, |this, cx| {
                    let item = crate::sidebar_model::SidebarNavItem::Session {
                        project_id,
                        session_id,
                    };
                    this.activate_sidebar_nav_item(&item, cx);
                });
            };
        let wsl_projects: Vec<crate::workspace_places::HomeProject> = if is_wsl {
            self.fm
                .host_projects
                .iter()
                .filter(|p| !p.archived && p.host == HostKind::Wsl)
                .map(|p| crate::workspace_places::HomeProject {
                    name: p.name.clone(),
                    path: p.path.clone(),
                    is_wsl: true,
                    pinned: p.pinned_local || p.pinned_global,
                })
                .collect()
        } else {
            Vec::new()
        };
        let drives = if is_this_pc {
            crate::workspace_places::local_drives()
        } else {
            Vec::new()
        };
        let need_env_meta = is_home || is_wsl || is_bot;
        let profiles = if need_env_meta {
            self.fm.profiles.clone()
        } else {
            Vec::new()
        };
        let distros = if need_env_meta {
            self.fm.wsl_distros.clone()
        } else {
            Vec::new()
        };
        let wsl_loading = self.fm.wsl_distros_loading;
        let wsl_error = if need_env_meta {
            self.fm.wsl_distros_error.clone()
        } else {
            None
        };
        let on_nav_home = on_nav.clone();
        let entity_arch_nav = cx.entity().clone();
        let arch_path = path.to_owned();
        let on_arch_nav = move |target: String, _w: &mut Window, cx: &mut gpui::App| {
            entity_arch_nav.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                let _ = &arch_path;
                this.fm.navigate_current(target);
                cx.notify();
            });
        };
        let entity_arch_open = cx.entity().clone();
        let on_arch_open = move |full_path: String, _w: &mut Window, cx: &mut gpui::App| {
            entity_arch_open.update(cx, |this, cx| {
                this.open_right_panel_file_preview(full_path, cx);
            });
        };
        let entity_arch_details = cx.entity().clone();
        let on_arch_details = move |_w: &mut Window, cx: &mut gpui::App| {
            entity_arch_details.update(cx, |this, cx| {
                let path = this.fm.focused_workspace_path();
                this.fm.prefs_mut(&path).view = ViewMode::Details;
                this.fm.toast = Some(ToastNotice {
                    message: "已切换为文件列表视图".to_owned(),
                    can_undo: false,
                });
                cx.notify();
            });
        };
        let arch_overview = if !is_place && prefs.view == ViewMode::Architecture {
            self.architecture_cache.borrow().get(path).cloned()
        } else {
            None
        };
        let arch_tab = self.architecture_tab;
        let entity_arch_tab = cx.entity().clone();
        let on_arch_tab = move |tab: usize, _w: &mut Window, cx: &mut gpui::App| {
            entity_arch_tab.update(cx, |this, cx| {
                this.architecture_tab = tab.min(2);
                cx.notify();
            });
        };

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.fm.dual_pane_enabled && focused, |el| {
                el.bg(palette.active_paper_tint())
            })
            .child(Self::workspace_probe_canvas(root_probe, width_probe))
            .child(crate::glide_fill::render_glide_fill_layer_x(
                glide_frame.0,
                glide_frame.1,
                glide_frame.2,
                glide_left,
                glide_right,
                palette.wash(),
            ))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(!is_place && prefs.view == ViewMode::Architecture, |el| {
                if let Some(overview) = arch_overview.clone() {
                    el.child(crate::workspace_architecture::render_architecture_view(
                        id_prefix,
                        &overview,
                        arch_tab,
                        &palette,
                        on_arch_nav.clone(),
                        on_arch_open.clone(),
                        on_arch_details.clone(),
                        on_arch_tab.clone(),
                    ))
                } else {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::WorkflowGraph, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在分析项目架构…"),
                            ),
                    )
                }
            })
            .when(is_home, |el| {
                let onboarding_card =
                    crate::onboarding_ui::render_home_checklist_card(&self.fm, &palette, cx);
                el.child(crate::workspace_places::render_home_view(
                    id_prefix,
                    &home_projects,
                    &recent_sessions,
                    &profiles,
                    &distros,
                    onboarding_card,
                    &palette,
                    on_nav_home.clone(),
                    on_home_session.clone(),
                ))
            })
            .when(is_this_pc, |el| {
                el.child(crate::workspace_places::render_this_pc_view(
                    id_prefix,
                    &drives,
                    &palette,
                    on_nav.clone(),
                ))
            })
            .when(is_extensions, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-extensions-scroll")))
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(S_24))
                        .child(div().w_full().max_w(px(1080.0)).mx_auto().child(
                            crate::extensions_page::render_extensions_page(
                                &self.fm, &palette, window, cx,
                            ),
                        )),
                )
            })
            .when(is_usage, |el| {
                el.child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-usage-scroll")))
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scroll()
                        .p(px(S_24))
                        .child(div().w_full().max_w(px(1080.0)).mx_auto().child(
                            crate::usage_dashboard::render_usage_dashboard(
                                &self.fm,
                                &self.usage_state,
                                &palette,
                                true,
                                cx,
                            ),
                        )),
                )
            })
            .when(is_wsl, |el| {
                let entity_probe = cx.entity().clone();
                el.child(crate::workspace_places::render_wsl_place_view(
                    id_prefix,
                    &distros,
                    &wsl_projects,
                    wsl_loading,
                    wsl_error.as_deref(),
                    &palette,
                    on_nav.clone(),
                    move |_w, cx| {
                        entity_probe.update(cx, |this, cx| {
                            this.refresh_wsl_distros(cx);
                        });
                    },
                ))
            })
            .when(is_bot, |el| {
                let entity_settings = cx.entity().clone();
                let entity_install = cx.entity().clone();
                el.child(crate::workspace_places::render_bot_place_view(
                    id_prefix,
                    &profiles,
                    &palette,
                    move |_w, cx| {
                        entity_settings.update(cx, |this, cx| {
                            this.fm.open_settings_page();
                            this.fm.settings.active = crate::fm_state::SettingsCategory::Agents;
                            cx.notify();
                        });
                    },
                    move |kind, profile_id, _w, cx| {
                        entity_install.update(cx, |this, cx| {
                            this.open_agent_install_guide(kind, profile_id, None, cx);
                        });
                    },
                ))
            })
            .when(!is_place && dir_state.error.is_some(), |el| {
                let msg = dir_state.error.clone().unwrap_or_default();
                el.child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(S_12))
                        .px(px(S_24))
                        .child(icon(LucideIcon::Info, 24.0, palette.text_subtle()))
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("无法读取此目录"),
                        )
                        .child(
                            div()
                                .max_w(px(320.0))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child(msg),
                        )
                        .child(
                            button(
                                format!("{id_prefix}-dir-retry"),
                                "重试",
                                Some(LucideIcon::RefreshCw),
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.focused_secondary = is_secondary;
                                    this.refresh_workspace_dir(is_secondary, cx);
                                },
                            )),
                        ),
                )
            })
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && !has_cache,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::Folder, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在读取目录…"),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && has_cache
                    && entries.is_empty()
                    && search_loading,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .child(icon(LucideIcon::Search, 24.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_subtle())
                                    .child("正在搜索子目录…"),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && prefs.view != ViewMode::Architecture
                    && dir_state.error.is_none()
                    && has_cache
                    && entries.is_empty()
                    && !search_loading,
                |el| {
                    el.child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .gap(px(S_8))
                            .px(px(S_24))
                            .child(icon(
                                if search_active {
                                    LucideIcon::Search
                                } else {
                                    LucideIcon::Folder
                                },
                                24.0,
                                palette.text_subtle(),
                            ))
                            .child(
                                div()
                                    .text_size(px(FS_14))
                                    .text_color(palette.text_muted())
                                    .child(if search_active {
                                        format!("没有匹配“{query}”的项目")
                                    } else {
                                        "此目录为空".to_owned()
                                    }),
                            ),
                    )
                },
            )
            .when(
                !is_place
                    && dir_state.error.is_none()
                    && has_cache
                    && !entries.is_empty()
                    && prefs.view == ViewMode::Details,
                |el| {
                    el.child(render_details_view(
                        id_prefix,
                        entries,
                        &prefs,
                        selected,
                        focused,
                        &palette,
                        &view_ctx,
                        on_select.clone(),
                        on_open.clone(),
                        on_context.clone(),
                        on_sort,
                    ))
                },
            )
            .when(
                !is_place
                    && dir_state.error.is_none()
                    && has_cache
                    && !entries.is_empty()
                    && prefs.view != ViewMode::Details
                    && prefs.view != ViewMode::Architecture,
                |el| {
                    el.child(render_alt_view(
                        id_prefix, prefs.view, entries, selected, focused, &palette, &view_ctx,
                        on_select, on_open, on_context,
                    ))
                },
            )
    }

    /// 命令行启动时传入目录参数（如 `arcpi .`），自动加入并聚焦对应项目的新对话页。
    pub fn open_startup_project_path(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let raw = path.to_string_lossy();
        let cleaned = arcpi_contract::strip_windows_extended_prefix(&raw);
        if cleaned.trim().is_empty() {
            return;
        }
        let host = HostKind::for_project_path(&cleaned);
        if let Some(pid) = self.add_project_persisted(host, cleaned) {
            self.fm.open_new_chat_tab(Some(pid));
            self.persist_ui_state_if_dirty();
            cx.notify();
        }
    }
}
