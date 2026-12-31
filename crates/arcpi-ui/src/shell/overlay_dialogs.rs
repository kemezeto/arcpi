//! `shell.rs` 拆分模块：overlay_dialogs（自 `overlay.rs` 拆分，保持单文件 `< 2000` 行）。

use super::*;

impl ArcPiShell {
    pub(super) fn render_profile_editor_modal(
        &self,
        state: &ProfileEditorState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let kind_label = state.kind.display_label();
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
        dialog_surface(DIALOG_W, palette)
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
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(FmOverlay::ProfileEditorModal(state)) = &mut this.fm.overlay
                            {
                                let prev = state.kind;
                                let idx = AgentKind::ALL
                                    .iter()
                                    .position(|k| *k == prev)
                                    .unwrap_or(0);
                                let next = AgentKind::ALL[(idx + 1) % AgentKind::ALL.len()];
                                state.kind = next;
                                // 新增模板且名称/可执行文件尚未自定义时随类型联动填充默认值。
                                if state.profile_id.is_none() {
                                    let name_cur = state.name.value.trim();
                                    if name_cur.is_empty() || name_cur == prev.display_label() {
                                        if next == AgentKind::Acp {
                                            state.name.set_value("");
                                        } else {
                                            state.name.set_value(next.display_label().to_owned());
                                        }
                                    }
                                    let exe_cur = state.executable.value.trim();
                                    if exe_cur.is_empty() || exe_cur == prev.default_executable() {
                                        if next == AgentKind::Acp {
                                            state.executable.set_value("");
                                        } else {
                                            state
                                                .executable
                                                .set_value(next.default_executable().to_owned());
                                        }
                                    }
                                }
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "profiledlg-perm",
                            format!("权限：{permission_label}"),
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(FmOverlay::ProfileEditorModal(state)) = &mut this.fm.overlay
                            {
                                state.permission_mode = match state.permission_mode {
                                    PermissionMode::Manual => PermissionMode::AcceptEdits,
                                    PermissionMode::AcceptEdits => PermissionMode::ReadOnly,
                                    PermissionMode::ReadOnly => PermissionMode::Auto,
                                    PermissionMode::Auto => PermissionMode::FullAccess,
                                    PermissionMode::FullAccess => PermissionMode::Manual,
                                };
                            }
                            cx.notify();
                        })),
                    ),
            )
            .child(profile_field_row(
                0,
                "名称",
                &state.name,
                state.focus,
                palette,
                window,
                cx,
            ))
            .child(profile_field_row(
                1,
                "可执行文件",
                &state.executable,
                state.focus,
                palette,
                window,
                cx,
            ))
            .child(profile_field_row(
                2,
                "默认模型（可选）",
                &state.model,
                state.focus,
                palette,
                window,
                cx,
            ))
            .child(profile_field_row(
                3,
                if state.kind == AgentKind::Acp {
                    "启动参数（例如 acp 或 --acp）"
                } else {
                    "附加参数（空格分隔，可选）"
                },
                &state.extra_args,
                state.focus,
                palette,
                window,
                cx,
            ))
            .when(state.kind == AgentKind::Acp, |el| {
                el.child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("自定义 ACP 提示：填写任意支持 stdio JSON-RPC 2.0 ACP 协议的 CLI（如 goose + acp）。"),
                )
            })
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
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "profiledlg-save",
                            "保存",
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_profile_editor(cx);
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_confirm_session_action_modal(
        &self,
        project_id: u64,
        session_id: u64,
        action: SessionConfirmAction,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (title, desc) = match action {
            SessionConfirmAction::Archive => (
                "归档运行中的会话",
                "该会话正在运行，将先终止当前进程，再归档会话。",
            ),
            SessionConfirmAction::Delete => (
                "删除运行中的会话",
                "该会话正在运行，将先终止当前进程，再删除会话。",
            ),
        };
        dialog_surface(380.0, palette)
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
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "csa-confirm",
                            "确认",
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            match action {
                                SessionConfirmAction::Archive => {
                                    this.apply_session_archive(project_id, session_id)
                                }
                                SessionConfirmAction::Delete => {
                                    this.apply_session_delete(project_id, session_id)
                                }
                            }
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_confirm_git_action_modal(
        &self,
        repo_path: String,
        copy: (&str, &str, &str),
        action: crate::fm_state::GitConfirmKind,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = copy.0.to_owned();
        let detail = copy.1.to_owned();
        let confirm_label = copy.2.to_owned();
        dialog_surface(400.0, palette)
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
                    .child(detail),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(S_8))
                    .child(
                        button(
                            "cga-cancel",
                            "取消",
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "cga-confirm",
                            confirm_label,
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            match &action {
                                crate::fm_state::GitConfirmKind::DiscardFile {
                                    rel_path,
                                    untracked,
                                } => this.spawn_git_discard(
                                    repo_path.clone(),
                                    rel_path.clone(),
                                    *untracked,
                                    cx,
                                ),
                                crate::fm_state::GitConfirmKind::DiscardGroup { files } => this
                                    .spawn_git_discard_many(repo_path.clone(), files.clone(), cx),
                                crate::fm_state::GitConfirmKind::DropStash { stash_ref } => this
                                    .spawn_git_stash_drop(repo_path.clone(), stash_ref.clone(), cx),
                            }
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_approval_text_input_modal(
        &self,
        title: &str,
        secret: bool,
        input: &TextFieldState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let heading = if secret {
            "输入密钥/密码"
        } else {
            "输入回答"
        };
        let input_view: AnyElement = if secret {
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
                .render_box("审批回答输入框", palette, true, window, cx)
                .into_any_element()
        };
        dialog_surface(DIALOG_W, palette)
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
                    .child(title.to_owned()),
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
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "approval-text-ok",
                            "确认",
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let value = match &this.fm.overlay {
                                Some(FmOverlay::ApprovalTextInput { input, .. }) => {
                                    input.value.trim().to_owned()
                                }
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
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_shortcuts_help_modal(
        &self,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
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
        dialog_surface(DIALOG_W, palette)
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
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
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
                    .child(keycap(keys, palette))
            }))
            .into_any_element()
    }
}
