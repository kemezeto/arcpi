//! `shell.rs` 拆分模块：remote_ops（自 `commands.rs` 拆分，保持单文件 `< 2000` 行）。

use super::*;

impl ArcPiShell {
    /// 在 UI 线程执行远程桥接投递的 RPC 请求（保持 SQLite 与子进程唯一所有者），
    /// 并在变更型 RPC 成功后实时同步桌面侧栏与已打开会话标签。
    pub(crate) fn process_remote_requests(&mut self) -> bool {
        let mut mutated = false;
        loop {
            let Some(command) = self
                .remote
                .as_ref()
                .and_then(|bridge| bridge.requests.try_recv())
            else {
                break;
            };
            let method = command.method.clone();
            let params = command.params.clone();
            let result = {
                let mut runtime = crate::runtime::AgentRuntimeAdapter::new(self.runtime.as_mut());
                let mut ctx = arcpi_host::HostContext {
                    core: &mut self.core,
                    runtime: &mut runtime,
                    store: &mut self.live_store,
                };
                arcpi_host::dispatch_rpc(&mut ctx, &method, params.clone())
            };
            if result.is_ok() && self.sync_desktop_after_remote_rpc(&method, &params) {
                mutated = true;
            }
            command.respond(result);
        }
        mutated
    }

