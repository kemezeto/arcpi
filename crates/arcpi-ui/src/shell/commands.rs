//! `shell.rs` 拆分模块：commands（由 ADR-012 记录）。

use super::*;

/// 纯流式文本/思考增量事件：允许按 `32ms` 合批刷新 UI，避免多栏并发流式抢帧。
pub(crate) fn is_stream_only_event(event: &arcpi_contract::AgentEvent) -> bool {
    matches!(
        event,
        arcpi_contract::AgentEvent::MessageDelta { .. }
            | arcpi_contract::AgentEvent::ThinkingDelta { .. }
    )
}

const STREAM_FLUSH_INTERVAL: Duration = Duration::from_millis(32);

pub(crate) fn map_approval_to_permission(mode: ApprovalMode) -> PermissionMode {
    mode.to_permission()
}

impl ArcPiShell {
    /// 启动期静默探测尚未验证版本的 CLI Profile（不弹出成功/失败 Toast）。
    pub(super) fn probe_unverified_profiles_silently(&mut self) {
        let targets: Vec<(ProfileId, String)> = self
            .fm
            .profiles
            .iter()
            .filter(|profile| profile.detected_version.is_none())
            .map(|profile| (profile.id.clone(), profile.executable.clone()))
            .collect();
        if targets.is_empty() || self.fm.has_any_verified_local_agent() {
            self.fm.initial_probe_done = true;
        }
        for (id, executable) in targets {
            self.silent_probe_ids.insert(id.clone());
            self.runtime
                .probe_executable_async(id.as_str(), &executable);
        }
    }

