//! `shell.rs` 拆分模块：overlay（由 ADR-012 记录）。

use super::*;

impl ArcPiShell {
    pub(crate) fn render_text_menu(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some((mx, my)) = self.text_menu else {
            return div().into_any_element();
        };
        let has_selection = self
            .active_text_field()
            .is_some_and(|field| field.selected_text().is_some());
        let vp = window.viewport_size();
        let x = mx.clamp(8.0, (f32::from(vp.width) - 144.0).max(8.0));
        let y = my.clamp(8.0, (f32::from(vp.height) - 148.0).max(8.0));
        div()
            .absolute()
            .left(px(x))
            .top(px(y))
            .child(
                menu_surface(136.0, palette)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        menu_row("tm-cut", "剪切", None, false, None, palette)
                            .when(!has_selection, |el| el.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Cut, cx);
                            })),
                    )
                    .child(
                        menu_row("tm-copy", "复制", None, false, None, palette)
                            .when(!has_selection, |el| el.opacity(0.45))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Copy, cx);
                            })),
                    )
                    .child(
                        menu_row("tm-paste", "粘贴", None, false, None, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::Paste, cx);
                            }),
                        ),
                    )
                    .child(
                        menu_row("tm-select-all", "全选", None, false, None, palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.text_menu_action(TextMenuAction::SelectAll, cx);
                            }),
                        ),
                    ),
            )
            .into_any_element()
    }
    pub(crate) fn render_overlay(
        &self,
        window: &Window,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let overlay = self.fm.overlay.as_ref()?;
        let cur_path = self.fm.current_path();
        let prefs = self.fm.prefs_for(&cur_path);
        let viewport = window.viewport_size();
        let viewport_w = f32::from(viewport.width);
        let viewport_h = f32::from(viewport.height);
        let model_metrics = {
            let baseline_y = self
                .composer_probes
                .inner_bar_top
                .get()
                .unwrap_or(viewport_h - 110.0);
            let max_height = (viewport_h - 24.0).max(240.0);
            let available = (baseline_y - 14.0).clamp(240.0, max_height);
            crate::new_chat_popovers::model_menu_metrics(viewport_w, available)
        };

        let content = match overlay {
            FmOverlay::ProfileEditorModal(state) => {
                let kind_label = match state.kind {
                    AgentKind::Claude => "Claude Code",
                    AgentKind::Codex => "Codex",
                    AgentKind::Pi => "Pi",
                };
                let permission_label = match state.permission_mode {
                    PermissionMode::Manual => "手动审批",
                    PermissionMode::AcceptEdits => "自动接受编辑",
                    PermissionMode::ReadOnly => "只读",
                    PermissionMode::Auto => "自动",
                    PermissionMode::FullAccess => "完全访问",
                };
                let title = if state.profile_id.is_some() {
                    "编辑 Agent 模板"
                } else {
                    "新增 Agent 模板"
                };
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_12))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "profiledlg-kind",
                                    format!("类型：{kind_label}"),
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(FmOverlay::ProfileEditorModal(state)) =
                                            &mut this.fm.overlay
                                        {
                                            state.kind = match state.kind {
                                                AgentKind::Claude => AgentKind::Codex,
                                                AgentKind::Codex => AgentKind::Pi,
                                                AgentKind::Pi => AgentKind::Claude,
                                            };
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "profiledlg-perm",
                                    format!("权限：{permission_label}"),
                                    None,
                                    ButtonVariant::Standard,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        if let Some(FmOverlay::ProfileEditorModal(state)) =
                                            &mut this.fm.overlay
                                        {
                                            state.permission_mode = match state.permission_mode {
                                                PermissionMode::Manual => {
                                                    PermissionMode::AcceptEdits
                                                }
                                                PermissionMode::AcceptEdits => {
                                                    PermissionMode::ReadOnly
                                                }
                                                PermissionMode::ReadOnly => PermissionMode::Auto,
                                                PermissionMode::Auto => PermissionMode::FullAccess,
                                                PermissionMode::FullAccess => {
                                                    PermissionMode::Manual
                                                }
                                            };
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(profile_field_row(
                        0,
                        "名称",
                        &state.name,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        1,
                        "可执行文件",
                        &state.executable,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        2,
                        "默认模型（可选）",
                        &state.model,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .child(profile_field_row(
                        3,
                        "附加参数（空格分隔，可选）",
                        &state.extra_args,
                        state.focus,
                        &palette,
                        window,
                        cx,
                    ))
                    .when_some(state.error.clone(), |el, msg| {
                        el.child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.danger)
                                .child(msg),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "profiledlg-cancel",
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
                                    "profiledlg-save",
                                    "保存",
                                    None,
                                    ButtonVariant::Primary,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.save_profile_editor(cx);
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::ConfirmSessionAction {
                project_id,
                session_id,
                action,
            } => {
                let (pid, sid, act) = (*project_id, *session_id, *action);
                let (title, desc) = match act {
                    SessionConfirmAction::Archive => (
                        "归档运行中的会话",
                        "该会话正在运行，将先终止当前进程，再归档会话。",
                    ),
                    SessionConfirmAction::Delete => (
                        "删除运行中的会话",
                        "该会话正在运行，将先终止当前进程，再删除会话。",
                    ),
                };
                dialog_surface(380.0, &palette)
                    .p(px(S_20))
                    .gap(px(S_16))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_muted())
                            .child(desc),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "csa-cancel",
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
                                    "csa-confirm",
                                    "确认",
                                    None,
                                    ButtonVariant::Primary,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        this.fm.menu_anchor = None;
                                        match act {
                                            SessionConfirmAction::Archive => {
                                                this.apply_session_archive(pid, sid)
                                            }
                                            SessionConfirmAction::Delete => {
                                                this.apply_session_delete(pid, sid)
                                            }
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::ApprovalTextInput {
                title,
                secret,
                input,
                ..
            } => {
                let heading = if *secret {
                    "输入密钥/密码"
                } else {
                    "输入回答"
                };
                let input_view: AnyElement = if *secret {
                    // 密钥输入使用掩码显示；键盘输入仍由 active_text_field 路由到 TextFieldState。
                    let masked = "•".repeat(input.value.chars().count());
                    div()
                        .h(px(H_CTL))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(palette.signal_line())
                        .flex()
                        .items_center()
                        .gap(px(2.0))
                        .text_size(px(FS_14))
                        .text_color(palette.text())
                        .child(masked)
                        .child(blinking_caret(
                            "approval-secret-caret",
                            16.0,
                            palette.signal(),
                        ))
                        .into_any_element()
                } else {
                    input
                        .render_box("审批回答输入框", &palette, true, window, cx)
                        .into_any_element()
                };
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_12))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(heading),
                    )
                    .child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_muted())
                            .child(title.clone()),
                    )
                    .child(input_view)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(S_8))
                            .child(
                                button(
                                    "approval-text-cancel",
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
                                    "approval-text-ok",
                                    "确认",
                                    None,
                                    ButtonVariant::Primary,
                                    ButtonSize::Regular,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        let value = match &this.fm.overlay {
                                            Some(FmOverlay::ApprovalTextInput {
                                                input, ..
                                            }) => input.value.trim().to_owned(),
                                            _ => return,
                                        };
                                        if value.is_empty() {
                                            this.fm.toast = Some(ToastNotice {
                                                message: "请输入回答".to_owned(),
                                                can_undo: false,
                                            });
                                            cx.notify();
                                            return;
                                        }
                                        if let Some(FmOverlay::ApprovalTextInput {
                                            approval_id,
                                            question_idx,
                                            ..
                                        }) = this.fm.overlay.take()
                                        {
                                            this.fm
                                                .approval_text_answers
                                                .entry(approval_id)
                                                .or_default()
                                                .insert(question_idx, value);
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::ShortcutsHelp => {
                let rows = [
                    ("Ctrl+K", "打开前往/命令面板"),
                    ("Ctrl+Shift+P", "直接打开命令面板"),
                    ("Ctrl+B", "折叠 / 展开侧栏"),
                    ("Ctrl+H", "显示 / 隐藏隐藏项"),
                    ("Ctrl+W", "关闭当前标签"),
                    ("Ctrl+Z", "撤销上一步界面操作"),
                    ("Space", "快速预览选中文件"),
                    ("Enter / Shift+Enter", "发送消息 / 输入框换行"),
                    ("Ctrl+Enter", "分屏模式下广播到全部会话"),
                    ("Ctrl+1~4", "聚焦分屏第 1~4 栏"),
                    ("F5", "刷新当前文件工作区"),
                    ("@", "输入框内触发项目路径补全"),
                    ("Esc", "关闭弹窗/菜单或取消输入"),
                ];
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_12))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("快捷键帮助"),
                            )
                            .child(
                                icon_button_labeled(
                                    "shortcuts-close",
                                    LucideIcon::X,
                                    "关闭快捷键帮助",
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .children(rows.into_iter().map(|(keys, desc)| {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_12))
                            .child(
                                div()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text_muted())
                                    .child(desc),
                            )
                            .child(keycap(keys, &palette))
                    }))
                    .into_any_element()
            }
            FmOverlay::PathMentionMenu {
                entries, selected, ..
            } => {
                let rows: Vec<AnyElement> = entries
                    .iter()
                    .enumerate()
                    .map(|(idx, entry)| {
                        let entry_for_click = entry.clone();
                        menu_row(
                            format!("mention-opt-{idx}"),
                            entry.clone(),
                            Some(LucideIcon::FileText),
                            idx == *selected,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some(FmOverlay::PathMentionMenu {
                                target, start_byte, ..
                            }) = this.fm.overlay.take()
                            {
                                this.apply_mention(target, start_byte, &entry_for_click);
                            }
                            cx.notify();
                        }))
                        .into_any_element()
                    })
                    .collect();
                menu_surface(320.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("提及项目文件路径"),
                    )
                    .children(rows)
                    .into_any_element()
            }
            FmOverlay::ForwardToSessionMenu { text } => {
                let text = text.clone();
                let active_key = self.fm.active_tab().chat_key().to_owned();
                let mut targets: Vec<(u64, u64, String)> = Vec::new();
                for project in &self.fm.host_projects {
                    if project.archived {
                        continue;
                    }
                    for session in &project.sessions {
                        if session.archived {
                            continue;
                        }
                        let key = FmState::session_chat_key(
                            &project.name,
                            &session.title,
                            session.db_session_id.as_ref(),
                        );
                        if key == active_key {
                            continue;
                        }
                        targets.push((
                            project.id,
                            session.id,
                            format!("{} · {}", session.title, project.name),
                        ));
                    }
                }
                let rows: Vec<AnyElement> = if targets.is_empty() {
                    vec![div()
                        .px(px(S_12))
                        .py(px(S_8))
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child("暂无可转发的其他会话")
                        .into_any_element()]
                } else {
                    targets
                        .into_iter()
                        .take(20)
                        .enumerate()
                        .map(|(idx, (pid, sid, label))| {
                            let text_for_click = text.clone();
                            menu_row(
                                format!("forward-opt-{idx}"),
                                label,
                                Some(LucideIcon::MessageSquare),
                                false,
                                None,
                                &palette,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.forward_text_to_session(pid, sid, text_for_click.clone(), cx);
                            }))
                            .into_any_element()
                        })
                        .collect()
                };
                menu_surface(300.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("发送到另一会话（仅注入输入框）"),
                    )
                    .children(rows)
                    .into_any_element()
            }
            FmOverlay::NewChatAttachMenu => render_attach_menu(&palette, cx),
            FmOverlay::NewChatApprovalMenu => render_approval_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatModelMenu => render_model_menu(&self.fm, &palette, model_metrics, cx),
            FmOverlay::SidebarSearchPopup => self.render_sidebar_search_popup(&palette, cx),
            FmOverlay::NewChatProfileMenu => render_profile_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatHostMenu => render_host_menu(&self.fm, &palette, cx),
            FmOverlay::NewChatProjectMenu => render_project_menu(&self.fm, window, &palette, cx),
            FmOverlay::ChatGitMenu => render_git_menu(&self.fm, window, &palette, cx),
            FmOverlay::ChatSpeedMenu => render_speed_menu(&self.fm, &palette),
            FmOverlay::ChatContextMenu => render_context_menu(&self.fm, &palette, cx),
            FmOverlay::ChatMoreMenu => {
                crate::active_chat_popovers::render_chat_more_menu(&self.fm, &palette, cx)
            }
            FmOverlay::RightPanelNewTabMenu => render_new_tab_menu(&palette, cx),
            FmOverlay::RightPanelTabMenu { idx } => {
                crate::right_panel::render_right_panel_tab_menu(&self.fm, *idx, &palette, cx)
            }
            FmOverlay::RightPanelTabListMenu => {
                crate::right_panel::render_right_panel_tab_list_menu(&self.fm, &palette, cx)
            }
            FmOverlay::RightPanelFileMenu { path, name, is_dir } => {
                crate::right_panel::render_right_panel_file_menu(path, name, *is_dir, &palette, cx)
            }
            FmOverlay::RightPanelFilesMenu { tab_id } => {
                crate::right_panel::render_right_panel_files_menu(&self.fm, *tab_id, &palette, cx)
            }
            FmOverlay::RightPanelTerminalShellMenu { tab_id } => {
                crate::right_panel::render_terminal_shell_menu(&self.fm, *tab_id, &palette, cx)
            }
            FmOverlay::RightPanelTerminalMenu { tab_id } => {
                crate::right_panel::render_terminal_menu(&self.fm, *tab_id, &palette, cx)
            }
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
                let path_for_cols = cur_path.clone();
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
            FmOverlay::CommandPalette { input, selected } => {
                let candidates = self.fm.palette_candidates(&input.value);
                let is_cmd = input.value.trim_start().starts_with('>');
                dialog_surface(DIALOG_W_WIDE, &palette)
                    .p(px(S_12))
                    .gap(px(S_8))
                    .child(input.render_box("命令面板搜索框", &palette, true, window, cx))
                    .child(div().flex().flex_col().gap(px(S_2)).children(
                        candidates.into_iter().enumerate().map(|(i, item)| {
                            let target = item.target.clone();
                            let active = i == *selected;
                            menu_row(
                                format!("pal-item-{i}"),
                                item.label,
                                Some(if is_cmd {
                                    LucideIcon::Settings
                                } else {
                                    LucideIcon::FolderCode
                                }),
                                active,
                                Some(item.hint),
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.run_palette_target(target.clone(), cx);
                                },
                            ))
                        }),
                    ))
                    .child(
                        div()
                            .pt(px(S_4))
                            .border_t_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("输入 > 切换命令模式")
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(keycap("Enter", &palette))
                                    .child("打开")
                                    .child(keycap("Esc", &palette))
                                    .child("关闭"),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::QuickPreview { entry, preview } => {
                let is_image = entry
                    .name
                    .rsplit_once('.')
                    .map(|(_, ext)| {
                        matches!(
                            ext.to_ascii_lowercase().as_str(),
                            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
                        )
                    })
                    .unwrap_or(false);
                let image_path = PathBuf::from(entry.full_path());
                dialog_surface(DIALOG_W, &palette)
                    .p(px(S_20))
                    .gap(px(S_16))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(FS_15))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child(format!("快速预览 · {}", entry.name)),
                            )
                            .child(
                                icon_button_labeled(
                                    "qp-close",
                                    LucideIcon::X,
                                    "关闭快速预览",
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(
                        div()
                            .py(px(S_20))
                            .rounded(px(R_8))
                            .bg(palette.surface())
                            .border_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(render_entry_icon(entry, &palette, 64.0)),
                    )
                    .child(
                        div()
                            .text_size(px(FS_14))
                            .text_color(palette.text_muted())
                            .child(entry.summary.clone()),
                    )
                    .when(is_image, |el| {
                        el.child(
                            div()
                                .w_full()
                                .max_h(px(300.0))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .p(px(S_8))
                                .flex()
                                .items_center()
                                .justify_center()
                                .overflow_hidden()
                                .child(img(image_path.clone()).max_w(px(440.0)).max_h(px(280.0))),
                        )
                    })
                    .when(!is_image, |el| {
                        el.when_some(preview.clone(), |el, text| {
                            el.child(
                                div()
                                    .id("quick-preview-scroll")
                                    .max_h(px(260.0))
                                    .w_full()
                                    .overflow_y_scroll()
                                    .p(px(S_12))
                                    .rounded(px(R_8))
                                    .bg(palette.wash())
                                    .border_1()
                                    .border_color(palette.line())
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .line_height(px(18.0))
                                    .text_color(palette.text())
                                    .child(text),
                            )
                        })
                        .when(preview.is_none() && !entry.is_dir, |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child("二进制文件或超过 64KB，不提供文本预览"),
                            )
                        })
                    })
                    .into_any_element()
            }
            FmOverlay::NewFolderModal { input } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("新建文件夹"),
                )
                .child(input.render_box("新建文件夹名称", &palette, true, window, cx))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "nf-cancel",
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
                                "nf-ok",
                                "创建",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::NewFolderModal { input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.create_folder(Some(input.value));
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
        };

        let menu_size: Option<(f32, f32)> = match overlay {
            FmOverlay::HostSortMenu { .. } => Some((216.0, 96.0)),
            FmOverlay::ProjectMenu {
                sort_submenu_open: true,
                ..
            } => Some((384.0, 264.0)),
            FmOverlay::ProjectMenu { .. } => Some((208.0, 264.0)),
            FmOverlay::SessionMenu { .. } => Some((196.0, 168.0)),
            FmOverlay::SortMenu => Some((216.0, 132.0)),
            FmOverlay::ViewMenu => Some((216.0, 296.0)),
            FmOverlay::WorkspaceMenu => Some((232.0, 328.0)),
            FmOverlay::LayoutMenu => Some((204.0, 128.0)),
            FmOverlay::NewChatAttachMenu => Some((356.0, 224.0)),
            FmOverlay::PathMentionMenu { entries, .. } => {
                Some((320.0, 42.0 + (entries.len().min(8) as f32 * 30.0)))
            }
            FmOverlay::NewChatApprovalMenu => Some((356.0, 326.0)),
            FmOverlay::NewChatModelMenu => Some((model_metrics.width, model_metrics.height)),
            FmOverlay::SidebarSearchPopup => Some((440.0, 392.0)),
            FmOverlay::NewChatProfileMenu => Some((316.0, 252.0)),
            FmOverlay::NewChatHostMenu => Some((272.0, 114.0)),
            FmOverlay::NewChatProjectMenu => Some((296.0, 260.0)),
            FmOverlay::ChatGitMenu => Some((300.0, 290.0)),
            FmOverlay::ChatSpeedMenu => Some((308.0, 314.0)),
            FmOverlay::ChatMoreMenu => Some((220.0, 142.0)),
            FmOverlay::RightPanelNewTabMenu => Some((252.0, 356.0)),
            FmOverlay::RightPanelTabMenu { .. } => Some((176.0, 208.0)),
            FmOverlay::RightPanelTabListMenu => Some((236.0, 240.0)),
            FmOverlay::RightPanelFileMenu { .. } => Some((224.0, 184.0)),
            FmOverlay::RightPanelFilesMenu { .. } => Some((232.0, 326.0)),
            FmOverlay::RightPanelTerminalShellMenu { .. } => Some((236.0, 132.0)),
            FmOverlay::RightPanelTerminalMenu { .. } => Some((220.0, 164.0)),
            FmOverlay::ChatContextMenu => {
                let key = self.fm.active_tab().chat_key().to_owned();
                let detail_open = self
                    .fm
                    .chat_threads
                    .get(&key)
                    .is_some_and(|t| t.context_detail_open);
                Some((348.0, if detail_open { 422.0 } else { 306.0 }))
            }
            FmOverlay::SearchOptions => Some((256.0, 98.0)),
            FmOverlay::FileEntryMenu { .. } => Some((244.0, 214.0)),
            _ => None,
        };

        if let Some(size) = menu_size {
            let vp = window.viewport_size();
            let vp_size = (f32::from(vp.width), f32::from(vp.height));
            let anchor = self.fm.menu_anchor.unwrap_or((240.0, 120.0));
            let composer_spec = match overlay {
                FmOverlay::NewChatAttachMenu | FmOverlay::PathMentionMenu { .. } => {
                    Some((PopoverAlign::Left, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatApprovalMenu | FmOverlay::NewChatProfileMenu => {
                    Some((PopoverAlign::AnchorClamped, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatModelMenu => {
                    Some((PopoverAlign::Right, PopoverBaseline::InnerBarTop))
                }
                FmOverlay::NewChatHostMenu => {
                    Some((PopoverAlign::Left, PopoverBaseline::CardBottom))
                }
                FmOverlay::ChatSpeedMenu | FmOverlay::ChatContextMenu | FmOverlay::ChatMoreMenu => {
                    Some((PopoverAlign::Right, PopoverBaseline::CardBottom))
                }
                FmOverlay::ChatGitMenu => {
                    Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                }
                FmOverlay::NewChatProjectMenu => {
                    // 只有从底部托盘点开的「项目」按钮才向上锚定；右上角图标按钮仍向下弹出
                    if let Some(comp) = self.composer_probes.tray.get() {
                        if anchor.1 >= comp[1] - 8.0 {
                            Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                        } else {
                            None
                        }
                    } else if self.fm.active_tab().agent.is_some() {
                        Some((PopoverAlign::AnchorClamped, PopoverBaseline::CardBottom))
                    } else {
                        None
                    }
                }
                _ => None,
            };

            let positioned = if let (Some((align, baseline)), Some(comp)) =
                (composer_spec, self.composer_probes.tray.get())
            {
                let card_bottom = self
                    .composer_probes
                    .card_bottom
                    .get()
                    .unwrap_or(comp[3] - 42.0);
                let inner_bar_top = self
                    .composer_probes
                    .inner_bar_top
                    .get()
                    .unwrap_or(card_bottom - 40.0);
                let baseline_y = match baseline {
                    PopoverBaseline::InnerBarTop => inner_bar_top,
                    PopoverBaseline::CardBottom => card_bottom,
                };
                let (lx, bottom) =
                    composer_popover_pos(comp, baseline_y, anchor.0, size.0, vp_size, align);
                div()
                    .absolute()
                    .left(px(lx))
                    .bottom(px(bottom))
                    .rounded(px(R_12))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content)
            } else {
                let prefer_above_right = matches!(
                    overlay,
                    FmOverlay::NewChatModelMenu
                        | FmOverlay::ChatSpeedMenu
                        | FmOverlay::ChatContextMenu
                        | FmOverlay::ChatMoreMenu
                );
                let prefer_above = matches!(
                    overlay,
                    FmOverlay::NewChatAttachMenu
                        | FmOverlay::PathMentionMenu { .. }
                        | FmOverlay::NewChatApprovalMenu
                        | FmOverlay::NewChatProfileMenu
                        | FmOverlay::NewChatHostMenu
                        | FmOverlay::ChatGitMenu
                ) || (matches!(overlay, FmOverlay::NewChatProjectMenu)
                    && self.fm.active_tab().agent.is_some());
                let (mx, my) = if prefer_above_right {
                    clamp_menu_pos_above_right(anchor, size, vp_size)
                } else if prefer_above {
                    clamp_menu_pos_above(anchor, size, vp_size)
                } else {
                    clamp_menu_pos(anchor, size, vp_size)
                };
                div()
                    .absolute()
                    .left(px(mx))
                    .top(px(my))
                    .rounded(px(R_12))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(content)
            };

            return Some(
                div()
                    .id("popover-backdrop")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            cx.notify();
                        }),
                    )
                    .child(fade_in(positioned, "popover-fade-in", MENU)),
            );
        }

        let is_palette = matches!(overlay, FmOverlay::CommandPalette { .. });
        Some(
            div()
                .id("overlay-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .occlude()
                .flex()
                .flex_col()
                .items_center()
                .when(is_palette, |el| el.justify_start().pt(px(96.0)))
                .when(!is_palette, |el| el.justify_center())
                .bg(if is_palette {
                    palette.scrim()
                } else {
                    palette.veil()
                })
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.fm.overlay = None;
                        this.fm.menu_anchor = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .rounded(px(R_12))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content),
                ),
        )
    }
}