    fn sync_desktop_after_remote_rpc(&mut self, method: &str, params: &serde_json::Value) -> bool {
        let list_mutation = matches!(
            method,
            "sessions.create"
                | "sessions.rename"
                | "sessions.archive"
                | "sessions.restore"
                | "sessions.pin"
        );
        if list_mutation {
            self.fm.restore_sessions_from_core(&self.core);
            return true;
        }
        let Some(sid_str) = params.get("session_id").and_then(|v| v.as_str()) else {
            return false;
        };
        let sid = arcpi_contract::SessionId::from_raw(sid_str);
        let Some(tab_key) = self.session_to_tab.get(&sid).cloned() else {
            return false;
        };
        let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) else {
            return false;
        };
        match method {
            "sessions.send" => {
                if let Some(text) = params.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        thread.items.push(crate::fm_state::ChatMessageItem::User {
                            text: text.to_owned(),
                            source: "远程".to_owned(),
                            timestamp: "刚刚".to_owned(),
                        });
                    }
                }
                thread.is_streaming = true;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "approvals.resolve" => {
                if let Some(ext_id) = params.get("external_request_id").and_then(|v| v.as_str()) {
                    let before = thread.pending_approvals.len();
                    thread
                        .pending_approvals
                        .retain(|a| a.external_request_id != ext_id);
                    if thread.pending_approvals.len() != before {
                        thread.view_revision = thread.view_revision.wrapping_add(1);
                        return true;
                    }
                }
                false
            }
            "sessions.interrupt" | "sessions.stop" => {
                thread.is_streaming = false;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_model" => {
                let model = params
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                thread.launch_model = model.clone();
                thread.config_model = model;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_permission_mode" => {
                let mode = params
                    .get("mode")
                    .and_then(|v| v.as_str())
                    .and_then(|raw| match raw {
                        "manual" => Some(arcpi_contract::PermissionMode::Manual),
                        "accept_edits" => Some(arcpi_contract::PermissionMode::AcceptEdits),
                        "read_only" => Some(arcpi_contract::PermissionMode::ReadOnly),
                        "auto" => Some(arcpi_contract::PermissionMode::Auto),
                        _ => None,
                    });
                if let Some(mode) = mode {
                    thread.config_permission = Some(mode);
                    thread.launch_permission = Some(mode);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            "sessions.set_effort" => {
                let effort = params
                    .get("effort")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                thread.launch_effort = effort;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_fast_mode" => {
                if let Some(fast) = params.get("fast").and_then(|v| v.as_bool()) {
                    thread.launch_fast_mode = Some(fast);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            "sessions.set_ultracode" => {
                if let Some(enabled) = params.get("enabled").and_then(|v| v.as_bool()) {
                    thread.launch_ultracode = Some(enabled);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            _ => false,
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

    /// 挂载多主机互连客户端管理器（ADR-028），并按持久化记录自动重连。
    pub fn attach_remote_peers(&mut self, mut manager: Box<dyn arcpi_host::RemotePeerManager>) {
        manager.restore_peers(self.fm.persisted_remote_peers.clone());
        self.remote_peers = Some(manager);
        self.sync_remote_access();
    }

    fn remote_apply_preferences_inner(&mut self) {
        let desired = self.fm.settings.remote_enabled;
        let allow_lan = self.fm.settings.remote_allow_lan;
        let bind_ip = self.fm.settings.remote_bind_ip.clone();
        let relay_url = self.fm.settings.remote_relay_url.clone();
        let relay_key = self.fm.settings.remote_relay_key.clone();
        let Some(controller) = self.remote_controller.as_mut() else {
            return;
        };
        let _ = controller.set_port(self.fm.settings.remote_port);
        let _ = controller.set_bind_ip(bind_ip);
        let _ = controller.set_relay(relay_url, relay_key);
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

    /// 轮询远程访问状态：把身份与设备变更落盘并刷新设置页展示；返回状态是否有变化。
    pub(crate) fn sync_remote_access(&mut self) -> bool {
        let dirty_identity = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_identity());
        let dirty_devices = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_devices());
        let mut changed = false;
        if let Some((public_key, private_key)) = dirty_identity {
            match self.core.save_remote_identity(&public_key, &private_key) {
                Ok(_) => changed = true,
                Err(err) => tracing::warn!(
                    error = %err.message,
                    "persist remote identity failed"
                ),
            }
        }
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
        let dirty_peers = self
            .remote_peers
            .as_mut()
            .and_then(|manager| manager.take_dirty_peers());
        if let Some(peers) = dirty_peers {
            self.fm.persisted_remote_peers = peers;
            self.persist_ui_state_if_dirty();
            changed = true;
        }
        if let Some(manager) = self.remote_peers.as_ref() {
            let next_peers = manager.snapshot();
            if next_peers != self.fm.remote_peers {
                self.fm.remote_peers = next_peers;
                self.sync_remote_peer_projects();
                changed = true;
            }
        }
        changed
    }

    /// 将真正远端主机（非本机 WSL）的空间与会话投影到统一的 `fm.host_projects`（ADR-028 D8），
    /// 使远端主机复用完全同一套侧栏交互、右键菜单、悬停滑行与「新建对话」页。
    pub(crate) fn sync_remote_peer_projects(&mut self) {
        let active_remote_ids: std::collections::HashSet<String> = self
            .fm
            .remote_peers
            .iter()
            .filter(|p| !crate::host_registry::is_local_wsl_hostd_peer(p))
            .map(|p| p.record.host_id.clone())
            .collect();

        self.fm
            .host_projects
            .retain(|proj| match &proj.remote_host_id {
                Some(rid) => active_remote_ids.contains(rid),
                None => true,
            });

        let peers: Vec<arcpi_host::RemotePeerView> = self
            .fm
            .remote_peers
            .iter()
            .filter(|p| !crate::host_registry::is_local_wsl_hostd_peer(p))
            .cloned()
            .collect();

        for peer in peers {
            let host_id = &peer.record.host_id;
            let host_kind = if peer.record.os.eq_ignore_ascii_case("linux") {
                crate::fm_state::HostKind::Wsl
            } else {
                crate::fm_state::HostKind::ThisPc
            };
            for space in &peer.spaces {
                let space_id_obj = arcpi_contract::SpaceId::from_raw(&space.id);
                let existing_idx = self.fm.host_projects.iter().position(|p| {
                    p.remote_host_id.as_deref() == Some(host_id.as_str())
                        && (p.db_space_id.as_ref() == Some(&space_id_obj)
                            || p.path == space.root_path)
                });
                let proj_idx = match existing_idx {
                    Some(idx) => idx,
                    None => {
                        let id = 10_000 + self.fm.next_id;
                        self.fm.next_id += 1;
                        self.fm.project_rank_seq += 1;
                        let rank = self.fm.project_rank_seq;
                        self.fm.host_projects.push(crate::fm_state::HostProject {
                            id,
                            host: host_kind,
                            name: space.name.clone(),
                            path: space.root_path.clone(),
                            updated_rank: rank,
                            pinned_local: false,
                            pinned_global: false,
                            archived: false,
                            expanded: false,
                            session_sort: crate::fm_state::SessionSortMode::RecentActive,
                            show_archived_sessions: false,
                            db_space_id: Some(space_id_obj.clone()),
                            remote_host_id: Some(host_id.clone()),
                            sessions: Vec::new(),
                        });
                        self.fm.host_projects.len() - 1
                    }
                };
                let proj = &mut self.fm.host_projects[proj_idx];
                proj.name = space.name.clone();
                proj.path = space.root_path.clone();
                proj.db_space_id = Some(space_id_obj);

                let old_sessions = std::mem::take(&mut proj.sessions);
                let mut next_sessions = Vec::new();
                for sess in peer.sessions.iter().filter(|s| s.space_id == space.id) {
                    let remote_key = crate::host_registry::remote_chat_key(host_id, &sess.id);
                    let db_sid = arcpi_contract::SessionId::from_raw(&remote_key);
                    let agent_label = match sess.agent_kind.trim().to_ascii_lowercase().as_str() {
                        "codex" => "Codex",
                        "pi" => "Pi",
                        _ => "Claude Code",
                    }
                    .to_owned();
                    let prev = old_sessions
                        .iter()
                        .find(|old| old.db_session_id.as_ref() == Some(&db_sid));
                    let local_id = match prev {
                        Some(p) => p.id,
                        None => {
                            let id = 20_000 + self.fm.next_id;
                            self.fm.next_id += 1;
                            id
                        }
                    };
                    next_sessions.push(crate::fm_state::ProjectSession {
                        id: local_id,
                        title: sess.title.clone(),
                        agent: agent_label,
                        created_rank: prev
                            .map_or(sess.updated_at_ms.max(0) as u64, |p| p.created_rank),
                        active_rank: sess.updated_at_ms.max(0) as u64,
                        pinned: prev.is_some_and(|p| p.pinned),
                        archived: prev.is_some_and(|p| p.archived),
                        db_session_id: Some(db_sid),
                    });
                }
                proj.sessions = next_sessions;
            }
        }
    }

    /// 取出全部远端主机新收到的实时事件（供 `runtime_poller` 统一应用并触发悬浮球与重绘）。
    pub(crate) fn drain_remote_peer_events(
        &mut self,
    ) -> Vec<(String, arcpi_contract::AgentEventEnvelope)> {
        self.remote_peers
            .as_mut()
            .map(|manager| manager.drain_peer_events())
            .unwrap_or_default()
    }

    /// 打开远端主机上的会话（瘦代理模式：不写入本机 SQLite，直接通过 RPC 拉历史）。
    pub(crate) fn open_remote_session(
        &mut self,
        host_id: &str,
        space_name: &str,
        session: &arcpi_host::RemotePeerSessionView,
        cx: &mut Context<Self>,
    ) {
        let chat_key = crate::host_registry::remote_chat_key(host_id, &session.id);
        let agent_label = match session.agent_kind.trim().to_ascii_lowercase().as_str() {
            "codex" => "Codex",
            "pi" => "Pi",
            _ => "Claude Code",
        };
        if let Some(idx) =
            self.fm.tabs.iter().position(|t| {
                t.kind == crate::fm_state::TabKind::Workspace && t.chat_key() == chat_key
            })
        {
            self.fm.select_tab(idx);
        } else {
            let tab_id = self.fm.next_id;
            self.fm.next_id += 1;
            let tab = crate::fm_state::PaneTab::new_session(
                tab_id,
                space_name,
                &session.title,
                agent_label,
            )
            .with_thread_key(chat_key.clone());
            self.fm.tabs.push(tab);
            self.fm.active_tab_idx = self.fm.tabs.len() - 1;
            self.fm.last_chat_tab_id = Some(tab_id);
        }

        let should_fetch = self
            .fm
            .chat_threads
            .get(&chat_key)
            .is_none_or(|t| t.items.is_empty());
        self.fm.chat_threads.entry(chat_key).or_insert_with(|| {
            let mut thread = crate::fm_state::ChatThread::live_for(&session.title);
            thread.agent_label = agent_label.to_owned();
            thread.is_live = true;
            thread.is_streaming = session.status.eq_ignore_ascii_case("running");
            if should_fetch {
                thread.live_status_hint = "正在拉取远程会话历史…".to_owned();
            }
            thread.sync_nav_items();
            thread
        });
        if should_fetch {
            if let Some(manager) = self.remote_peers.as_ref() {
                manager.fetch_session_messages_async(host_id, &session.id, 120);
            }
        }
        self.fm.settings_open = false;
        self.chat_snap_bottom_frames = 3;
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 向远端代理会话异步发送消息（零阻塞 UI 线程）。
    pub(crate) fn send_remote_chat_message(
        &mut self,
        tab_key: &str,
        host_id: &str,
        session_id: &str,
        prompt: &str,
        cx: &mut Context<Self>,
    ) {
        self.fm.chat_reply_input.clear();
        self.fm.start_live_user_turn(tab_key, prompt);
        match self.remote_peers.as_ref() {
            Some(manager) => {
                manager.send_session_message_async(host_id, session_id, prompt);
            }
            None => {
                self.fm
                    .record_live_error(tab_key, "远程主机客户端未装配".to_owned());
            }
        }
        self.chat_stick_to_bottom = true;
        self.chat_scroll_bottom_frames = 4;
        self.sync_floating_ball_status(cx);
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 消费后台线程完成的远端 RPC 回调结果（无阻塞更新 UI 线程）。
    pub(crate) fn process_remote_peer_rpc_outcomes(&mut self, cx: &mut Context<Self>) -> bool {
        let outcomes = self
            .remote_peers
            .as_mut()
            .map(|manager| manager.drain_rpc_outcomes())
            .unwrap_or_default();
        if outcomes.is_empty() {
            return false;
        }
        for outcome in outcomes {
            match outcome {
                arcpi_host::RemotePeerRpcOutcome::MessagesLoaded {
                    host_id,
                    session_id,
                    result,
                } => {
                    let chat_key = crate::host_registry::remote_chat_key(&host_id, &session_id);
                    let peer_name = self
                        .fm
                        .remote_peers
                        .iter()
                        .find(|p| p.record.host_id == host_id)
                        .map(|p| p.record.name.clone())
                        .unwrap_or_else(|| "远程主机".to_owned());
                    if let Some(thread) = self.fm.chat_threads.get_mut(&chat_key) {
                        if thread.live_status_hint == "正在拉取远程会话历史…" {
                            thread.live_status_hint.clear();
                        }
                        match result {
                            Ok(messages) => {
                                if thread.items.is_empty() {
                                    for msg in messages {
                                        if msg.role.eq_ignore_ascii_case("user") {
                                            thread.items.push(
                                                crate::fm_state::ChatMessageItem::User {
                                                    text: msg.content,
                                                    source: peer_name.clone(),
                                                    timestamp: String::new(),
                                                },
                                            );
                                        } else if !msg.content.trim().is_empty()
                                            || !msg.thinking.trim().is_empty()
                                        {
                                            let mut parts = Vec::new();
                                            if !msg.content.is_empty() {
                                                parts.push((false, msg.content));
                                            }
                                            thread.items.push(
                                                crate::fm_state::ChatMessageItem::Assistant {
                                                    parts,
                                                    meta: format!("远程 · {peer_name}"),
                                                    changes: None,
                                                },
                                            );
                                        }
                                    }
                                    thread.sync_nav_items();
                                    self.chat_snap_bottom_frames = 3;
                                }
                            }
                            Err(err) => {
                                thread.last_error =
                                    Some(format!("拉取远程历史失败：{}", err.message));
                            }
                        }
                    }
                }
                arcpi_host::RemotePeerRpcOutcome::MessageSent {
                    host_id,
                    session_id,
                    result,
                } => {
                    if let Err(err) = result {
                        let chat_key = crate::host_registry::remote_chat_key(&host_id, &session_id);
                        self.fm.record_live_error(
                            &chat_key,
                            format!("发送远程消息失败：{}", err.message),
                        );
                    }
                }
                arcpi_host::RemotePeerRpcOutcome::SessionCreated {
                    host_id,
                    space_id,
                    space_name,
                    result,
                } => {
                    let prompt_key = format!("{host_id}:{space_id}");
                    let pending_prompt = self.fm.pending_remote_first_prompts.remove(&prompt_key);
                    match result {
                        Ok(session) => {
                            let space_id_obj = arcpi_contract::SpaceId::from_raw(&space_id);
                            if let Some(proj) = self.fm.host_projects.iter_mut().find(|p| {
                                p.remote_host_id.as_deref() == Some(host_id.as_str())
                                    && p.db_space_id.as_ref() == Some(&space_id_obj)
                            }) {
                                proj.expanded = true;
                            }
                            self.sync_remote_access();
                            self.sync_remote_peer_projects();
                            self.open_remote_session(&host_id, &space_name, &session, cx);
                            if let Some(prompt) = pending_prompt {
                                let chat_key =
                                    crate::host_registry::remote_chat_key(&host_id, &session.id);
                                self.send_remote_chat_message(
                                    &chat_key,
                                    &host_id,
                                    &session.id,
                                    &prompt,
                                    cx,
                                );
                            }
                        }
                        Err(err) => {
                            self.fm.toast = Some(ToastNotice {
                                message: format!("新建远程会话失败：{}", err.message),
                                can_undo: false,
                            });
                        }
                    }
                }
                arcpi_host::RemotePeerRpcOutcome::ActionFailed {
                    host_id,
                    session_id,
                    message,
                } => {
                    let chat_key = crate::host_registry::remote_chat_key(&host_id, &session_id);
                    self.fm.record_live_error(&chat_key, message);
                }
            }
        }
        true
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

    pub(crate) fn set_remote_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if port < 1024 {
            self.fm.toast = Some(ToastNotice {
                message: "监听端口必须位于 1024..=65535 范围内".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_port(port));
        match result {
            Some(Ok(())) | None => {
                self.fm.settings.remote_port = port;
                self.fm.toast = Some(ToastNotice {
                    message: if self.fm.settings.remote_enabled {
                        format!("远程监听端口已切换为 {port}（服务已重启）")
                    } else {
                        format!("已保存远程监听端口：{port}")
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换端口失败：{}", err.message),
                    can_undo: false,
                });
            }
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

    pub(crate) fn set_remote_bind_ip(&mut self, bind_ip: Option<String>, cx: &mut Context<Self>) {
        let normalized = bind_ip
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s != "0.0.0.0");
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_bind_ip(normalized.clone()));
        match result {
            Some(Ok(())) => {
                self.fm.settings.remote_bind_ip = normalized.clone();
                let label = normalized.unwrap_or_else(|| "全部网卡 (0.0.0.0)".to_owned());
                self.fm.toast = Some(ToastNotice {
                    message: format!("已切换绑定地址为 {label}"),
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换绑定地址失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn reset_remote_identity(&mut self, cx: &mut Context<Self>) {
        if !self.fm.settings.remote.confirm_reset_identity {
            self.fm.settings.remote.confirm_reset_identity = true;
            cx.notify();
            return;
        }
        self.fm.settings.remote.confirm_reset_identity = false;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.reset_host_identity());
        let message = match result {
            Some(Ok(())) => "已重置主机身份密钥，所有设备需重新配对".to_owned(),
            Some(Err(err)) => format!("重置主机身份失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn cancel_reset_remote_identity(&mut self, cx: &mut Context<Self>) {
        self.fm.settings.remote.confirm_reset_identity = false;
        cx.notify();
    }

    pub(crate) fn apply_remote_relay_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.fm.toast = Some(ToastNotice {
                message: "剪贴板为空，请先复制中继地址（如 http://host:4568?key=…）".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let trimmed = raw.trim().to_owned();
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_relay(Some(trimmed.clone()), None));
        match result {
            Some(Ok(())) => {
                let snap = self.remote_controller.as_ref().map(|c| c.snapshot());
                self.fm.settings.remote_relay_url = snap.and_then(|s| s.relay_url);
                self.fm.settings.remote_relay_key = extract_relay_key(&trimmed);
                self.fm.toast = Some(ToastNotice {
                    message: "已配置自托管中继，正在建立加密隧道…".to_owned(),
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("中继地址无效：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn clear_remote_relay(&mut self, cx: &mut Context<Self>) {
        if let Some(controller) = self.remote_controller.as_mut() {
            let _ = controller.set_relay(None, None);
        }
        self.fm.settings.remote_relay_url = None;
        self.fm.settings.remote_relay_key = None;
        self.fm.toast = Some(ToastNotice {
            message: "已停用自托管中继（仅保留直连）".to_owned(),
            can_undo: false,
        });
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn check_remote_relay(&mut self, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_ref()
            .map(|controller| controller.check_relay());
        let message = match result {
            Some(Ok(msg)) => msg,
            Some(Err(err)) => format!("中继检测失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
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

    pub(crate) fn pair_remote_peer_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.fm.toast = Some(ToastNotice {
                message: "剪贴板为空，请先复制对端 ArcPi 的配对链接（arcpi://pair#…）".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let link = raw.trim().to_owned();
        let result = self
            .remote_peers
            .as_mut()
            .map(|manager| manager.pair_with_link(&link));
        let message = match result {
            Some(Ok(())) => "正在向远程主机发起加密配对，请在对端确认 6 位校验码…".to_owned(),
            Some(Err(err)) => format!("配对链接无效：{}", err.message),
            None => "远程主机客户端未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn connect_local_wsl_hostd(&mut self, cx: &mut Context<Self>) {
        let distro = self.fm.wsl_selected_distro.clone().or_else(|| {
            self.fm
                .wsl_distros
                .iter()
                .find(|d| d.is_default)
                .or_else(|| self.fm.wsl_distros.first())
                .map(|d| d.name.clone())
        });
        let spaces: Vec<String> = self
            .fm
            .host_projects
            .iter()
            .filter(|p| !p.archived && p.host == crate::fm_state::HostKind::Wsl)
            .filter_map(|p| {
                let parsed = arcpi_contract::parse_wsl_unc_path(&p.path)?;
                if let Some(ref target) = distro {
                    if !parsed.distro.eq_ignore_ascii_case(target) {
                        return None;
                    }
                }
                Some(parsed.to_posix_path())
            })
            .collect();
        let result = self
            .remote_peers
            .as_mut()
            .map(|manager| manager.connect_local_wsl_hostd(distro, spaces));
        let message = match result {
            Some(Ok(())) => "正在 WSL 内启动 arcpi-hostd 并自动配对…".to_owned(),
            Some(Err(err)) => format!("启动 WSL 宿主失败：{}", err.message),
            None => "远程主机客户端未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn connect_remote_peer(&mut self, host_id: &str, cx: &mut Context<Self>) {
        let result = self
            .remote_peers
            .as_mut()
            .map(|manager| manager.connect_peer(host_id));
        if let Some(Err(err)) = result {
            self.fm.toast = Some(ToastNotice {
                message: format!("连接远程主机失败：{}", err.message),
                can_undo: false,
            });
        }
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn disconnect_remote_peer(&mut self, host_id: &str, cx: &mut Context<Self>) {
        if let Some(manager) = self.remote_peers.as_mut() {
            manager.disconnect_peer(host_id);
        }
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn refresh_remote_peer(&mut self, host_id: &str, cx: &mut Context<Self>) {
        let result = self
            .remote_peers
            .as_mut()
            .map(|manager| manager.refresh_peer(host_id));
        if let Some(Err(err)) = result {
            self.fm.toast = Some(ToastNotice {
                message: format!("刷新远程主机失败：{}", err.message),
                can_undo: false,
            });
        }
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn remove_remote_peer(&mut self, host_id: &str, cx: &mut Context<Self>) {
        if let Some(manager) = self.remote_peers.as_mut() {
            manager.remove_peer(host_id);
        }
        if matches!(
            &self.fm.sidebar_host_filter,
            crate::host_registry::HostFilter::Remote(id) if id == host_id
        ) {
            self.fm.sidebar_host_filter = crate::host_registry::HostFilter::All;
        }
        self.fm.toast = Some(ToastNotice {
            message: "已移除远程主机".to_owned(),
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }
}

fn extract_relay_key(raw: &str) -> Option<String> {
    let query = raw
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(q))
        .or_else(|| raw.split_once('#').map(|(_, h)| h))?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "key" && !v.trim().is_empty() {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}