    /// 批量检测本机全部 Agent 模板（点击「全部检测」/「全部重新检测」）。
    pub(crate) fn probe_all_profiles(&mut self, cx: &mut Context<Self>) {
        let targets: Vec<(ProfileId, String)> = self
            .fm
            .profiles
            .iter()
            .map(|profile| (profile.id.clone(), profile.executable.clone()))
            .collect();
        if targets.is_empty() {
            self.fm.initial_probe_done = true;
            self.fm.probing_all_profiles = false;
            self.fm.probing_batch_ids.clear();
            self.fm.toast = Some(ToastNotice {
                message: "当前没有可检测的 Agent 模板".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        self.fm.probing_batch_ids.clear();
        self.fm.probing_all_profiles = true;
        self.fm.toast = Some(ToastNotice {
            message: format!("正在检测全部 {} 个 Agent 模板…", targets.len()),
            can_undo: false,
        });
        for (id, executable) in targets {
            self.fm.probing_batch_ids.insert(id.clone());
            self.runtime
                .probe_executable_async(id.as_str(), &executable);
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 异步探测指定 Agent 在目标环境下的全部前置依赖。
    pub(crate) fn probe_install_deps_for(
        &mut self,
        kind: AgentKind,
        wsl_distro: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let env = if wsl_distro.is_some() {
            arcpi_contract::AgentInstallEnv::Wsl
        } else {
            arcpi_contract::AgentInstallEnv::Windows
        };
        let guide = arcpi_contract::agent_install_guide(kind, env);
        let mut seen = HashSet::new();
        for route in guide.routes {
            for dep in route.deps {
                if !seen.insert(*dep) {
                    continue;
                }
                let dep_key = dep.key();
                let exec = dep.probe_executable();
                if let Some(distro) = wsl_distro {
                    let state_key = format!("wsl:{distro}:{dep_key}");
                    let req_id = format!("install-dep:{state_key}");
                    self.fm
                        .install_dep_probes
                        .insert(state_key, crate::fm_state::InstallDepStatus::Checking);
                    self.runtime
                        .probe_wsl_executable_async(&req_id, distro, exec);
                } else {
                    let state_key = format!("local:{dep_key}");
                    let req_id = format!("install-dep:{state_key}");
                    self.fm
                        .install_dep_probes
                        .insert(state_key, crate::fm_state::InstallDepStatus::Checking);
                    self.runtime.probe_executable_async(&req_id, exec);
                }
            }
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 打开 Agent 安装确认弹窗，并触发对应环境的前置依赖异步探测。
    pub(crate) fn open_agent_install_guide(
        &mut self,
        kind: AgentKind,
        profile_id: Option<ProfileId>,
        wsl_distro: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.fm
            .open_agent_install_modal(kind, profile_id, wsl_distro.clone());
        self.probe_install_deps_for(kind, wsl_distro.as_deref(), cx);
    }

    /// 在指定 WSL 发行版内独立检测 `claude` / `codex` / `pi` 版本，结果存入 `fm.wsl_agent_versions`，不污染本机 Profile。
    pub(crate) fn probe_wsl_distro_agents(&mut self, distro: &str, cx: &mut Context<Self>) {
        let distro = distro.trim();
        if distro.is_empty() || self.fm.wsl_probing_distros.contains(distro) {
            return;
        }
        self.fm.wsl_probing_distros.insert(distro.to_owned());
        self.fm.toast = Some(ToastNotice {
            message: format!("正在检测 WSL ({distro}) 内的 Agent CLI…"),
            can_undo: false,
        });
        for bin in ["claude", "codex", "pi"] {
            let req_id = format!("wsl-agent:{distro}:{bin}");
            self.runtime
                .probe_wsl_executable_async(&req_id, distro, bin);
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    pub(crate) fn probe_profile(&mut self, profile_id: ProfileId, cx: &mut Context<Self>) {
        let Some(profile) = self
            .fm
            .profiles
            .iter()
            .find(|profile| profile.id == profile_id)
            .cloned()
        else {
            return;
        };
        if self.fm.probing_profile.as_ref() == Some(&profile_id) {
            return;
        }
        self.fm.probing_profile = Some(profile_id.clone());
        self.fm.toast = Some(ToastNotice {
            message: format!("正在检测 {}…", profile.name),
            can_undo: false,
        });
        let wsl_target = self
            .fm
            .active_project_path()
            .and_then(|path| arcpi_contract::wsl_target_for_path(&path));
        if let Some((distro, _)) = wsl_target {
            let default_bin = match profile.kind {
                AgentKind::Claude => "claude",
                AgentKind::Codex => "codex",
                AgentKind::Pi => "pi",
            };
            let executable =
                arcpi_contract::normalize_wsl_agent_executable(&profile.executable, default_bin);
            let req_id = format!("wsl-agent:{distro}:{default_bin}");
            self.fm.wsl_probing_distros.insert(distro.clone());
            self.runtime
                .probe_wsl_executable_async(&req_id, &distro, &executable);
        } else {
            self.runtime
                .probe_executable_async(profile_id.as_str(), &profile.executable);
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    pub(crate) fn handle_platform_events(
        &mut self,
        events: Vec<PlatformEvent>,
        cx: &mut Context<Self>,
    ) {
        let mut changed = false;
        for event in events {
            match event {
                PlatformEvent::ShowMainWindow => {
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::ShowSettings => {
                    self.fm.open_settings_page();
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::OpenSession(key) => {
                    if !self.open_chat_key(&key, cx) {
                        self.fm.toast = Some(ToastNotice {
                            message: "目标会话不存在或已删除".to_owned(),
                            can_undo: false,
                        });
                    }
                    self.activate_requested = true;
                    changed = true;
                }
                PlatformEvent::QuitRequested => {
                    self.quit_application(cx);
                    return;
                }
                PlatformEvent::Error(message) => {
                    self.fm.toast = Some(ToastNotice {
                        message,
                        can_undo: false,
                    });
                    changed = true;
                }
            }
        }
        if changed {
            cx.notify();
        }
    }
    /// 提交新对话：本机真实目录 + Claude 自动接入 `claude` CLI 流式进程，其余平滑走 Mock。
    pub(crate) fn submit_new_chat_and_dispatch(&mut self, cx: &mut Context<Self>) {
        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            self.fm.overlay = None;
        }
        let raw_prompt = self.fm.new_chat.input.value.trim().to_owned();
        let has_attachments = !self.fm.composer_attachments.is_empty();
        if raw_prompt.is_empty() && !has_attachments {
            return;
        }
        let Some(pid) = self.fm.new_chat.project_id else {
            self.fm.toast = Some(ToastNotice {
                message: "请先选择项目后再输入".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let agent = self.fm.new_chat.agent.clone();
        let kind = agent_kind_from_label(&agent);
        let project_opt = self.fm.host_project_by_id(pid).cloned();
        let can_run_live = project_opt.as_ref().is_some_and(|p| {
            !p.archived
                && ((p.host == HostKind::ThisPc && PathBuf::from(&p.path).is_dir())
                    || (p.host == HostKind::Wsl
                        && arcpi_contract::wsl_target_for_path(&p.path).is_some()))
        });

        if can_run_live {
            let Some(proj) = project_opt else {
                return;
            };
            let wsl_distro = arcpi_contract::wsl_target_for_path(&proj.path).map(|(d, _)| d);
            let attachments = std::mem::take(&mut self.fm.composer_attachments);
            let agent_attachments: Vec<arcpi_contract::AgentAttachment> = attachments
                .iter()
                .map(|attachment| arcpi_contract::AgentAttachment {
                    path: attachment.path.to_string_lossy().into_owned(),
                    is_image: attachment.is_image,
                })
                .collect();
            let prompt = crate::composer_extras::format_prompt_with_attachments_for_host(
                &raw_prompt,
                &attachments,
                wsl_distro.as_deref(),
            );
            let title: String = if raw_prompt.is_empty() {
                "附件会话".to_owned()
            } else {
                raw_prompt.chars().take(24).collect()
            };
            let preferred_profile = self.fm.new_chat.profile_id.clone().filter(|id| {
                self.core
                    .get_profile(id)
                    .ok()
                    .flatten()
                    .is_some_and(|profile| profile.kind == kind)
            });
            let record = match self.live_store.create_agent_session_with_profile(
                &mut self.core,
                kind,
                preferred_profile.as_ref(),
                &proj.path,
                &proj.name,
                &title,
            ) {
                Ok(record) => record,
                Err(err) => {
                    self.fm.record_live_error(
                        &format!("{}/{}", proj.name, title),
                        format!("创建本地会话失败：{}", err.message),
                    );
                    cx.notify();
                    return;
                }
            };
            let display_prompt = if raw_prompt.is_empty() {
                "附件".to_owned()
            } else {
                raw_prompt.clone()
            };
            let Some((_, _, tab_key)) =
                self.fm
                    .create_live_chat_session(pid, &agent, &display_prompt, record.id.clone())
            else {
                let _ = self.live_store.fail_session(
                    &mut self.core,
                    &record.id,
                    "创建 UI 会话标签失败",
                );
                return;
            };
            // 启动快照：用户本次选择 > Profile 默认模型 > 内置默认；权限以 Profile 为准。
            let profile_for_new = self.core.get_profile(&record.profile_id).ok().flatten();
            let explicit_model = if self.fm.new_chat.model_explicit {
                match kind {
                    AgentKind::Claude => real_claude_model_arg(&self.fm.new_chat.model_name),
                    _ => {
                        let trimmed = self.fm.new_chat.model_name.trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_owned())
                    }
                }
            } else {
                None
            };
            let launch_model = explicit_model.or_else(|| {
                profile_for_new
                    .as_ref()
                    .and_then(|profile| profile.default_model.clone())
                    .filter(|model| !model.trim().is_empty())
            });
            let launch_permission = profile_for_new
                .as_ref()
                .map(|profile| profile.permission_mode)
                .unwrap_or_else(|| map_approval_to_permission(self.fm.new_chat.approval));
            self.fm.set_session_launch_snapshot(
                &tab_key,
                crate::fm_state::SessionLaunchSnapshot {
                    profile_id: Some(record.profile_id.clone()),
                    model: launch_model,
                    permission: Some(launch_permission),
                    effort: Some(self.fm.new_chat.effort.label().to_ascii_lowercase()),
                    fast_mode: Some(self.fm.new_chat.fast_mode),
                    ultracode: Some(self.fm.new_chat.ultracode),
                    fork_session: false,
                },
            );
            self.nav_open_spring.snap_to(0.0);
            self.spawn_git_probe_if_needed(cx);
            self.dispatch_live_agent_message(
                tab_key,
                PathBuf::from(&proj.path),
                prompt,
                agent_attachments,
                cx,
            );
            cx.notify();
            return;
        }

        self.fm.toast = Some(ToastNotice {
            message: "无法启动会话：项目目录不可用或已归档（本机目录不存在或 WSL 路径无效），请检查或重新添加项目"
                .to_owned(),
            can_undo: false,
        });
        cx.notify();
    }
    pub(crate) fn submit_live_prompt_for_tab(
        &mut self,
        tab_key: &str,
        prompt: &str,
        attachments: &[arcpi_contract::AgentAttachment],
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.fm.active_thread_db_session(tab_key) else {
            return;
        };
        self.fm.start_live_user_turn(tab_key, prompt);
        self.idle_compact.on_turn_started(tab_key);
        let proj_dir = self
            .core
            .get_session(&session_id)
            .ok()
            .flatten()
            .map(|session| PathBuf::from(session.cwd))
            .or_else(|| {
                self.fm
                    .project_path_for_chat_key(tab_key)
                    .map(PathBuf::from)
            })
            .or_else(|| self.fm.active_project_path().map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("."));
        self.dispatch_live_agent_message(
            tab_key.to_owned(),
            proj_dir,
            prompt.to_owned(),
            attachments.to_vec(),
            cx,
        );
    }
    /// 提交当前对话页追加回复；`broadcast` 为真且处于分屏时，将同一指令分发到所有分屏会话。
    /// 无论当前滚动位置在哪，发送新消息后强制重新贴底并平滑滚向最新消息（对齐 Kettu `MessageScroller`）。
    pub(crate) fn request_scroll_to_bottom(&mut self) {
        self.chat_stick_to_bottom = true;
        self.chat_scroll_bottom_frames = 3;
    }

    pub(crate) fn submit_active_chat_reply(&mut self, cx: &mut Context<Self>) {
        self.submit_active_chat_reply_with_broadcast(false, cx);
    }
    pub(crate) fn submit_active_chat_reply_with_broadcast(
        &mut self,
        broadcast: bool,
        cx: &mut Context<Self>,
    ) {
        if matches!(self.fm.overlay, Some(FmOverlay::PathMentionMenu { .. })) {
            self.fm.overlay = None;
        }
        let tab_key = self.fm.active_tab().chat_key().to_owned();
        let raw_prompt = self.fm.chat_reply_input.value.trim().to_owned();
        let has_attachments = !self.fm.composer_attachments.is_empty();
        if raw_prompt.is_empty() && !has_attachments {
            return;
        }
        self.fm.chat_input_history.push_sent(&raw_prompt);
        let attachments = std::mem::take(&mut self.fm.composer_attachments);
        let agent_attachments: Vec<arcpi_contract::AgentAttachment> = attachments
            .iter()
            .map(|attachment| arcpi_contract::AgentAttachment {
                path: attachment.path.to_string_lossy().into_owned(),
                is_image: attachment.is_image,
            })
            .collect();
        // 流式生成期间自动转为排队发送（不打断当前回合）
        if !broadcast
            && self
                .fm
                .chat_threads
                .get(&tab_key)
                .is_some_and(|t| t.is_streaming)
        {
            let prompt = crate::composer_extras::format_prompt_with_attachments_for_host(
                &raw_prompt,
                &attachments,
                self.wsl_distro_for_tab(&tab_key).as_deref(),
            );
            if self.fm.enqueue_chat_prompt(&tab_key, &prompt) {
                self.fm.chat_reply_input.clear();
                self.fm.toast = Some(ToastNotice {
                    message: "已加入排队，当前回合结束后自动发送".to_owned(),
                    can_undo: false,
                });
                cx.notify();
            }
            return;
        }
        if broadcast && self.fm.is_split_active() {
            let keys: Vec<String> = self
                .fm
                .tiled_pane_indices()
                .into_iter()
                .filter_map(|(idx, _)| {
                    self.fm
                        .tabs
                        .get(idx)
                        .and_then(|tab| tab.agent.as_ref().map(|_| tab.chat_key().to_owned()))
                })
                .collect();
            let mut sent = 0usize;
            for key in keys {
                if self.fm.active_thread_db_session(&key).is_some() {
                    let prompt = crate::composer_extras::format_prompt_with_attachments_for_host(
                        &raw_prompt,
                        &attachments,
                        self.wsl_distro_for_tab(&key).as_deref(),
                    );
                    self.submit_live_prompt_for_tab(&key, &prompt, &agent_attachments, cx);
                    sent += 1;
                }
            }
            if sent > 0 {
                self.fm.chat_reply_input.clear();
                self.fm.toast = Some(ToastNotice {
                    message: format!("已将指令广播到 {sent} 个分屏会话"),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
        }
        if self.fm.active_thread_db_session(&tab_key).is_none() {
            if self.fm.submit_chat_reply() {
                self.request_scroll_to_bottom();
                cx.notify();
            }
            return;
        }
        self.fm.chat_reply_input.clear();
        let prompt = crate::composer_extras::format_prompt_with_attachments_for_host(
            &raw_prompt,
            &attachments,
            self.wsl_distro_for_tab(&tab_key).as_deref(),
        );
        self.submit_live_prompt_for_tab(&tab_key, &prompt, &agent_attachments, cx);
        self.request_scroll_to_bottom();
        cx.notify();
    }

    /// 解析某标签真实会话所属 cwd 是否为 WSL，返回发行版名（用于附件路径转换）。
    fn wsl_distro_for_tab(&self, tab_key: &str) -> Option<String> {
        let sid = self.fm.active_thread_db_session(tab_key)?;
        let cwd = self.core.get_session(&sid).ok().flatten()?.cwd;
        arcpi_contract::wsl_target_for_path(&cwd).map(|(distro, _)| distro)
    }

    pub(crate) fn ensure_runtime_poller(&mut self, cx: &mut Context<Self>) {
        if self.runtime_poll_active {
            return;
        }
        self.runtime_poll_active = true;
        cx.spawn(async move |this, cx| {
            use gpui::AppContext as _;
            let mut last_tick_notify = std::time::Instant::now();
            let mut last_stream_notify = std::time::Instant::now();
            let mut last_ui_persist = std::time::Instant::now();
            let mut pending_stream_notify = false;
            loop {
                // 流式生成期 16ms 批刷新（对齐 C10），空闲等待期降频至 120ms；
                // 使用 with_window（内部 try_borrow_mut）避免 Win32 嵌套消息泵重入时 panic。
                let Some(entity) = this.upgrade() else {
                    break;
                };
                let (delay_ms, any_streaming) = cx
                    .with_window(entity.entity_id(), |_, app| {
                        let shell = entity.read(app);
                        let streaming = shell.fm.chat_threads.values().any(|t| t.is_streaming);
                        let terminal_active = shell
                            .fm
                            .right_panel
                            .tabs
                            .iter()
                            .any(|t| t.mode == RightPanelMode::Terminal && t.term_started);
                        let active = streaming || terminal_active;
                        (
                            if streaming {
                                16
                            } else if terminal_active {
                                80
                            } else {
                                180
                            },
                            active,
                        )
                    })
                    .unwrap_or((120, false));
                cx.background_executor()
                    .timer(Duration::from_millis(delay_ms))
                    .await;
                let Some(entity) = this.upgrade() else {
                    break;
                };
                let keep_polling = cx
                    .with_window(entity.entity_id(), |_, app| {
                        entity.update(app, |shell, cx| {
                        let remote_mutated = shell.process_remote_requests();
                        let remote_updated = shell.sync_remote_access() || remote_mutated;
                        let events = shell.runtime.drain_events();
                        let had_events = !events.is_empty();
                        let has_immediate_event =
                            events.iter().any(|env| !is_stream_only_event(&env.event));
                        let has_stream_event =
                            events.iter().any(|env| is_stream_only_event(&env.event));
                        let active_key = shell.fm.active_tab().chat_key().to_owned();
                        let mut active_updated = false;
                        let now = std::time::Instant::now();
                        for env in events {
                            let tab_key = shell.session_to_tab.get(&env.session_id).cloned();
                            let exited = matches!(
                                env.event,
                                arcpi_contract::AgentEvent::ProcessExited { .. }
                            );
                            let turn_done = matches!(
                                env.event,
                                arcpi_contract::AgentEvent::TurnCompleted { .. }
                            );
                            if let Some(tab_key) = tab_key.as_deref() {
                                if tab_key == active_key.as_str() {
                                    active_updated = true;
                                }
                                // 恢复点启动但尚未握手就退出：清除持久化恢复点，让下次发送走 handoff 新线程。
                                if exited
                                    && shell
                                        .fm
                                        .chat_threads
                                        .get(tab_key)
                                        .is_some_and(|thread| thread.pending_resume)
                                {
                                    if let Err(err) =
                                        shell.core.clear_session_external_id(&env.session_id)
                                    {
                                        tracing::warn!(
                                            error = %err.message,
                                            session = %env.session_id,
                                            "clear stale resume point failed"
                                        );
                                    }
                                }
                            }
                            // 所有会话（包括远程端启动、未在桌面标签栏打开的会话）统一落库。
                            if let Err(err) = shell.live_store.on_agent_event(
                                &mut shell.core,
                                &env.session_id,
                                &env.event,
                                now,
                            ) {
                                tracing::warn!(
                                    error = %err.message,
                                    session = %env.session_id,
                                    "persist claude agent event failed"
                                );
                            }
                            // 广播给远程客户端（seq 与重放由 EventHub 负责）。
                            shell.publish_remote_event(&env);
                            if exited {
                                // 释放已退出的进程槽位（含远程端启动、未映射到桌面标签的会话）。
                                shell.runtime.stop_session(&env.session_id);
                            }
                            if let Some(tab_key) = tab_key {
                                shell.fm.apply_agent_event(&tab_key, &env.event);
                                if let arcpi_contract::AgentEvent::ProtocolWarning { reason, .. } =
                                    &env.event
                                {
                                    let message: String = reason.trim().chars().take(180).collect();
                                    if !message.is_empty() {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: format!("Agent 警告：{message}"),
                                            can_undo: false,
                                        });
                                    }
                                }
                                if tab_key != active_key {
                                    match &env.event {
                                        arcpi_contract::AgentEvent::ApprovalRequested {
                                            summary,
                                            ..
                                        } if shell.fm.settings.notify_on_approval => {
                                            shell.fm.toast = Some(ToastNotice {
                                                message: format!("会话等待审批：{summary}"),
                                                can_undo: false,
                                            });
                                            shell.runtime.show_system_notification(
                                                &SystemNotification {
                                                    title: "ArcPi · 等待审批".to_owned(),
                                                    body: summary.clone(),
                                                    session_key: tab_key.clone(),
                                                },
                                            );
                                        }
                                        arcpi_contract::AgentEvent::TurnCompleted { .. }
                                            if shell.fm.settings.notify_on_complete =>
                                        {
                                            shell.fm.toast = Some(ToastNotice {
                                                message: "后台会话已完成回复".to_owned(),
                                                can_undo: false,
                                            });
                                            shell.runtime.show_system_notification(
                                                &SystemNotification {
                                                    title: "ArcPi · 回复完成".to_owned(),
                                                    body: "后台会话已完成回复".to_owned(),
                                                    session_key: tab_key.clone(),
                                                },
                                            );
                                        }
                                        _ => {}
                                    }
                                }
                                if exited {
                                    if let arcpi_contract::AgentEvent::ProcessExited {
                                        exit_code: Some(code),
                                        ..
                                    } = &env.event
                                    {
                                        if *code != 0 && shell.fm.settings.ext.notify_on_error {
                                            shell.runtime.show_system_notification(
                                                &SystemNotification {
                                                    title: "ArcPi · 会话异常退出".to_owned(),
                                                    body: format!("进程退出码：{code}"),
                                                    session_key: tab_key.clone(),
                                                },
                                            );
                                        }
                                    }
                                    shell.idle_compact.on_turn_started(&tab_key);
                                    shell.live_sessions.remove(&tab_key);
                                    shell.session_to_tab.remove(&env.session_id);
                                }
                                if turn_done && !exited {
                                    if shell.fm.settings.ext.auto_collapse_after_turn {
                                        if let Some(thread) =
                                            shell.fm.chat_threads.get_mut(&tab_key)
                                        {
                                            for msg in &mut thread.items {
                                                if let crate::fm_state::ChatMessageItem::Trace(
                                                    trace,
                                                ) = msg
                                                {
                                                    trace.expanded = false;
                                                }
                                            }
                                        }
                                    }
                                    if let Some(next_q) = shell.fm.pop_next_queued_prompt(&tab_key)
                                    {
                                        shell.submit_live_prompt_for_tab(
                                            &tab_key,
                                            &next_q.text,
                                            &[],
                                            cx,
                                        );
                                    } else {
                                        let (agent_kind, ctx_pct) = shell
                                            .fm
                                            .chat_threads
                                            .get(&tab_key)
                                            .map(|t| {
                                                (
                                                    arcpi_contract::AgentKind::from_label(
                                                        &t.agent_label,
                                                    ),
                                                    t.context_pct,
                                                )
                                            })
                                            .unwrap_or((arcpi_contract::AgentKind::Claude, 0));
                                        let plan = crate::idle_compact::plan_idle_compact(
                                            crate::idle_compact::IdleCompactInput {
                                                agent: agent_kind,
                                                context_pct: ctx_pct,
                                                cache_ttl_secs:
                                                    crate::idle_compact::DEFAULT_CLAUDE_CACHE_TTL_SECS,
                                                last_request_elapsed_secs: 0,
                                            },
                                        );
                                        shell.idle_compact.on_turn_completed(&tab_key, plan);
                                    }
                                }
                            }
                        }
                        if let Err(err) = shell.live_store.flush_due(&mut shell.core, now) {
                            tracing::warn!(
                                error = %err.message,
                                "flush claude assistant draft failed"
                            );
                        }
                        let probe_results = shell.runtime.take_probe_results();
                        let mut probe_updated = false;
                        if let Some(wsl_res) = shell.runtime.take_wsl_distro_results() {
                            shell.fm.wsl_distros_loading = false;
                            match wsl_res {
                                Ok(list) => {
                                    if shell.fm.wsl_selected_distro.is_none()
                                        || !list.iter().any(|d| {
                                            Some(d.name.as_str())
                                                == shell.fm.wsl_selected_distro.as_deref()
                                        })
                                    {
                                        shell.fm.wsl_selected_distro = list
                                            .iter()
                                            .find(|d| d.is_default)
                                            .or_else(|| list.first())
                                            .map(|d| d.name.clone());
                                    }
                                    shell.fm.wsl_distros = list;
                                    shell.fm.wsl_distros_error = None;
                                    if matches!(
                                        shell.fm.overlay,
                                        Some(FmOverlay::AddProjectModal {
                                            host: HostKind::Wsl,
                                            ..
                                        })
                                    ) && !shell.fm.wsl_browser.loading
                                        && (shell.fm.wsl_browser.entries.is_empty()
                                            || shell.fm.wsl_browser.loaded_distro
                                                != shell.fm.wsl_selected_distro)
                                    {
                                        if let Some(distro) = shell.fm.wsl_selected_distro.clone() {
                                            shell.fm.wsl_browser.loading = true;
                                            shell.fm.wsl_browser.error = None;
                                            shell.fm.wsl_browser.loaded_distro =
                                                Some(distro.clone());
                                            shell.runtime.list_wsl_dirs_async(&distro, "~");
                                        }
                                    }
                                }
                                Err(err) => {
                                    shell.fm.wsl_distros_error = Some(err.message);
                                }
                            }
                            probe_updated = true;
                        }
                        if let Some(dir_res) = shell.runtime.take_wsl_dir_results() {
                            shell.apply_wsl_dir_result(dir_res);
                            probe_updated = true;
                        }
                        for (profile_id, result) in probe_results {
                            if let Some(state_key) = profile_id.strip_prefix("install-dep:") {
                                let status = match result {
                                    Ok(version) => {
                                        crate::fm_state::InstallDepStatus::Available(version)
                                    }
                                    Err(_) => crate::fm_state::InstallDepStatus::Missing,
                                };
                                shell
                                    .fm
                                    .install_dep_probes
                                    .insert(state_key.to_owned(), status);
                                probe_updated = true;
                                continue;
                            }
                            if let Some(rest) = profile_id.strip_prefix("wsl-agent:") {
                                if let Some((distro, bin)) = rest.split_once(':') {
                                    let entry = shell
                                        .fm
                                        .wsl_agent_versions
                                        .entry(distro.to_owned())
                                        .or_default();
                                    let msg = match result {
                                        Ok(version) => {
                                            entry.insert(bin.to_owned(), version.clone());
                                            format!("WSL ({distro}) {bin} 检测通过：{version}")
                                        }
                                        Err(_) => {
                                            entry.insert(bin.to_owned(), "未安装".to_owned());
                                            format!("WSL ({distro}) 未检测到 {bin}")
                                        }
                                    };
                                    shell.fm.wsl_probing_distros.remove(distro);
                                    shell.fm.toast = Some(ToastNotice {
                                        message: msg,
                                        can_undo: false,
                                    });
                                    shell.fm.probing_profile = None;
                                    probe_updated = true;
                                    continue;
                                }
                            }
                            let target_id = ProfileId::from_raw(profile_id);
                            let silent = shell.silent_probe_ids.remove(&target_id);
                            let in_batch = shell.fm.probing_batch_ids.remove(&target_id);
                            let suppress_toast = silent || in_batch;
                            match result {
                                Ok(version) => match shell
                                    .core
                                    .mark_profile_verified(&target_id, &version)
                                {
                                    Ok(profile) => {
                                        if !suppress_toast {
                                            let warning = arcpi_contract::version_compat_warning(
                                                profile.kind,
                                                &version,
                                            )
                                            .map(|text| format!("；{text}"))
                                            .unwrap_or_default();
                                            shell.fm.toast = Some(ToastNotice {
                                                message: format!(
                                                    "{} 检测通过：{}{warning}",
                                                    profile.name, version
                                                ),
                                                can_undo: false,
                                            });
                                        }
                                    }
                                    Err(err) => {
                                        if !suppress_toast {
                                            shell.fm.toast = Some(ToastNotice {
                                                message: format!(
                                                    "保存检测结果失败：{}",
                                                    err.message
                                                ),
                                                can_undo: false,
                                            });
                                        }
                                    }
                                },
                                Err(err) => {
                                    if !suppress_toast {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: err.message,
                                            can_undo: false,
                                        });
                                    }
                                }
                            }
                            shell.refresh_profiles();
                            if shell.silent_probe_ids.is_empty() {
                                shell.fm.initial_probe_done = true;
                            }
                            if in_batch && shell.fm.probing_batch_ids.is_empty() {
                                shell.fm.probing_all_profiles = false;
                                let verified = shell
                                    .fm
                                    .profiles
                                    .iter()
                                    .filter(|p| p.detected_version.is_some())
                                    .count();
                                let total = shell.fm.profiles.len();
                                shell.fm.toast = Some(ToastNotice {
                                    message: format!("检测完成：{verified}/{total} 个 Agent 可用"),
                                    can_undo: false,
                                });
                            }
                            if shell.fm.probing_profile.as_ref() == Some(&target_id) {
                                shell.fm.probing_profile = None;
                            }
                            probe_updated = true;
                        }
                        if probe_updated {
                            cx.notify();
                        }
                        let mut terminal_updated = false;
                        let active_rp_tab_id = if shell.fm.right_panel.open {
                            shell
                                .fm
                                .right_panel
                                .active_tab()
                                .filter(|t| t.mode == RightPanelMode::Terminal)
                                .map(|t| t.id)
                        } else {
                            None
                        };
                        let can_resize_term = !shell.right_panel_spring.is_animating()
                            && shell.right_panel_drag.is_none();
                        for tab in &mut shell.fm.right_panel.tabs {
                            if tab.mode != RightPanelMode::Terminal || !tab.term_started {
                                continue;
                            }
                            let is_visible = Some(tab.id) == active_rp_tab_id;
                            if is_visible {
                                let blink_on = (now
                                    .duration_since(shell.terminal_blink_epoch)
                                    .as_millis()
                                    / 530)
                                    .is_multiple_of(2);
                                if shell.terminal_blink_on != blink_on {
                                    shell.terminal_blink_on = blink_on;
                                    terminal_updated = true;
                                }
                            }
                            let term_id = format!("right-term-{}", tab.id);
                            if is_visible && can_resize_term {
                                let vp = shell
                                    .right_terminal_viewports
                                    .borrow()
                                    .get(&tab.id)
                                    .map(|c| c.get())
                                    .unwrap_or((0.0, 0.0));
                                if vp.0 > 32.0 && vp.1 > 32.0 {
                                    let (cell_w, cell_h) = shell
                                        .right_terminal_cells
                                        .borrow()
                                        .get(&tab.id)
                                        .map(|c| c.get())
                                        .unwrap_or((
                                            crate::right_panel::terminal_pty::CELL_W,
                                            crate::right_panel::terminal_pty::CELL_H,
                                        ));
                                    let (cols, rows) =
                                        crate::right_panel::terminal_pty::compute_terminal_grid_size_with_cell(
                                            vp.0, vp.1, cell_w, cell_h,
                                        );
                                    if (cols, rows) != tab.term_viewport_cells
                                        && shell
                                            .runtime
                                            .terminal_resize(&term_id, cols, rows)
                                            .is_ok()
                                    {
                                        tab.term_viewport_cells = (cols, rows);
                                    }
                                }
                            }
                            if is_visible {
                                if let Some(snap) = shell.runtime.terminal_snapshot(&term_id) {
                                    let changed = tab.term_snapshot.as_ref().is_none_or(|prev| {
                                        prev.revision != snap.revision
                                            || prev.scroll_offset != snap.scroll_offset
                                            || prev.cols != snap.cols
                                            || prev.rows != snap.rows
                                    });
                                    if changed {
                                        tab.term_snapshot = Some(snap);
                                        terminal_updated = true;
                                    }
                                }
                            }
                            let chunk = shell.runtime.terminal_drain(&term_id);
                            if !chunk.is_empty() {
                                tab.term_output.push_str(&normalize_terminal_output(&chunk));
                                if tab.term_output.len() > 200_000 {
                                    let mut cut = tab.term_output.len() - 200_000;
                                    while cut < tab.term_output.len()
                                        && !tab.term_output.is_char_boundary(cut)
                                    {
                                        cut += 1;
                                    }
                                    tab.term_output.drain(..cut);
                                }
                                terminal_updated = true;
                            }
                            for event in shell.runtime.terminal_take_events(&term_id) {
                                match event {
                                    arcpi_contract::TerminalRuntimeEvent::Cwd(path) => {
                                        if tab.term_cwd.as_deref() != Some(path.as_str()) {
                                            tab.term_cwd = Some(path);
                                            terminal_updated = true;
                                        }
                                    }
                                    arcpi_contract::TerminalRuntimeEvent::Bell => {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: "终端响铃".to_owned(),
                                            can_undo: false,
                                        });
                                    }
                                    arcpi_contract::TerminalRuntimeEvent::Notify {
                                        title,
                                        body,
                                    } => {
                                        let message = if title.is_empty() {
                                            body
                                        } else if body.is_empty() {
                                            title
                                        } else {
                                            format!("{title}：{body}")
                                        };
                                        if !message.is_empty() {
                                            shell.fm.toast = Some(ToastNotice {
                                                message,
                                                can_undo: false,
                                            });
                                        }
                                    }
                                    arcpi_contract::TerminalRuntimeEvent::Clipboard(text) => {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                    }
                                    arcpi_contract::TerminalRuntimeEvent::Link { .. } => {}
                                    arcpi_contract::TerminalRuntimeEvent::Graphics(graphics) => {
                                        tab.term_images.apply(graphics);
                                        terminal_updated = true;
                                    }
                                }
                            }
                            let query = tab.term_search.value.trim().to_owned();
                            let history_key = format!(
                                "{query}\u{1}{}\u{1}{}\u{1}{}",
                                tab.term_search_case_sensitive,
                                tab.term_search_whole_word,
                                tab.term_search_regex
                            );
                            if query.is_empty() {
                                if tab.term_search_history.is_some()
                                    || !tab.term_search_matches.is_empty()
                                    || !tab.term_history_key.is_empty()
                                {
                                    tab.term_search_history = None;
                                    tab.term_search_matches.clear();
                                    tab.term_history_key.clear();
                                    tab.term_search_match_idx = 0;
                                    terminal_updated = true;
                                }
                            } else if tab.term_history_key != history_key
                                || tab.term_search_history.is_none()
                            {
                                tab.term_search_history = shell
                                    .runtime
                                    .terminal_history_text(&term_id, 5000);
                                tab.term_search_matches = tab
                                    .term_search_history
                                    .as_ref()
                                    .map(|history| {
                                        crate::right_panel::terminal_pty::find_history_matches(
                                            history,
                                            &query,
                                            tab.term_search_case_sensitive,
                                            tab.term_search_whole_word,
                                            tab.term_search_regex,
                                        )
                                    })
                                    .unwrap_or_default();
                                tab.term_history_key = history_key;
                                tab.term_search_match_idx = 0;
                                terminal_updated = true;
                            }
                            let running = shell.runtime.terminal_is_running(&term_id);
                            if tab.term_running && !running {
                                if let Some(bytes) =
                                    shell.runtime.terminal_recent_output(&term_id)
                                {
                                    if !bytes.is_empty() {
                                        tab.term_recent_output = Some(
                                            String::from_utf8_lossy(&bytes).into_owned(),
                                        );
                                    }
                                }
                            }
                            if tab.term_running != running {
                                tab.term_running = running;
                                terminal_updated = true;
                            }
                            let exit_code = if running {
                                None
                            } else {
                                shell.runtime.terminal_exit_code(&term_id)
                            };
                            if tab.term_exit_code != exit_code {
                                tab.term_exit_code = exit_code;
                                terminal_updated = true;
                            }
                            if !running && !tab.term_running && tab.term_started {
                                tab.term_started = false;
                                terminal_updated = true;
                            }
                        }
                        if terminal_updated {
                            cx.notify();
                        }
                        // 对齐 Kettu `MessageScroller`：处于贴底跟随时平滑追随最新流式输出
                        if active_updated && shell.chat_stick_to_bottom {
                            let max_y = f32::from(shell.chat_scroll.max_offset().y).max(0.0);
                            let cur_y = f32::from(shell.chat_scroll.offset().y);
                            if max_y > 0.0 && (max_y + cur_y) > 1.0 {
                                shell.chat_scroll_spring.set_target(-max_y);
                            }
                        }
                        let platform_events = shell.runtime.take_platform_events();
                        if !platform_events.is_empty() {
                            shell.handle_platform_events(platform_events, cx);
                        }
                        // 空闲上下文自动压缩：仅在进程存活且非流式回合时发送一次 `/compact`。
                        for key in shell.idle_compact.take_due(now) {
                            let ready = shell.live_sessions.contains_key(&key)
                                && shell
                                    .fm
                                    .chat_threads
                                    .get(&key)
                                    .is_some_and(|thread| !thread.is_streaming);
                            if ready && shell.fm.active_thread_db_session(&key).is_some() {
                                shell.submit_live_prompt_for_tab(&key, "/compact", &[], cx);
                            }
                        }
                        let tick_due = any_streaming
                            && last_tick_notify.elapsed() >= Duration::from_millis(100);
                        if has_stream_event {
                            pending_stream_notify = true;
                        }
                        let stream_flush_due = pending_stream_notify
                            && last_stream_notify.elapsed() >= STREAM_FLUSH_INTERVAL;
                        if has_immediate_event || stream_flush_due || tick_due || remote_updated {
                            let now_notify = std::time::Instant::now();
                            last_tick_notify = now_notify;
                            if has_immediate_event || stream_flush_due {
                                last_stream_notify = now_notify;
                                pending_stream_notify = false;
                            }
                            cx.notify();
                        }
                        if last_ui_persist.elapsed() >= Duration::from_millis(500) {
                            shell.persist_ui_state_if_dirty();
                            last_ui_persist = std::time::Instant::now();
                        }
                        let _ = had_events;
                        // 轮询器常驻以消费托盘/通知点击等平台事件；无活动任务时已降频到 180ms。
                        let _ = (&shell.live_sessions, &shell.fm.probing_profile);
                        true
                        })
                    })
                    .unwrap_or(true);
                if !keep_polling {
                    break;
                }
            }
        })
        .detach();
    }
    pub(crate) fn run_palette_target(&mut self, target: PaletteTarget, cx: &mut Context<Self>) {
        self.fm.overlay = None;
        match target {
            PaletteTarget::Navigate(path) => self.fm.navigate_current(path),
            PaletteTarget::Command("new_folder") => self.fm.create_folder(None),
            PaletteTarget::Command("toggle_dual") => {
                self.fm.dual_pane_enabled = !self.fm.dual_pane_enabled;
                if !self.fm.dual_pane_enabled {
                    self.fm.focused_secondary = false;
                } else if !std::path::Path::new(&self.fm.secondary_path).is_dir() {
                    let active = self.fm.active_tab().path.clone();
                    self.fm.secondary_path = active.clone();
                    self.fm.secondary_history = vec![active];
                    self.fm.secondary_history_idx = 0;
                }
            }
            PaletteTarget::Command("toggle_preview") => {
                self.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                return;
            }
            PaletteTarget::Command("toggle_ops") => {
                self.toggle_aux_panel(AuxiliaryPanel::Operations, cx);
                return;
            }
            PaletteTarget::Command("toggle_hidden") => {
                self.fm.show_hidden = !self.fm.show_hidden;
            }
            PaletteTarget::Command("toggle_sidebar") => {
                self.fm.sidebar_collapsed = !self.fm.sidebar_collapsed;
            }
            PaletteTarget::Command("open_settings") => {
                self.fm.open_settings_page();
            }
            PaletteTarget::Command("new_worktree_chat") => {
                let Some(repo_str) = self.fm.active_project_path() else {
                    self.fm.toast = Some(ToastNotice {
                        message: "请先选择一个本机 Git 项目目录".to_owned(),
                        can_undo: false,
                    });
                    cx.notify();
                    return;
                };
                let repo_dir = PathBuf::from(&repo_str);
                let Some(_info) = arcpi_core::detect_git_repo(&repo_dir) else {
                    self.fm.toast = Some(ToastNotice {
                        message: "当前项目不是 Git 仓库，无法创建 Worktree".to_owned(),
                        can_undo: false,
                    });
                    cx.notify();
                    return;
                };
                let repo_name = repo_dir
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "repo".to_owned());
                let stamp = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let branch = format!("wt/session-{stamp}");
                let wt_name = format!("session-{stamp}");
                let wt_dir = repo_dir
                    .parent()
                    .unwrap_or(&repo_dir)
                    .join(format!("{repo_name}-worktrees"))
                    .join(&wt_name);
                match arcpi_core::create_worktree(&repo_dir, &branch, &wt_dir) {
                    Ok(()) => {
                        let wt_path = wt_dir.to_string_lossy().into_owned();
                        let host = crate::fm_state::HostKind::for_project_path(&wt_path);
                        let pid = self.fm.add_host_project(host, wt_path);
                        if let Some(pid) = pid {
                            self.fm.open_new_chat_tab(Some(pid));
                            self.nav_open_spring.snap_to(0.0);
                        }
                        self.fm.toast = Some(ToastNotice {
                            message: format!("已创建独立 Worktree：{branch}"),
                            can_undo: false,
                        });
                    }
                    Err(err) => {
                        self.fm.toast = Some(ToastNotice {
                            message: format!("创建 Worktree 失败：{}", err.message),
                            can_undo: false,
                        });
                    }
                }
            }
            PaletteTarget::Command("export_chat") => {
                let tab_key = self.fm.active_tab().chat_key().to_owned();
                self.export_chat_markdown_for_tab(&tab_key, cx);
                return;
            }
            PaletteTarget::Command("open_terminal") => {
                self.fm.set_right_panel_mode(RightPanelMode::Terminal);
                self.fm.right_terminal_focused = true;
                self.fm.overlay = None;
                cx.notify();
                return;
            }
            PaletteTarget::Command("show_shortcuts") => {
                self.fm.overlay = Some(FmOverlay::ShortcutsHelp);
                cx.notify();
                return;
            }
            PaletteTarget::Command("toggle_reduce_motion") => {
                self.fm.settings.reduce_motion = !self.fm.settings.reduce_motion;
                crate::motion::set_reduce_motion(self.fm.settings.reduce_motion);
                self.fm.toast = Some(ToastNotice {
                    message: if self.fm.settings.reduce_motion {
                        "已开启减少动画".to_owned()
                    } else {
                        "已关闭减少动画".to_owned()
                    },
                    can_undo: false,
                });
            }
            PaletteTarget::Command("theme_dark") => {
                self.set_arke_theme(ArkeTheme::Dark, cx);
                return;
            }
            PaletteTarget::Command("theme_gray") => {
                self.set_arke_theme(ArkeTheme::Gray, cx);
                return;
            }
            PaletteTarget::Command("theme_light") => {
                self.set_arke_theme(ArkeTheme::Light, cx);
                return;
            }
            PaletteTarget::Command("theme_jade") => {
                self.set_arke_theme(ArkeTheme::Jade, cx);
                return;
            }
            PaletteTarget::Command("theme_paper") => {
                self.set_arke_theme(ArkeTheme::Paper, cx);
                return;
            }
            PaletteTarget::Command("theme_mist") => {
                self.set_arke_theme(ArkeTheme::Mist, cx);
                return;
            }
            PaletteTarget::Command(_) => {}
            PaletteTarget::OpenSession {
                project_id,
                session_id,
            } => {
                let info = self.fm.host_project_by_id(project_id).and_then(|project| {
                    project
                        .sessions
                        .iter()
                        .find(|session| session.id == session_id)
                        .map(|session| {
                            (
                                project.name.clone(),
                                session.title.clone(),
                                session.agent.clone(),
                                session.db_session_id.clone(),
                            )
                        })
                });
                if let Some((project_name, title, agent, db_session_id)) = info {
                    if let Some(db_id) = db_session_id {
                        self.open_persisted_session(&project_name, &title, &agent, &db_id, cx);
                    } else {
                        self.fm.open_session_tab(&project_name, &title, &agent);
                        self.spawn_git_probe_if_needed(cx);
                    }
                }
            }
            PaletteTarget::NewChatInProject { project_id } => {
                self.fm.open_new_chat_tab(Some(project_id));
                self.nav_open_spring.snap_to(0.0);
            }
        }
        cx.notify();
    }

    pub(crate) fn respond_to_approval_with_feedback(
        &mut self,
        tab_key: &str,
        external_request_id: &str,
        allow: bool,
        feedback: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self
            .live_sessions
            .get(tab_key)
            .cloned()
            .or_else(|| self.fm.active_thread_db_session(tab_key))
        else {
            return;
        };
        let decision = if allow {
            ApprovalDecision::AllowOnce
        } else {
            ApprovalDecision::Deny
        };
        self.decision_selections.remove(external_request_id);
        self.fm.approval_text_answers.remove(external_request_id);
        // C3：先在 SQLite 原子落定，仅 changed == 1 才允许回传子进程
        match self.live_store.resolve_approval(
            &mut self.core,
            &session_id,
            external_request_id,
            decision,
        ) {
            Ok(true) => {
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
                let cmd = AgentCommand::RespondApproval {
                    session_id: session_id.clone(),
                    external_request_id: external_request_id.to_owned(),
                    decision,
                    feedback,
                };
                if let Err(err) = self.runtime.send_command(&session_id, cmd) {
                    self.fm
                        .record_live_error(tab_key, format!("回传审批失败：{}", err.message));
                }
            }
            Ok(false) => {
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
            }
            Err(err) => {
                self.fm
                    .resolve_pending_approval(tab_key, external_request_id);
                self.fm
                    .record_live_error(tab_key, format!("记录审批决议失败：{}", err.message));
            }
        }
        cx.notify();
    }

    /// 从指定助手消息分叉：真实会话落库为可续聊的新会话，UI 保留完整执行过程副本。
    pub(crate) fn fork_chat_at_message_persisted(
        &mut self,
        tab_key: &str,
        asst_mi: usize,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(thread) = self.fm.chat_threads.get(tab_key) else {
            self.fm.toast = Some(ToastNotice {
                message: "无法分叉当前回复".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return false;
        };
        let assistant_count = thread
            .items
            .iter()
            .take(asst_mi.saturating_add(1))
            .filter(|item| matches!(item, ChatMessageItem::Assistant { .. }))
            .count();
        let Some(source_db) = thread.db_session_id.clone() else {
            let ok = self.fm.fork_chat_at_message(tab_key, asst_mi).is_some();
            self.fm.toast = Some(ToastNotice {
                message: if ok {
                    "已从该回复分叉出新会话".to_owned()
                } else {
                    "无法分叉当前回复".to_owned()
                },
                can_undo: false,
            });
            cx.notify();
            return ok;
        };
        if assistant_count == 0 {
            self.fm.toast = Some(ToastNotice {
                message: "所选位置没有可复制的助手回复".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return false;
        }
        let base_title = self
            .fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == tab_key)
            .and_then(|tab| tab.path.rsplit('/').next())
            .unwrap_or("会话")
            .to_owned();
        let short_base: String = base_title.chars().take(18).collect();
        let new_title = format!("{short_base} (分叉)");
        let forked_session =
            match self
                .core
                .fork_session_at_assistant(&source_db, &new_title, assistant_count)
            {
                Ok(session) => session,
                Err(err) => {
                    self.fm.toast = Some(ToastNotice {
                        message: format!("分叉会话落库失败：{}", err.message),
                        can_undo: false,
                    });
                    cx.notify();
                    return false;
                }
            };
        let Some(new_key) = self.fm.fork_chat_at_message(tab_key, asst_mi) else {
            let _ = self.core.soft_delete_session(&forked_session.id);
            self.fm.toast = Some(ToastNotice {
                message: "无法分叉当前回复".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return false;
        };
        let parent_external_id = self
            .fm
            .chat_threads
            .get(tab_key)
            .and_then(|thread| thread.external_session_id.clone());
        let agent_label = self
            .fm
            .chat_threads
            .get(tab_key)
            .map(|thread| thread.agent_label.clone())
            .unwrap_or_default();
        let native_fork = self.fm.chat_threads.get(tab_key).is_some_and(|thread| {
            crate::prompt_queue::fork_can_use_native_context(
                &thread.items,
                asst_mi,
                parent_external_id.is_some(),
            )
        });
        if let Some(forked) = self.fm.chat_threads.get_mut(&new_key) {
            forked.db_session_id = Some(forked_session.id.clone());
            if native_fork {
                forked.external_session_id = parent_external_id;
                forked.launch_fork_session = true;
            } else {
                forked.external_session_id = None;
                forked.launch_fork_session = false;
            }
        }
        if let Some(snapshot) = self.fm.launch_snapshots.get_mut(&new_key) {
            snapshot.fork_session = native_fork;
        }
        if !native_fork {
            // 中间位置分叉或父会话无外部 ID：下次发送用 DB 复制的历史前缀走交接上下文。
            self.fm
                .pending_agent_handoff
                .insert(new_key.clone(), agent_label);
        }
        // 同步侧栏中的新会话条目（与 SQLite 新会话一致）。
        self.fm.restore_sessions_from_core(&self.core);
        self.fm.toast = Some(ToastNotice {
            message: "已从该回复分叉出新会话（可继续对话并持久化）".to_owned(),
            can_undo: false,
        });
        cx.notify();
        true
    }

    /// 将排队项以 `StreamingBehavior::Steer` 立即引导到当前活跃回合。
    pub(crate) fn steer_queued_prompt(&mut self, tab_key: &str, id: u64, cx: &mut Context<Self>) {
        let Some((removed, _anchor)) = self.fm.remove_queued_prompt(tab_key, id) else {
            return;
        };
        let Some(session_id) = self
            .live_sessions
            .get(tab_key)
            .cloned()
            .or_else(|| self.fm.active_thread_db_session(tab_key))
        else {
            self.fm.enqueue_chat_prompt(tab_key, &removed.text);
            cx.notify();
            return;
        };
        let client_msg_id = MessageId::new_v7().to_string();
        if let Err(err) =
            self.live_store
                .prepare_turn(&mut self.core, &session_id, &client_msg_id, &removed.text)
        {
            self.fm
                .record_live_error(tab_key, format!("引导记录失败：{}", err.message));
            cx.notify();
            return;
        }
        let cmd = AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id,
            text: removed.text.clone(),
            streaming_behavior: Some(arcpi_contract::StreamingBehavior::Steer),
            attachments: Vec::new(),
        };
        if let Err(err) = self.runtime.send_command(&session_id, cmd) {
            self.fm
                .record_live_error(tab_key, format!("立即引导发送失败：{}", err.message));
        } else {
            if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
                thread.items.push(ChatMessageItem::User {
                    text: removed.text,
                    source: "引导".to_owned(),
                    timestamp: "刚刚".to_owned(),
                });
                thread.touch_view();
            }
            self.fm.toast = Some(ToastNotice {
                message: "已作为立即引导发送".to_owned(),
                can_undo: false,
            });
            self.request_scroll_to_bottom();
        }
        cx.notify();
    }

    /// 从本地 Agent `.jsonl` 会话日志回填历史真实计量与「每次请求」明细（对齐 Kettu `model-requests`）。
    pub(crate) fn hydrate_thread_telemetry_from_transcript(&mut self, tab_key: &str) {
        let Some(ext_id) = self
            .fm
            .chat_threads
            .get(tab_key)
            .and_then(|t| t.external_session_id.clone())
            .filter(|s| !s.trim().is_empty())
        else {
            return;
        };
        let cwd = self
            .fm
            .chat_threads
            .get(tab_key)
            .and_then(|t| t.db_session_id.as_ref())
            .and_then(|id| self.core.get_session(id).ok().flatten())
            .map(|s| s.cwd)
            .or_else(|| self.fm.project_path_for_chat_key(tab_key))
            .unwrap_or_default();
        if let Some(tel) = self.runtime.load_transcript_telemetry(&cwd, &ext_id) {
            self.fm.hydrate_thread_from_transcript(tab_key, &tel);
        }
    }

    /// 启动时为全部已恢复的历史会话回填 `.jsonl` 真实计量。
    pub(crate) fn hydrate_all_restored_transcripts(&mut self) {
        let keys: Vec<String> = self
            .fm
            .chat_threads
            .iter()
            .filter(|(_, t)| t.external_session_id.is_some())
            .map(|(k, _)| k.clone())
            .collect();
        for key in keys {
            self.hydrate_thread_telemetry_from_transcript(&key);
        }
    }

    pub(crate) fn dispatch_live_agent_message(
        &mut self,
        tab_key: String,
        project_dir: PathBuf,
        prompt: String,
        attachments: Vec<arcpi_contract::AgentAttachment>,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.fm.active_thread_db_session(&tab_key) else {
            self.fm
                .record_live_error(&tab_key, "缺少本地会话记录，无法发送".to_owned());
            return;
        };

        // 运行时进程已退出但 UI 仍保留 live 映射时，先清理再走重新启动/resume 分支。
        if let Some(sid) = self.live_sessions.get(&tab_key).cloned() {
            if !self.runtime.session_is_running(&sid) {
                self.runtime.stop_session(&sid);
                self.live_sessions.remove(&tab_key);
                self.session_to_tab.remove(&sid);
            }
        }

        let handoff_from = self.fm.pending_agent_handoff.get(&tab_key).cloned();
        let thread_has_external_id = self
            .fm
            .chat_threads
            .get(&tab_key)
            .and_then(|thread| thread.external_session_id.as_deref())
            .is_some_and(|id| !id.trim().is_empty());
        let session_has_external_id = self
            .core
            .get_session(&session_id)
            .ok()
            .flatten()
            .is_some_and(|session| session.external_session_id.is_some());
        let handoff_prompt = if self.live_sessions.contains_key(&tab_key)
            || thread_has_external_id
            || session_has_external_id
        {
            None
        } else {
            let history: Vec<(String, String)> = self
                .core
                .list_messages_page(&session_id, None, 60)
                .unwrap_or_default()
                .into_iter()
                .filter(|message| message.role == "user" || message.role == "assistant")
                .map(|message| (message.role, message.content))
                .collect();
            let tool_summaries: Vec<String> = self
                .core
                .list_recent_tool_calls(&session_id, 10)
                .unwrap_or_default()
                .into_iter()
                .map(|call| {
                    let raw_input = call.input_json.replace(['\r', '\n'], " ");
                    let mut input: String = raw_input.trim().chars().take(120).collect();
                    if raw_input.trim().chars().count() > 120 {
                        input.push('…');
                    }
                    let status = match call.status {
                        arcpi_contract::ToolCallStatus::Succeeded => "ok",
                        arcpi_contract::ToolCallStatus::Failed => "failed",
                        arcpi_contract::ToolCallStatus::Cancelled => "cancelled",
                        arcpi_contract::ToolCallStatus::Running => "running",
                    };
                    format!("{}({}) [{}]", call.name, input, status)
                })
                .collect();
            let to_agent = self
                .fm
                .chat_threads
                .get(&tab_key)
                .map(|thread| thread.agent_label.clone())
                .unwrap_or_default();
            let from_agent = handoff_from.as_deref().unwrap_or("先前 Agent");
            crate::chat_text::build_handoff_prompt(
                from_agent,
                &to_agent,
                &history,
                &tool_summaries,
                &prompt,
            )
        };

        // 先落库用户消息并推进状态机（client_msg_id 用 UUIDv7，避免重启后计数冲突）
        let client_msg_id = MessageId::new_v7().to_string();
        if let Err(err) =
            self.live_store
                .prepare_turn(&mut self.core, &session_id, &client_msg_id, &prompt)
        {
            self.fm
                .record_live_error(&tab_key, format!("写入会话消息失败：{}", err.message));
            return;
        }

        if !self.live_sessions.contains_key(&tab_key) {
            let session_record = self.core.get_session(&session_id).ok().flatten();
            let kind = session_record
                .as_ref()
                .map(|session| session.agent_kind)
                .unwrap_or_else(|| {
                    agent_kind_from_label(self.fm.active_tab().agent.as_deref().unwrap_or("Claude"))
                });
            let launch = self.fm.chat_threads.get(&tab_key).map(|thread| {
                (
                    thread.launch_profile_id.clone(),
                    thread.launch_model.clone(),
                    thread.launch_permission,
                )
            });
            let persisted_snapshot = self.fm.launch_snapshots.get(&tab_key).cloned();
            let launch_profile_id = launch
                .as_ref()
                .and_then(|(id, _, _)| id.clone())
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.profile_id.clone())
                })
                .or_else(|| {
                    session_record
                        .as_ref()
                        .map(|session| session.profile_id.clone())
                });
            let profile = launch_profile_id
                .as_ref()
                .and_then(|id| self.core.get_profile(id).ok().flatten())
                .filter(|profile| profile.kind == kind);
            let resume_id = self
                .fm
                .chat_threads
                .get(&tab_key)
                .and_then(|t| t.external_session_id.clone())
                .or_else(|| {
                    session_record
                        .as_ref()
                        .and_then(|session| session.external_session_id.clone())
                });
            let executable = profile
                .as_ref()
                .map(|p| p.executable.trim().to_owned())
                .filter(|executable| !executable.is_empty())
                .unwrap_or_else(|| agent_executable_default(kind).to_owned());
            let snapshot_model = launch
                .as_ref()
                .and_then(|(_, model, _)| model.clone())
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.model.clone())
                });
            let model = snapshot_model
                .filter(|model| !model.trim().is_empty())
                .or_else(|| {
                    profile
                        .as_ref()
                        .and_then(|p| p.default_model.clone())
                        .filter(|model| !model.trim().is_empty())
                })
                .or_else(|| {
                    if self.fm.new_chat.model_explicit {
                        match kind {
                            AgentKind::Claude => {
                                real_claude_model_arg(&self.fm.new_chat.model_name)
                            }
                            _ => {
                                let trimmed = self.fm.new_chat.model_name.trim();
                                (!trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("default"))
                                    .then(|| trimmed.to_owned())
                            }
                        }
                    } else {
                        None
                    }
                });
            let permission_mode = launch
                .as_ref()
                .and_then(|(_, _, permission)| *permission)
                .or_else(|| persisted_snapshot.as_ref().and_then(|s| s.permission))
                .or_else(|| profile.as_ref().map(|p| p.permission_mode))
                .unwrap_or_else(|| commands::map_approval_to_permission(self.fm.new_chat.approval));
            let effort = self
                .fm
                .chat_threads
                .get(&tab_key)
                .and_then(|thread| thread.launch_effort.clone())
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.effort.clone())
                });
            let fast_mode = self
                .fm
                .chat_threads
                .get(&tab_key)
                .and_then(|thread| thread.launch_fast_mode)
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.fast_mode)
                });
            let ultracode = self
                .fm
                .chat_threads
                .get(&tab_key)
                .and_then(|thread| thread.launch_ultracode)
                .or_else(|| {
                    persisted_snapshot
                        .as_ref()
                        .and_then(|snapshot| snapshot.ultracode)
                });
            let extra_args = profile
                .as_ref()
                .map(|p| p.extra_args.clone())
                .unwrap_or_default();
            let fork_session = self
                .fm
                .chat_threads
                .get(&tab_key)
                .is_some_and(|thread| thread.launch_fork_session)
                || persisted_snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.fork_session);
            let attempted_resume = resume_id.is_some();
            let wsl_distro_for_err =
                arcpi_contract::wsl_target_for_path(&project_dir.to_string_lossy()).map(|(d, _)| d);
            let start_cmd = AgentCommand::StartSession {
                session_id: session_id.clone(),
                cwd: project_dir,
                executable,
                model,
                permission_mode,
                extra_args,
                resume_external_id: resume_id,
                fork_session,
                effort,
                fast_mode,
                ultracode,
                prompt_suggestions: self.fm.settings.ext.prompt_suggestions,
            };
            let label = agent_display_label(kind);
            if let Err(err) = self.runtime.ensure_started(kind, &start_cmd) {
                let message = format!("启动 {label} 失败：{}", err.message);
                self.fm.record_live_error(&tab_key, message.clone());
                if err.code == arcpi_contract::AppErrorCode::ProfileExecNotFound {
                    if let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) {
                        thread.missing_cli = Some(crate::fm_state::MissingCliContext {
                            kind,
                            profile_id: profile.as_ref().map(|p| p.id.clone()),
                            wsl_distro: wsl_distro_for_err,
                            error: err.message.clone(),
                        });
                    }
                }
                if let Err(persist_err) =
                    self.live_store
                        .fail_session(&mut self.core, &session_id, &message)
                {
                    tracing::warn!(
                        error = %persist_err.message,
                        "persist agent start failure failed"
                    );
                }
                return;
            }
            if let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) {
                thread.pending_resume = attempted_resume;
                thread.missing_cli = None;
            }
            if let Some(warning) = profile
                .as_ref()
                .and_then(|p| p.detected_version.as_deref())
                .and_then(|version| arcpi_contract::version_compat_warning(kind, version))
            {
                self.fm.toast = Some(ToastNotice {
                    message: warning,
                    can_undo: false,
                });
            }
            self.live_sessions
                .insert(tab_key.clone(), session_id.clone());
            self.session_to_tab
                .insert(session_id.clone(), tab_key.clone());
        }

        let outgoing_text = handoff_prompt.unwrap_or_else(|| prompt.clone());
        let msg_cmd = AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id,
            text: outgoing_text,
            streaming_behavior: None,
            attachments,
        };
        if let Err(err) = self.runtime.send_command(&session_id, msg_cmd) {
            let message = format!("发送消息给 Agent 失败：{}", err.message);
            self.fm.record_live_error(&tab_key, message.clone());
            self.runtime.stop_session(&session_id);
            self.live_sessions.remove(&tab_key);
            self.session_to_tab.remove(&session_id);
            if let Err(persist_err) =
                self.live_store
                    .fail_session(&mut self.core, &session_id, &message)
            {
                tracing::warn!(
                    error = %persist_err.message,
                    "persist claude send failure failed"
                );
            }
            return;
        }
        self.fm.pending_agent_handoff.remove(&tab_key);
        self.ensure_runtime_poller(cx);
    }
}

