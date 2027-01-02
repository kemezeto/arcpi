//! `overlay.rs` 拆分模块：工作区与侧栏右键菜单及弹窗渲染。

use super::*;

impl ArcPiShell {
    pub(super) fn render_workspace_and_sidebar_overlay(
        &self,
        overlay: &FmOverlay,
        cur_path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        palette: FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let content = match overlay {
            FmOverlay::LayoutMenu => menu_surface(204.0, &palette)
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("标签栏位置"),
                )
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .child(render_tab_strip_layout_choices(
                            "pop-tab-place",
                            self.fm.settings.tab_strip_place,
                            &palette,
                            cx,
                        )),
                )
                .into_any_element(),
            FmOverlay::HostSortMenu { host } => {
                let current_mode = self.fm.host_sort_mode(*host);
                let host = *host;
                menu_surface(216.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .child(format!("{} · 项目排序", host.label())),
                    )
                    .children(
                        [ProjectSortMode::Recent, ProjectSortMode::Manual]
                            .into_iter()
                            .map(|mode| {
                                menu_row(
                                    format!("host-sort-opt-{}", mode.label()),
                                    mode.label(),
                                    Some(match mode {
                                        ProjectSortMode::Recent => LucideIcon::ArrowUpDown,
                                        ProjectSortMode::Manual => LucideIcon::GripVertical,
                                    }),
                                    current_mode == mode,
                                    None,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.set_host_sort_mode(host, mode);
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                ))
                            }),
                    )
                    .into_any_element()
            }
            FmOverlay::ProjectMenu {
                project_id,
                sort_submenu_open,
            } => {
                let pid = *project_id;
                let submenu_open = *sort_submenu_open;
                let proj = self.fm.host_project_by_id(pid).cloned();
                let (pinned_local, show_archived, session_sort, proj_name, proj_path) = proj
                    .map(|p| {
                        (
                            p.pinned_local,
                            p.show_archived_sessions,
                            p.session_sort,
                            p.name,
                            p.path,
                        )
                    })
                    .unwrap_or((
                        false,
                        false,
                        SessionSortMode::RecentActive,
                        String::new(),
                        String::new(),
                    ));
                let main_menu = menu_surface(208.0, &palette)
                    .child(
                        menu_row(
                            "pm-new-session",
                            "新建会话",
                            Some(LucideIcon::Plus),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.open_new_chat_tab(Some(pid));
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-open-folder",
                            "打开项目目录",
                            Some(LucideIcon::Folder),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.open_folder_tab(proj_path.clone());
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-edit",
                            "编辑项目",
                            Some(LucideIcon::Pencil),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut input = TextFieldState::new("输入新的项目名称");
                            input.set_max_chars(32);
                            input.set_value(proj_name.clone());
                            this.fm.overlay = Some(FmOverlay::RenameProjectModal {
                                project_id: pid,
                                input,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-pin-local",
                            if pinned_local {
                                "取消置顶项目"
                            } else {
                                "置顶项目"
                            },
                            Some(LucideIcon::Pin),
                            pinned_local,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_pin_local(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .id("pm-sort-row")
                            .h(px(30.0))
                            .px(px(S_8))
                            .rounded(px(8.0))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .bg(if submenu_open {
                                palette.wash_strong()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if submenu_open {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.overlay = Some(FmOverlay::ProjectMenu {
                                    project_id: pid,
                                    sort_submenu_open: !submenu_open,
                                });
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_8))
                                    .child(icon(
                                        LucideIcon::ArrowUpDown,
                                        14.0,
                                        palette.text_subtle(),
                                    ))
                                    .child("排序方式"),
                            )
                            .child(icon(LucideIcon::ChevronRight, 13.0, palette.text_subtle())),
                    )
                    .child(
                        menu_row(
                            "pm-show-archived",
                            "显示已归档",
                            Some(if show_archived {
                                LucideIcon::SquareCheck
                            } else {
                                LucideIcon::Square
                            }),
                            show_archived,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_show_archived(pid);
                            cx.notify();
                        })),
                    )
                    .child(div().h(px(1.0)).my(px(S_4)).bg(palette.line()))
                    .child(
                        menu_row(
                            "pm-archive",
                            "归档项目",
                            Some(LucideIcon::Archive),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.archive_host_project(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-remove",
                            "移出项目",
                            Some(LucideIcon::Trash),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.delete_project_persisted(pid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    );

                div()
                    .flex()
                    .items_start()
                    .gap(px(S_4))
                    .child(main_menu)
                    .when(submenu_open, |el| {
                        el.child(
                            div()
                                .mt(px(90.0))
                                .child(menu_surface(168.0, &palette).children(
                                    SessionSortMode::ALL.into_iter().map(|mode| {
                                        menu_row(
                                            format!("pm-sort-opt-{}", mode.label()),
                                            mode.label(),
                                            None,
                                            session_sort == mode,
                                            None,
                                            &palette,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.fm.set_project_session_sort(pid, mode);
                                                this.fm.overlay = None;
                                                this.fm.menu_anchor = None;
                                                cx.notify();
                                            }),
                                        )
                                    }),
                                )),
                        )
                    })
                    .into_any_element()
            }
            FmOverlay::SessionMenu {
                project_id,
                session_id,
            } => {
                let (pid, sid) = (*project_id, *session_id);
                let sess = self
                    .fm
                    .host_project_by_id(pid)
                    .and_then(|p| p.sessions.iter().find(|s| s.id == sid))
                    .cloned();
                let proj_name_tab = self
                    .fm
                    .host_project_by_id(pid)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                let sess_title_tab = sess.as_ref().map(|s| s.title.clone()).unwrap_or_default();
                let sess_agent_tab = sess.as_ref().map(|s| s.agent.clone()).unwrap_or_default();
                let sess_db_id_tab = sess.as_ref().and_then(|s| s.db_session_id.clone());
                let (pinned, archived, title) = sess
                    .map(|s| (s.pinned, s.archived, s.title))
                    .unwrap_or((false, false, String::new()));
                menu_surface(196.0, &palette)
                    .child(
                        menu_row(
                            "sm-pin",
                            if pinned {
                                "取消置顶"
                            } else {
                                "置顶会话"
                            },
                            Some(LucideIcon::Pin),
                            pinned,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_session_pin_persisted(pid, sid);
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-rename",
                            "重命名",
                            Some(LucideIcon::Pencil),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut input = TextFieldState::new("输入新的会话标题");
                            input.set_value(title.clone());
                            this.fm.overlay = Some(FmOverlay::RenameSessionModal {
                                project_id: pid,
                                session_id: sid,
                                input,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-split",
                            "在右侧分屏打开",
                            Some(LucideIcon::Columns2),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let left_id = this.fm.active_tab().id;
                            let prev_panes = this.fm.tiled_panes.clone();
                            let prev_ratios = this.fm.pane_ratios.clone();
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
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
                            }
                            let new_tab_id = this.fm.active_tab().id;
                            if prev_panes.len() >= 2 {
                                this.fm.tiled_panes = prev_panes;
                                this.fm.pane_ratios = prev_ratios;
                                this.fm.add_pane_tab(new_tab_id);
                            } else {
                                this.fm.start_split_with(left_id, new_tab_id);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-archive",
                            if archived {
                                "取消归档"
                            } else {
                                "归档会话"
                            },
                            Some(LucideIcon::Archive),
                            archived,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_session_archive(pid, sid, cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "sm-delete",
                            "删除会话",
                            Some(LucideIcon::Trash),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.request_session_delete(pid, sid, cx);
                        })),
                    )
                    .into_any_element()
            }
            FmOverlay::RenameSessionModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名会话"),
                )
                .child(input.render_box("重命名会话输入框", &palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rs-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rs-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::RenameSessionModal {
                                    project_id,
                                    session_id,
                                    input,
                                }) = this.fm.overlay.take()
                                {
                                    this.rename_session_persisted(
                                        project_id,
                                        session_id,
                                        input.value,
                                    );
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::RenameRightPanelTabModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名标签"),
                )
                .child(input.render_box("标签名称输入框", &palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rpt-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rpt-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(FmOverlay::RenameRightPanelTabModal {
                                        idx,
                                        input,
                                    }) = this.fm.overlay.take()
                                    {
                                        if let Some(tab) = this.fm.right_panel.tabs.get_mut(idx) {
                                            let title = input.value.trim();
                                            tab.title_override =
                                                (!title.is_empty()).then(|| title.to_owned());
                                        }
                                        cx.notify();
                                    }
                                },
                            )),
                        ),
                )
                .into_any_element(),
            FmOverlay::AddProjectModal { host, input } => {
                if *host == HostKind::Wsl {
                    crate::wsl_browser_ui::render_wsl_folder_dialog(
                        self, input, &palette, window, cx,
                    )
                } else {
                    dialog_surface(DIALOG_W, &palette)
                        .p(px(S_20))
                        .gap(px(S_16))
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("打开项目 · {}", host.label())),
                        )
                        .child(input.render_box("项目路径输入框", &palette, true, window, cx))
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap(px(S_8))
                                .child(
                                    button(
                                        "ap-cancel",
                                        "取消",
                                        None,
                                        ButtonVariant::Standard,
                                        ButtonSize::Regular,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.fm.overlay = None;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        "ap-ok",
                                        "添加项目",
                                        None,
                                        ButtonVariant::Primary,
                                        ButtonSize::Regular,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            if let Some(FmOverlay::AddProjectModal {
                                                host,
                                                input,
                                            }) = this.fm.overlay.take()
                                            {
                                                this.add_project_persisted(host, input.value);
                                                cx.notify();
                                            }
                                        },
                                    )),
                                ),
                        )
                        .into_any_element()
                }
            }
            FmOverlay::RenameProjectModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名项目"),
                )
                .child(input.render_box("重命名项目输入框", &palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rp-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rp-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::RenameProjectModal { project_id, input }) =
                                    this.fm.overlay.take()
                                {
                                    this.rename_project_persisted(project_id, input.value);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::SortMenu => menu_surface(216.0, &palette)
                .children(
                    [
                        SortField::Name,
                        SortField::Modified,
                        SortField::Kind,
                        SortField::Size,
                    ]
                    .into_iter()
                    .map(|f| {
                        let active = prefs.sort_field == f;
                        menu_row(
                            format!("sort-opt-{}", f.label()),
                            format!("按{}排序", f.label()),
                            None,
                            active,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sort(f, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element(),
            FmOverlay::ViewMenu => {
                let path_for_cols = cur_path.to_owned();
                let col_toggle = |id: &'static str,
                                  label: &'static str,
                                  checked: bool,
                                  which: u8,
                                  cx: &mut Context<ArcPiShell>| {
                    let path = path_for_cols.clone();
                    menu_row(
                        id,
                        label,
                        Some(if checked {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        checked,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let prefs = this.fm.prefs_mut(&path);
                        match which {
                            0 => prefs.show_modified_col = !prefs.show_modified_col,
                            1 => prefs.show_kind_col = !prefs.show_kind_col,
                            _ => prefs.show_size_col = !prefs.show_size_col,
                        }
                        this.fm.overlay = None;
                        cx.notify();
                    }))
                    .into_any_element()
                };
                menu_surface(216.0, &palette)
                    .children(
                        [
                            (ViewMode::Details, LucideIcon::List),
                            (ViewMode::Compact, LucideIcon::TextAlignJustify),
                            (ViewMode::Grid, LucideIcon::LayoutGrid),
                            (ViewMode::Columns, LucideIcon::Columns3),
                            (ViewMode::Tiles, LucideIcon::LayoutList),
                            (ViewMode::Architecture, LucideIcon::WorkflowGraph),
                        ]
                        .into_iter()
                        .map(|(m, glyph)| {
                            menu_row(
                                format!("vm-{}", m.label()),
                                m.label(),
                                Some(glyph),
                                prefs.view == m,
                                None,
                                &palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.set_view(m, cx);
                                this.fm.overlay = None;
                                cx.notify();
                            }))
                            .into_any_element()
                        }),
                    )
                    .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
                    .child(col_toggle(
                        "vm-col-modified",
                        "显示修改日期列",
                        prefs.show_modified_col,
                        0,
                        cx,
                    ))
                    .child(col_toggle(
                        "vm-col-kind",
                        "显示类型列",
                        prefs.show_kind_col,
                        1,
                        cx,
                    ))
                    .child(col_toggle(
                        "vm-col-size",
                        "显示大小列",
                        prefs.show_size_col,
                        2,
                        cx,
                    ))
                    .into_any_element()
            }
            FmOverlay::WorkspaceMenu => {
                let secondary_now = self.fm.dual_pane_enabled && self.fm.focused_secondary;
                let prefs_now = prefs.clone();
                let sort_row =
                    |id: &'static str, field: SortField, cx: &mut Context<ArcPiShell>| {
                        let active = prefs_now.sort_field == field;
                        let dir_glyph = if active && prefs_now.sort_dir == SortDir::Desc {
                            LucideIcon::ChevronDown
                        } else if active {
                            LucideIcon::ChevronUp
                        } else {
                            LucideIcon::ArrowUpDown
                        };
                        menu_row(
                            id,
                            format!("按{}排序", field.label()),
                            Some(dir_glyph),
                            active,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sort(field, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                        .into_any_element()
                    };
                let menu = menu_surface(232.0, &palette)
                    .child(
                        menu_row(
                            "wm-new-folder",
                            "新建文件夹",
                            Some(LucideIcon::FolderPlus),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.create_folder(None);
                            let secondary = this.fm.dual_pane_enabled && this.fm.focused_secondary;
                            this.refresh_workspace_dir(secondary, cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "wm-paste-readonly",
                            "粘贴（只读模式不可用）",
                            Some(LucideIcon::ClipboardPaste),
                            false,
                            None,
                            &palette,
                        )
                        .opacity(0.45),
                    )
                    .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("排序"),
                    )
                    .child(sort_row("wm-sort-name", SortField::Name, cx))
                    .child(sort_row("wm-sort-modified", SortField::Modified, cx))
                    .child(sort_row("wm-sort-kind", SortField::Kind, cx))
                    .child(sort_row("wm-sort-size", SortField::Size, cx))
                    .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
                    .child(
                        menu_row(
                            "wm-toggle-hidden",
                            if self.fm.show_hidden {
                                "隐藏隐藏项"
                            } else {
                                "显示隐藏项"
                            },
                            Some(if self.fm.show_hidden {
                                LucideIcon::SquareCheck
                            } else {
                                LucideIcon::Square
                            }),
                            self.fm.show_hidden,
                            Some("Ctrl+H"),
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.show_hidden = !this.fm.show_hidden;
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "wm-refresh",
                            "刷新目录",
                            Some(LucideIcon::RefreshCw),
                            false,
                            Some("F5"),
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.focused_secondary = secondary_now;
                            this.refresh_workspace_dir(secondary_now, cx);
                        })),
                    );
                menu.into_any_element()
            }
            FmOverlay::SearchOptions => menu_surface(256.0, &palette)
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("搜索选项"),
                )
                .child(
                    menu_row(
                        "so-sub",
                        "包含所有子位置",
                        Some(if self.fm.search_include_subfolders {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_include_subfolders,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_include_subfolders = !this.fm.search_include_subfolders;
                        cx.notify();
                    })),
                )
                .child(
                    menu_row(
                        "so-dir",
                        "仅显示文件夹",
                        Some(if self.fm.search_folders_only {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_folders_only,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_folders_only = !this.fm.search_folders_only;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            FmOverlay::FileEntryMenu { entry, .. } => {
                let entry = entry.clone();
                let entry_name = entry.name.clone();
                let full_path = entry.full_path();
                let open_label = if entry.is_dir {
                    "打开目录"
                } else {
                    "快速预览"
                };
                let entry_for_open = entry.clone();
                let path_for_copy = full_path.clone();
                let path_for_files = full_path.clone();
                let path_for_term = full_path.clone();
                menu_surface(244.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .truncate()
                            .child(entry_name),
                    )
                    .child(
                        menu_row(
                            "fctx-open",
                            open_label,
                            Some(LucideIcon::FileText),
                            false,
                            Some("Enter"),
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_entry(entry_for_open.clone(), cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-copy",
                            "复制路径",
                            Some(LucideIcon::ClipboardPaste),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.copy_path_to_clipboard(path_for_copy.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-right-files",
                            "在右侧文件面板打开",
                            Some(LucideIcon::PanelRight),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_path_in_right_files(path_for_files.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-right-term",
                            "在右侧终端打开目录",
                            Some(LucideIcon::Terminal),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.open_path_in_right_terminal(path_for_term.clone(), cx);
                        })),
                    )
                    .child(
                        menu_row(
                            "fctx-refresh",
                            "刷新",
                            Some(LucideIcon::RefreshCw),
                            false,
                            Some("F5"),
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.refresh_active_file_workspace(cx);
                        })),
                    )
                    .into_any_element()
            }
            _ => return None,
        };
        Some(content)
    }
}
