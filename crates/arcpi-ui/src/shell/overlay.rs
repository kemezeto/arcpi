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
    pub(crate) fn render_slash_menu_overlay(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.fm.settings_open || self.fm.overlay.is_some() {
            return None;
        }
        let tray = self.composer_probes.tray.get()?;
        let tab = self.fm.active_tab();
        let (target, text, caret, live_commands): (
            crate::slash_commands::SlashMenuTarget,
            &str,
            usize,
            &[arcpi_contract::AgentCommandInfo],
        ) = if tab.kind == TabKind::NewChat
            && self.fm.new_chat.focused
            && self.fm.new_chat.project_id.is_some()
        {
            (
                crate::slash_commands::SlashMenuTarget::NewChat,
                &self.fm.new_chat.input.value,
                self.fm.new_chat.input.selection_bytes().end,
                &[],
            )
        } else if tab.agent.is_some() && self.fm.chat_reply_focused {
            let commands = self
                .fm
                .chat_threads
                .get(tab.chat_key())
                .map(|t| t.commands.as_slice())
                .unwrap_or(&[]);
            (
                crate::slash_commands::SlashMenuTarget::Chat,
                &self.fm.chat_reply_input.value,
                self.fm.chat_reply_input.selection_bytes().end,
                commands,
            )
        } else {
            return None;
        };
        let vp = window.viewport_size();
        let layout = crate::slash_commands::compute_slash_popover_layout(
            tray,
            f32::from(vp.width),
            f32::from(vp.height),
        );
        let menu = crate::slash_commands::render_slash_menu(
            target,
            text,
            caret,
            live_commands,
            self.fm.slash_menu_selected,
            self.fm.slash_menu_dismissed_start,
            layout.width,
            layout.max_list_height,
            palette,
            cx,
        )?;
        Some(
            div()
                .id("slash-menu-floating-host")
                .absolute()
                .left(px(layout.left))
                .bottom(px(layout.bottom))
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(fade_in(div().child(menu), "slash-menu-fade-in", MENU))
                .into_any_element(),
        )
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
                self.render_profile_editor_modal(state, &palette, window, cx)
            }
            FmOverlay::McpEditorModal(state) => {
                self.render_mcp_editor_modal(state, &palette, window, cx)
            }
            FmOverlay::McpConnectorInstallModal(state) => {
                self.render_connector_install_modal(state, &palette, window, cx)
            }
            FmOverlay::McpImportJsonModal(state) => {
                self.render_mcp_import_json_modal(state, &palette, window, cx)
            }
            FmOverlay::NewSkillModal(state) => {
                self.render_new_skill_modal(state, &palette, window, cx)
            }
            FmOverlay::AgentInstallModal(state) => {
                crate::agent_install_ui::render_agent_install_modal(&self.fm, state, &palette, cx)
            }
            FmOverlay::OnboardingWelcome { step } => crate::onboarding_ui::render_welcome_modal(
                &self.fm, *step, self.theme, &palette, cx,
            ),
            FmOverlay::ConfirmSessionAction {
                project_id,
                session_id,
                action,
            } => self.render_confirm_session_action_modal(
                *project_id,
                *session_id,
                *action,
                &palette,
                cx,
            ),
            FmOverlay::ConfirmGitAction {
                repo_path,
                title,
                detail,
                confirm_label,
                action,
            } => self.render_confirm_git_action_modal(
                repo_path.clone(),
                (title, detail, confirm_label),
                action.clone(),
                &palette,
                cx,
            ),
            FmOverlay::ApprovalTextInput {
                title,
                secret,
                input,
                ..
            } => self.render_approval_text_input_modal(title, *secret, input, &palette, window, cx),
            FmOverlay::ImageLightbox { path, label } => {
                crate::chat_attachments::render_image_lightbox(
                    path, label, viewport_w, viewport_h, &palette, cx,
                )
            }
            FmOverlay::ShortcutsHelp => self.render_shortcuts_help_modal(&palette, cx),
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
            FmOverlay::SidebarHostMenu => self.render_sidebar_host_menu(&palette, cx),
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
            FmOverlay::TopTabMenu { idx } => {
                let idx = *idx;
                let fav = self.fm.pinned_session_for_tab(idx);
                let tabs_len = self.fm.tabs.len();
                let mut menu = menu_surface(204.0, &palette);
                if let Some(fav_item) = fav {
                    let pinned = self.fm.is_session_pinned_to_favorites(&fav_item.chat_key);
                    let item_click = fav_item.clone();
                    menu = menu.child(
                        menu_row(
                            "top-tab-pin-fav",
                            if pinned {
                                "从常用移除"
                            } else {
                                "固定到常用"
                            },
                            Some(LucideIcon::Pin),
                            pinned,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            if this.fm.is_session_pinned_to_favorites(&item_click.chat_key) {
                                this.fm.unpin_session_from_favorites(&item_click.chat_key);
                                this.fm.toast = Some(ToastNotice {
                                    message: format!("已从常用移除「{}」", item_click.title),
                                    can_undo: false,
                                });
                            } else {
                                this.fm.pin_session_to_favorites(item_click.clone());
                                this.fm.toast = Some(ToastNotice {
                                    message: format!("已固定「{}」到常用", item_click.title),
                                    can_undo: false,
                                });
                            }
                            cx.notify();
                        })),
                    );
                }
                if tabs_len > 1 {
                    menu = menu
                        .child(
                            menu_row(
                                "top-tab-close",
                                "关闭标签页",
                                Some(LucideIcon::X),
                                false,
                                None,
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.overlay = None;
                                    this.fm.menu_anchor = None;
                                    this.fm.close_tab(idx);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            menu_row(
                                "top-tab-close-others",
                                "关闭其他标签页",
                                Some(LucideIcon::X),
                                false,
                                None,
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.fm.overlay = None;
                                    this.fm.menu_anchor = None;
                                    this.fm.close_other_tabs(idx);
                                    cx.notify();
                                },
                            )),
                        );
                }
                menu.into_any_element()
            }
            FmOverlay::FavoriteSessionMenu { chat_key } => {
                let key_open = chat_key.clone();
                let key_unpin = chat_key.clone();
                let item_opt = self
                    .fm
                    .pinned_favorite_sessions
                    .iter()
                    .find(|i| i.chat_key == *chat_key)
                    .cloned();
                menu_surface(184.0, &palette)
                    .child(
                        menu_row(
                            "fav-sess-open",
                            "打开会话",
                            Some(LucideIcon::MessageSquare),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            if let Some(ref item) = item_opt {
                                if let Some(raw_sid) = item
                                    .db_session_id
                                    .as_deref()
                                    .filter(|s| !s.trim().is_empty())
                                {
                                    let sid = SessionId::from_raw(raw_sid);
                                    this.open_persisted_session(
                                        &item.project_name,
                                        &item.title,
                                        &item.agent,
                                        &sid,
                                        cx,
                                    );
                                    cx.notify();
                                    return;
                                }
                            }
                            this.open_chat_key(&key_open, cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "fav-sess-unpin",
                            "从常用移除",
                            Some(LucideIcon::Pin),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.overlay = None;
                            this.fm.menu_anchor = None;
                            this.fm.unpin_session_from_favorites(&key_unpin);
                            this.fm.toast = Some(ToastNotice {
                                message: "已从常用移除".to_owned(),
                                can_undo: false,
                            });
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            }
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
            FmOverlay::LayoutMenu
            | FmOverlay::HostSortMenu { .. }
            | FmOverlay::ProjectMenu { .. }
            | FmOverlay::SessionMenu { .. }
            | FmOverlay::RenameSessionModal { .. }
            | FmOverlay::RenameRightPanelTabModal { .. }
            | FmOverlay::AddProjectModal { .. }
            | FmOverlay::RenameProjectModal { .. }
            | FmOverlay::SortMenu
            | FmOverlay::ViewMenu
            | FmOverlay::WorkspaceMenu
            | FmOverlay::SearchOptions
            | FmOverlay::FileEntryMenu { .. } => self
                .render_workspace_and_sidebar_overlay(
                    overlay, &cur_path, &prefs, palette, window, cx,
                )
                .unwrap_or_else(|| div().into_any_element()),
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
                self.render_quick_preview_dialog(entry, preview.as_deref(), &palette, cx)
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
            FmOverlay::NewChatAttachMenu => Some((268.0, 156.0)),
            FmOverlay::PathMentionMenu { entries, .. } => {
                Some((320.0, 42.0 + (entries.len().min(8) as f32 * 30.0)))
            }
            FmOverlay::NewChatApprovalMenu => Some((356.0, 326.0)),
            FmOverlay::NewChatModelMenu => Some((model_metrics.width, model_metrics.height)),
            FmOverlay::SidebarSearchPopup => Some((440.0, 392.0)),
            FmOverlay::SidebarHostMenu => Some((248.0, 210.0)),
            FmOverlay::NewChatProfileMenu => Some((316.0, 252.0)),
            FmOverlay::NewChatHostMenu => Some((240.0, 108.0)),
            FmOverlay::NewChatProjectMenu => Some((296.0, 260.0)),
            FmOverlay::ChatGitMenu => Some((300.0, 290.0)),
            FmOverlay::ChatSpeedMenu => Some((308.0, 314.0)),
            FmOverlay::ChatMoreMenu => Some((220.0, 142.0)),
            FmOverlay::RightPanelNewTabMenu => Some((252.0, 356.0)),
            FmOverlay::TopTabMenu { .. } => Some((204.0, 124.0)),
            FmOverlay::FavoriteSessionMenu { .. } => Some((184.0, 88.0)),
            FmOverlay::RightPanelTabMenu { .. } => Some((176.0, 208.0)),
            FmOverlay::RightPanelTabListMenu => Some((236.0, 240.0)),
            FmOverlay::RightPanelFileMenu { .. } => Some((224.0, 184.0)),
            FmOverlay::RightPanelFilesMenu { .. } => Some((232.0, 326.0)),
            FmOverlay::RightPanelTerminalShellMenu { .. } => {
                let wsl_rows = self.fm.wsl_distros.len().min(6) as f32;
                Some((236.0, 140.0 + wsl_rows * 28.0))
            }
            FmOverlay::RightPanelTerminalMenu { .. } => Some((220.0, 196.0)),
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
                        if matches!(this.fm.overlay, Some(FmOverlay::OnboardingWelcome { .. })) {
                            this.fm.onboarding.welcome_completed = true;
                            this.persist_ui_state_if_dirty();
                        }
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