pub(super) fn adjusted_effort_for_model(
    catalog: &[arcpi_contract::AgentModelInfo],
    model: &str,
    current: Option<&str>,
) -> Option<String> {
    let info = catalog.iter().find(|info| {
        info.value.eq_ignore_ascii_case(model)
            || info
                .resolved_model
                .as_deref()
                .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
            || info.display_name.eq_ignore_ascii_case(model)
    })?;
    let levels: Vec<&str> = info
        .supported_effort_levels
        .iter()
        .map(String::as_str)
        .collect();
    if levels.is_empty() {
        return None;
    }
    let wanted = current.unwrap_or("medium");
    if levels
        .iter()
        .any(|level| level.eq_ignore_ascii_case(wanted))
    {
        return Some(wanted.to_ascii_lowercase());
    }
    const ORDER: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
    let rank = ORDER
        .iter()
        .position(|level| level.eq_ignore_ascii_case(wanted))
        .unwrap_or(1);
    levels
        .iter()
        .rev()
        .find(|level| {
            ORDER
                .iter()
                .position(|candidate| candidate.eq_ignore_ascii_case(level))
                .is_some_and(|candidate_rank| candidate_rank <= rank)
        })
        .or_else(|| levels.first())
        .map(|level| (*level).to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjusted_effort_for_model_clamps_to_supported_levels() {
        let catalog = vec![arcpi_contract::AgentModelInfo {
            value: "sonnet".to_owned(),
            display_name: "Sonnet".to_owned(),
            supports_effort: true,
            supported_effort_levels: vec!["low".to_owned(), "medium".to_owned(), "high".to_owned()],
            ..Default::default()
        }];
        assert_eq!(
            adjusted_effort_for_model(&catalog, "sonnet", Some("max")).as_deref(),
            Some("high")
        );
        assert_eq!(
            adjusted_effort_for_model(&catalog, "sonnet", Some("low")).as_deref(),
            Some("low")
        );
        assert_eq!(
            adjusted_effort_for_model(&catalog, "sonnet", None).as_deref(),
            Some("medium")
        );
        assert_eq!(
            adjusted_effort_for_model(&catalog, "unknown", Some("high")),
            None
        );
    }

    #[test]
    fn stream_only_event_classification_keeps_structural_events_immediate() {
        use arcpi_contract::{AgentEvent, ApprovalKind};
        assert!(is_stream_only_event(&AgentEvent::MessageDelta {
            text: "hi".to_owned(),
        }));
        assert!(is_stream_only_event(&AgentEvent::ThinkingDelta {
            text: "hmm".to_owned(),
        }));
        assert!(!is_stream_only_event(&AgentEvent::ApprovalRequested {
            external_request_id: "r1".to_owned(),
            kind: ApprovalKind::CommandExec,
            summary: "cmd".to_owned(),
            details_json: "{}".to_owned(),
            options: vec![],
        }));
        assert!(!is_stream_only_event(&AgentEvent::TurnCompleted {
            usage: None,
        }));
        assert!(!is_stream_only_event(&AgentEvent::ProcessExited {
            exit_code: Some(0),
            stderr_summary: None,
        }));
    }
}
