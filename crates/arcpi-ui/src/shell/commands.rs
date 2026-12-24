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
            self.runtime
                .probe_wsl_executable_async(profile_id.as_str(), &distro, &executable);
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
            message: "无法启动会话：当前仅支持本机存在的真实项目目录，请检查项目路径或重新添加项目"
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

    /// 在 UI 线程执行远程桥接投递的 RPC 请求（保持 SQLite 与子进程唯一所有者）。
    pub(crate) fn process_remote_requests(&mut self) {
        loop {
            let Some(command) = self
                .remote
                .as_ref()
                .and_then(|bridge| bridge.requests.try_recv())
            else {
                break;
            };
            let result = {
                let mut runtime = crate::runtime::AgentRuntimeAdapter::new(self.runtime.as_mut());
                let mut ctx = arcpi_host::HostContext {
                    core: &mut self.core,
                    runtime: &mut runtime,
                    store: &mut self.live_store,
                };
                arcpi_host::dispatch_rpc(&mut ctx, &command.method, command.params.clone())
            };
            command.respond(result);
        }
    }

    /// 把已落库的 Agent 事件广播给远程客户端。
    pub(crate) fn publish_remote_event(&self, envelope: &arcpi_contract::AgentEventEnvelope) {
        if let Some(bridge) = self.remote.as_ref() {
            bridge.events.publish(envelope.clone());
        }
    }

    /// 挂载远程桥接（由桌面入口在窗口创建后注入）。
    pub fn attach_remote_bridge(&mut self, bridge: arcpi_host::RemoteHostBridge) {
        self.remote = Some(bridge);
    }

    /// 挂载远程访问控制器（由桌面入口在窗口创建后注入），并按持久化偏好尝试启动。
    pub fn attach_remote_access(
        &mut self,
        controller: Box<dyn arcpi_host::RemoteAccessController>,
    ) {
        self.remote_controller = Some(controller);
        self.remote_apply_preferences_inner();
    }

    fn remote_apply_preferences_inner(&mut self) {
        let desired = self.fm.settings.remote_enabled;
        let allow_lan = self.fm.settings.remote_allow_lan;
        let Some(controller) = self.remote_controller.as_mut() else {
            return;
        };
        if let Err(err) = controller.set_enabled(desired, allow_lan) {
            if desired {
                self.fm.settings.remote_enabled = false;
            }
            self.fm.toast = Some(ToastNotice {
                message: format!("远程访问启动失败：{}", err.message),
                can_undo: false,
            });
        }
        self.sync_remote_access();
    }

    pub(crate) fn remote_apply_preferences(&mut self, cx: &mut Context<Self>) {
        self.remote_apply_preferences_inner();
        cx.notify();
    }

    /// 轮询远程访问状态：把设备变更落盘并刷新设置页展示；返回状态是否有变化。
    pub(crate) fn sync_remote_access(&mut self) -> bool {
        let dirty_devices = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_devices());
        let mut changed = false;
        if let Some(devices) = dirty_devices {
            let records: Vec<arcpi_core::PairedDeviceRecord> = devices
                .into_iter()
                .map(|device| arcpi_core::PairedDeviceRecord {
                    id: device.id,
                    name: device.name,
                    public_key: device.public_key,
                    added_at: device.added_at_ms,
                })
                .collect();
            match self.core.replace_paired_devices(&records) {
                Ok(()) => changed = true,
                Err(err) => tracing::warn!(
                    error = %err.message,
                    "persist paired remote devices failed"
                ),
            }
        }
        let snapshot = self
            .remote_controller
            .as_ref()
            .map(|controller| controller.snapshot());
        if let Some(snapshot) = snapshot {
            let previous_pending = self.fm.settings.remote.pending_pairings.clone();
            let mut next = self.fm.settings.remote.clone();
            next.apply_snapshot(snapshot);
            if next != self.fm.settings.remote {
                let new_request = next
                    .pending_pairings
                    .iter()
                    .find(|request| {
                        !previous_pending
                            .iter()
                            .any(|previous| previous.id == request.id)
                    })
                    .map(|request| request.device_name.clone());
                if let Some(device_name) = new_request {
                    self.fm.toast = Some(ToastNotice {
                        message: format!(
                            "设备 {device_name} 请求配对，请在「设置 › 远程控制」确认"
                        ),
                        can_undo: false,
                    });
                }
                self.fm.settings.remote = next;
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn toggle_remote_access(&mut self, cx: &mut Context<Self>) {
        let next = !self.fm.settings.remote_enabled;
        self.fm.settings.remote_enabled = next;
        if !next {
            self.fm.settings.remote_allow_lan = false;
        }
        let allow_lan = self.fm.settings.remote_allow_lan;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_enabled(next, allow_lan));
        match result {
            Some(Ok(())) => {
                self.fm.toast = Some(ToastNotice {
                    message: if next {
                        "已启用 Android 远程访问".to_owned()
                    } else {
                        "已关闭 Android 远程访问".to_owned()
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                if next {
                    self.fm.settings.remote_enabled = false;
                }
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换远程访问失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {
                self.fm.settings.remote_enabled = false;
                self.fm.toast = Some(ToastNotice {
                    message: "远程访问服务未装配".to_owned(),
                    can_undo: false,
                });
            }
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn toggle_remote_lan(&mut self, cx: &mut Context<Self>) {
        if !self.fm.settings.remote_enabled {
            return;
        }
        let next = !self.fm.settings.remote_allow_lan;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_enabled(true, next));
        match result {
            Some(Ok(())) => {
                self.fm.settings.remote_allow_lan = next;
                self.fm.toast = Some(ToastNotice {
                    message: if next {
                        "已允许局域网访问（远程服务已重启）".to_owned()
                    } else {
                        "已限制为仅本机访问（远程服务已重启）".to_owned()
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换局域网访问失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn issue_remote_pairing(&mut self, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.issue_pairing());
        let message = match result {
            Some(Ok(())) => "已生成一次性配对链接（5 分钟内有效）".to_owned(),
            Some(Err(err)) => format!("生成配对链接失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn confirm_remote_pairing(
        &mut self,
        request_id: &str,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.confirm_pairing(request_id, accept));
        let message = match result {
            Some(Ok(())) => {
                if accept {
                    "已允许设备配对".to_owned()
                } else {
                    "已拒绝设备配对".to_owned()
                }
            }
            Some(Err(err)) => format!("处理配对请求失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn revoke_remote_device(&mut self, device_id: &str, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.revoke_device(device_id));
        let message = match result {
            Some(Ok(())) => "已撤销设备配对".to_owned(),
            Some(Err(err)) => format!("撤销设备失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn ensure_runtime_poller(&mut self, cx: &mut Context<Self>) {
        if self.runtime_poll_active {
            return;
        }
        self.runtime_poll_active = true;
        cx.spawn(async move |this, cx| {
            let mut last_tick_notify = std::time::Instant::now();
            let mut last_stream_notify = std::time::Instant::now();
            let mut pending_stream_notify = false;
            loop {
                // 流式生成期 16ms 批刷新（对齐 C10），空闲等待期降频至 120ms
                let (delay_ms, any_streaming) = this
                    .read_with(cx, |shell, _| {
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
                let keep_polling = this
                    .update(cx, |shell, cx| {
                        shell.process_remote_requests();
                        let remote_updated = shell.sync_remote_access();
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
                                        let ctx_pct = shell
                                            .fm
                                            .chat_threads
                                            .get(&tab_key)
                                            .map(|t| t.context_pct)
                                            .unwrap_or(0);
                                        let plan = crate::idle_compact::plan_idle_compact(
                                            crate::idle_compact::IdleCompactInput {
                                                agent: arcpi_contract::AgentKind::Claude,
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
                            let target_id = ProfileId::from_raw(profile_id);
                            match result {
                                Ok(version) => match shell
                                    .core
                                    .mark_profile_verified(&target_id, &version)
                                {
                                    Ok(profile) => {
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
                                    Err(err) => {
                                        shell.fm.toast = Some(ToastNotice {
                                            message: format!("保存检测结果失败：{}", err.message),
                                            can_undo: false,
                                        });
                                    }
                                },
                                Err(err) => {
                                    shell.fm.toast = Some(ToastNotice {
                                        message: err.message,
                                        can_undo: false,
                                    });
                                }
                            }
                            shell.refresh_profiles();
                            if shell.fm.probing_profile.as_ref() == Some(&target_id) {
                                shell.fm.probing_profile = None;
                            }
                            probe_updated = true;
                        }
                        if probe_updated {
                            cx.notify();
                        }
                        let mut terminal_updated = false;
                        for tab in &mut shell.fm.right_panel.tabs {
                            if tab.mode != RightPanelMode::Terminal || !tab.term_started {
                                continue;
                            }
                            let term_id = format!("right-term-{}", tab.id);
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
                            let running = shell.runtime.terminal_is_running(&term_id);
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
                        let _ = had_events;
                        // 轮询器常驻以消费托盘/通知点击等平台事件；无活动任务时已降频到 180ms。
                        let _ = (&shell.live_sessions, &shell.fm.probing_profile);
                        true
                    })
                    .unwrap_or(false);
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

    /// 模型弹窗左侧 Agent 栏：在现有会话内直接切换 Agent，保留同一会话与全部历史消息；
    /// 停止旧 Agent 进程、清除旧外部会话 ID，并在下一次发送时为继承对话注入交接上下文。
    pub(crate) fn switch_agent_from_picker(&mut self, agent_key: &str, cx: &mut Context<Self>) {
        let in_active_chat = self.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
            && self.fm.active_tab().agent.is_some();
        if !in_active_chat {
            return;
        }
        let tab_key = self.fm.active_tab().chat_key().to_owned();
        let Some(thread) = self.fm.chat_threads.get(&tab_key) else {
            return;
        };
        let old_label = thread.agent_label.clone();
        let lower = old_label.to_ascii_lowercase();
        let same_agent = match agent_key {
            "Claude" => lower.contains("claude"),
            "Codex" => lower.contains("codex"),
            "Pi" => lower.contains("pi"),
            _ => lower == agent_key.to_ascii_lowercase(),
        };
        if same_agent {
            return;
        }
        if thread.is_streaming {
            self.fm.toast = Some(ToastNotice {
                message: "当前回复仍在生成，请等待完成后再切换 Agent".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let Some(session_id) = self.fm.active_thread_db_session(&tab_key) else {
            self.fm.toast = Some(ToastNotice {
                message: "缺少本地会话记录，无法切换 Agent".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let kind = match agent_key {
            "Codex" => AgentKind::Codex,
            "Pi" => AgentKind::Pi,
            _ => AgentKind::Claude,
        };
        let mut target_profile = self
            .fm
            .profiles
            .iter()
            .find(|profile| profile.kind == kind)
            .map(|profile| profile.id.clone());
        if target_profile.is_none() {
            let (name, executable) = crate::live_session::agent_default_profile(kind);
            match self.core.create_profile(
                kind,
                name,
                executable,
                None,
                PermissionMode::Manual,
                Vec::new(),
            ) {
                Ok(profile) => {
                    target_profile = Some(profile.id);
                    self.fm.profiles = self.core.list_profiles(50).unwrap_or_default();
                }
                Err(err) => {
                    self.fm.toast = Some(ToastNotice {
                        message: format!("切换 Agent 失败：{}", err.message),
                        can_undo: false,
                    });
                    cx.notify();
                    return;
                }
            }
        }
        if let Err(err) = self
            .core
            .switch_session_agent(&session_id, kind, target_profile.as_ref())
        {
            self.fm.toast = Some(ToastNotice {
                message: format!("切换 Agent 失败：{}", err.message),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        if let Some(old_session_id) = self.live_sessions.remove(&tab_key) {
            self.runtime.stop_session(&old_session_id);
            self.session_to_tab.remove(&old_session_id);
        }
        let mut synced_telemetry = None;
        if let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) {
            thread.set_agent_label(agent_key);
            thread.is_live = false;
            thread.is_streaming = false;
            thread.live_phase = crate::fm_state::LivePhase::Idle;
            thread.live_status_hint.clear();
            thread.stream_started_at = None;
            thread.external_session_id = None;
            thread.pending_resume = false;
            thread.pending_approvals.clear();
            thread.last_error = None;
            thread.model_catalog.clear();
            thread.config_model = None;
            thread.config_permission = None;
            thread.fast_mode_state = None;
            thread.claude_code_version = None;
            thread.telemetry.live_model = None;
            synced_telemetry = Some(thread.telemetry.clone());
        }
        if let Some(telemetry) = synced_telemetry {
            self.fm
                .telemetry_snapshots
                .insert(tab_key.clone(), telemetry);
        }
        self.fm.set_session_launch_snapshot(
            &tab_key,
            crate::fm_state::SessionLaunchSnapshot {
                profile_id: None,
                model: None,
                permission: Some(PermissionMode::Manual),
                effort: None,
                fast_mode: Some(false),
                ultracode: Some(false),
                fork_session: false,
            },
        );
        let active_idx = self
            .fm
            .active_tab_idx
            .min(self.fm.tabs.len().saturating_sub(1));
        if let Some(tab) = self.fm.tabs.get_mut(active_idx) {
            tab.agent = Some(agent_key.to_owned());
        }
        for project in &mut self.fm.host_projects {
            for session in &mut project.sessions {
                if session.db_session_id.as_ref() == Some(&session_id) {
                    session.agent = match kind {
                        AgentKind::Claude => "Claude Code",
                        AgentKind::Codex => "Codex",
                        AgentKind::Pi => "Pi",
                    }
                    .to_owned();
                }
            }
        }
        self.fm
            .pending_agent_handoff
            .insert(tab_key, old_label.clone());
        self.fm.model_menu_highlight = None;
        self.fm.model_menu_query.clear();
        self.fm.toast = Some(ToastNotice {
            message: format!("已将会话切换到 {agent_key}，保留现有对话并继承上下文"),
            can_undo: false,
        });
        cx.notify();
    }

    /// 请求停止指定运行中的子 Agent 任务。
    pub(crate) fn stop_subagent(&mut self, tab_key: &str, task_id: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.live_sessions.get(tab_key).cloned() else {
            self.fm.toast = Some(ToastNotice {
                message: "当前会话未运行，无法停止子任务".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let message = match self.runtime.send_command(
            &sid,
            AgentCommand::StopSubagent {
                session_id: sid.clone(),
                task_id: task_id.to_owned(),
            },
        ) {
            Ok(()) => format!("已请求停止子任务：{task_id}"),
            Err(err) => format!("停止子任务失败：{}", err.message),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    /// 模型弹窗键盘 `Enter`：将高亮模型应用到当前会话或新会话草稿并关闭弹窗。
    pub(crate) fn apply_model_menu_choice(
        &mut self,
        info: &arcpi_contract::AgentModelInfo,
        cx: &mut Context<Self>,
    ) {
        let is_chat = self.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
            && self.fm.active_tab().agent.is_some();
        if is_chat {
            let key = self.fm.active_tab().chat_key().to_owned();
            self.switch_active_chat_model(&key, &info.value, cx);
        } else {
            self.fm.new_chat.model_name = info.value.clone();
            self.fm.new_chat.model_explicit = true;
            self.fm.new_chat.effort =
                crate::new_chat_popovers::clamp_effort_to_info(info, self.fm.new_chat.effort);
        }
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        self.fm.model_menu_highlight = None;
        self.fm.model_menu_query.clear();
        cx.notify();
    }

    /// 在活跃会话中切换模型：若子进程存活则实时下发 `set_model`，并按新模型能力校正 effort。
    pub(crate) fn switch_active_chat_model(
        &mut self,
        tab_key: &str,
        model_name: &str,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        let thread = self.fm.chat_threads.get(tab_key);
        let catalog = thread
            .map(|thread| thread.model_catalog.clone())
            .filter(|models| !models.is_empty())
            .unwrap_or_else(|| {
                let label = thread
                    .map(|thread| thread.agent_label.to_ascii_lowercase())
                    .unwrap_or_default();
                if label.contains("codex") {
                    self.fm.codex_models.clone()
                } else if label.contains("pi") {
                    self.fm.pi_models.clone()
                } else {
                    self.fm.claude_models.clone()
                }
            });
        let adjusted_effort =
            adjusted_effort_for_model(&catalog, model_name, snap.effort.as_deref());
        snap.model = Some(model_name.to_owned());
        if adjusted_effort != snap.effort {
            snap.effort = adjusted_effort.clone();
        }
        self.fm.set_session_launch_snapshot(tab_key, snap);

        let live_sid = self.live_sessions.get(tab_key).cloned();
        let mut live_sent = false;
        let mut send_error: Option<String> = None;
        if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetModel {
                session_id: sid.clone(),
                model: Some(model_name.to_owned()),
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => {
                    live_sent = true;
                    if let Some(effort) = adjusted_effort {
                        let effort_cmd = AgentCommand::SetEffort {
                            session_id: sid.clone(),
                            effort: Some(effort),
                        };
                        if let Err(err) = self.runtime.send_command(&sid, effort_cmd) {
                            send_error = Some(err.message);
                        }
                    }
                }
                Err(err) => send_error = Some(err.message),
            }
        }
        if !live_sent {
            if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
                thread.config_model = Some(model_name.to_owned());
                thread.telemetry.live_model = Some(model_name.to_owned());
                self.fm
                    .telemetry_snapshots
                    .insert(tab_key.to_owned(), thread.telemetry.clone());
            }
        }
        let message = if let Some(err) = send_error {
            format!("模型切换失败：{err}")
        } else if live_sent {
            format!("已向活跃会话发送模型切换请求（{model_name}），等待 Agent 确认")
        } else {
            format!("已将本会话模型设为 {model_name}（下次启动/新会话生效）")
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn switch_active_effort(
        &mut self,
        tab_key: &str,
        effort: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.effort = effort.clone();
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetEffort {
                session_id: sid.clone(),
                effort: effort.clone(),
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Effort 切换请求（{}），等待 Agent 确认",
                    effort.as_deref().unwrap_or("default")
                ),
                Err(err) => format!("Effort 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Effort 已设为 {}（下次启动/新会话生效）",
                effort.as_deref().unwrap_or("default")
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn switch_active_fast_mode(
        &mut self,
        tab_key: &str,
        fast: bool,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.fast_mode = Some(fast);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetFastMode {
                session_id: sid.clone(),
                fast,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Fast mode 切换请求（{}），等待 Agent 确认",
                    if fast { "开启" } else { "关闭" }
                ),
                Err(err) => format!("Fast mode 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Fast mode 已{}（下次启动/新会话生效）",
                if fast { "开启" } else { "关闭" }
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn switch_active_ultracode(
        &mut self,
        tab_key: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.ultracode = Some(enabled);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetUltracode {
                session_id: sid.clone(),
                enabled,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Ultracode 切换请求（{}），等待 Agent 确认",
                    if enabled { "开启" } else { "关闭" }
                ),
                Err(err) => format!("Ultracode 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Ultracode 已{}（下次启动/新会话生效）",
                if enabled { "开启" } else { "关闭" }
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn switch_active_permission_mode(
        &mut self,
        tab_key: &str,
        mode: PermissionMode,
        cx: &mut Context<Self>,
    ) {
        let previous_snapshot = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        let previous_config = self
            .fm
            .chat_threads
            .get(tab_key)
            .and_then(|thread| thread.config_permission);
        let mut snap = previous_snapshot.clone();
        snap.permission = Some(mode);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
            thread.config_permission = Some(mode);
        }
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetPermissionMode {
                session_id: sid.clone(),
                mode,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送权限模式切换请求（{}），等待 Agent 确认",
                    crate::fm_state::permission_mode_label(mode)
                ),
                Err(err) => {
                    // 回滚 UI 显示与启动快照，避免声称的模式与实际门控不一致。
                    self.fm
                        .set_session_launch_snapshot(tab_key, previous_snapshot);
                    if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
                        thread.config_permission = previous_config;
                    }
                    format!("权限模式切换失败：{}", err.message)
                }
            }
        } else {
            format!(
                "权限模式已设为 {}（下次启动/新会话生效）",
                crate::fm_state::permission_mode_label(mode)
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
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
            };
            let label = agent_display_label(kind);
            if let Err(err) = self.runtime.ensure_started(kind, &start_cmd) {
                let message = format!("启动 {label} 失败：{}", err.message);
                self.fm.record_live_error(&tab_key, message.clone());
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

fn adjusted_effort_for_model(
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
