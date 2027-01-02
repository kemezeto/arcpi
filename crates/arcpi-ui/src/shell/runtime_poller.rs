//! `shell.rs` 拆分模块：runtime_poller（从 `commands.rs` 拆出）。

use super::commands::{is_stream_only_event, STREAM_FLUSH_INTERVAL};
use super::*;

impl ArcPiShell {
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
                        let hydrating = !shell.transcript_hydrate_in_flight.is_empty();
                        (
                            if streaming {
                                16
                            } else if hydrating {
                                40
                            } else if terminal_active {
                                80
                            } else {
                                180
                            },
                            streaming,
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
                        let peer_rpc_updated = shell.process_remote_peer_rpc_outcomes(cx);
                        let peer_events = shell.drain_remote_peer_events();
                        let mut remote_peer_updated = peer_rpc_updated;
                        let active_key_for_peer = shell.fm.active_tab().chat_key().to_owned();
                        for (host_id, env) in peer_events {
                            let peer_tab_key = crate::host_registry::remote_chat_key(
                                &host_id,
                                env.session_id.as_str(),
                            );
                            shell.fm.apply_agent_event(&peer_tab_key, &env.event);
                            if peer_tab_key == active_key_for_peer
                                || !is_stream_only_event(&env.event)
                            {
                                remote_peer_updated = true;
                            }
                            if matches!(
                                &env.event,
                                arcpi_contract::AgentEvent::TurnFailed { .. }
                            ) {
                                shell.mark_floating_ball_error(&peer_tab_key, cx);
                            } else if matches!(
                                &env.event,
                                arcpi_contract::AgentEvent::TurnCompleted { .. }
                            ) {
                                shell.clear_floating_ball_error(&peer_tab_key, cx);
                            }
                        }
                        let remote_updated = remote_updated || remote_peer_updated;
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
                                let ball_status_event = matches!(
                                    &env.event,
                                    arcpi_contract::AgentEvent::ApprovalRequested { .. }
                                        | arcpi_contract::AgentEvent::ApprovalCancelled { .. }
                                        | arcpi_contract::AgentEvent::TurnCompleted { .. }
                                        | arcpi_contract::AgentEvent::TurnFailed { .. }
                                        | arcpi_contract::AgentEvent::ProcessExited { .. }
                                );
                                if ball_status_event {
                                    match &env.event {
                                        arcpi_contract::AgentEvent::TurnFailed { .. } => {
                                            shell.mark_floating_ball_error(&tab_key, cx);
                                        }
                                        arcpi_contract::AgentEvent::ProcessExited {
                                            exit_code: Some(code),
                                            ..
                                        } if *code != 0 => {
                                            shell.mark_floating_ball_error(&tab_key, cx);
                                        }
                                        arcpi_contract::AgentEvent::TurnCompleted { .. } => {
                                            shell.clear_floating_ball_error(&tab_key, cx);
                                        }
                                        _ => {}
                                    }
                                    shell.sync_floating_ball_status(cx);
                                }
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
                                            let mut collapsed_any = false;
                                            for msg in &mut thread.items {
                                                if let crate::fm_state::ChatMessageItem::Trace(
                                                    trace,
                                                ) = msg
                                                {
                                                    if trace.expanded {
                                                        trace.expanded = false;
                                                        collapsed_any = true;
                                                    }
                                                }
                                            }
                                            if collapsed_any {
                                                thread.touch_view();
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
                                        if crate::floating_ball::should_notify_floating_ball(
                                            true,
                                            false,
                                            shell.floating_ball_visible,
                                            shell.fm.settings.show_floating_ball,
                                            shell
                                                .fm
                                                .chat_threads
                                                .get(&tab_key)
                                                .is_some_and(|thread| thread.is_streaming),
                                            false,
                                        ) {
                                            shell.notify_floating_ball_completed(&tab_key, cx);
                                        }
                                    }
                                }
                            }
                        }
                        if shell.floating_ball_visible {
                            shell.sync_floating_ball_status(cx);
                        }
                        if let Err(err) = shell.live_store.flush_due(&mut shell.core, now) {
                            tracing::warn!(
                                error = %err.message,
                                "flush claude assistant draft failed"
                            );
                        }
                        let probe_results = shell.runtime.take_probe_results();
                        let mcp_probe_results = shell.runtime.take_mcp_probe_results();
                        let mcp_registry_results = shell.runtime.take_mcp_registry_results();
                        let mcp_oauth_updates = shell.runtime.take_mcp_oauth_updates();
                        let mut probe_updated = false;
                        if !mcp_probe_results.is_empty() {
                            for res in mcp_probe_results {
                                shell
                                    .fm
                                    .settings
                                    .extensions
                                    .probing_mcp_ids
                                    .remove(&res.server_id);
                                shell
                                    .fm
                                    .settings
                                    .extensions
                                    .mcp_probe_results
                                    .insert(res.server_id.clone(), res);
                            }
                            probe_updated = true;
                        }
                        if !mcp_registry_results.is_empty() {
                            for res in mcp_registry_results {
                                let ext = &mut shell.fm.settings.extensions;
                                if res.query.eq_ignore_ascii_case(ext.registry_last_query.trim()) {
                                    ext.registry_loading = false;
                                    ext.registry_results = res.items;
                                    ext.registry_from_cache = res.from_cache;
                                    ext.registry_error = res.error;
                                    probe_updated = true;
                                }
                            }
                        }
                        if !mcp_oauth_updates.is_empty() {
                            let mut need_sync = false;
                            for ev in mcp_oauth_updates {
                                let toast_msg = match &ev.state {
                                    arcpi_contract::McpOAuthState::Connected { is_open: true, .. } => {
                                        Some("目标 MCP 免密可用，无需 OAuth 登录".to_owned())
                                    }
                                    arcpi_contract::McpOAuthState::Connected {
                                        is_open: false, ..
                                    } => Some("OAuth 授权成功，已切换为本地安全代理".to_owned()),
                                    arcpi_contract::McpOAuthState::Error { message } => {
                                        Some(format!("OAuth 登录失败：{message}"))
                                    }
                                    arcpi_contract::McpOAuthState::NeedsReconnect { reason } => {
                                        Some(format!("MCP 需要重新授权：{reason}"))
                                    }
                                    _ => None,
                                };
                                if let Some(msg) = toast_msg {
                                    shell.fm.toast = Some(ToastNotice {
                                        message: msg,
                                        can_undo: false,
                                    });
                                }
                                if ev.sync_needed {
                                    need_sync = true;
                                }
                                shell
                                    .fm
                                    .settings
                                    .extensions
                                    .mcp_oauth_states
                                    .insert(ev.server_id, ev.state);
                                probe_updated = true;
                            }
                            if need_sync {
                                shell.sync_mcp_agents_with_proxy(cx);
                            }
                        }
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
                        let mut transcript_updated = false;
                        for (tab_key, ext_id, maybe_tel) in
                            shell.runtime.take_transcript_telemetry_results()
                        {
                            let current_ext = shell
                                .fm
                                .chat_threads
                                .get(&tab_key)
                                .and_then(|t| t.external_session_id.as_deref());
                            if super::commands::should_apply_transcript_result(
                                &mut shell.transcript_hydrate_in_flight,
                                &tab_key,
                                &ext_id,
                                current_ext,
                            ) {
                                if let Some(tel) = maybe_tel {
                                    shell.fm.hydrate_thread_from_transcript(&tab_key, &tel);
                                    transcript_updated = true;
                                }
                            }
                        }
                        if transcript_updated {
                            cx.notify();
                        }
                        let terminal_updated = crate::shell::terminal_poll::poll_right_terminals(
                            shell, cx, now,
                        );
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
}
