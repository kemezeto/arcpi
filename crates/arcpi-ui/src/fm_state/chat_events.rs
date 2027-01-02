//! `FmState` 实时会话事件、审批、Trace 与变更集方法（自 `chat_ops.rs` 纯结构拆分）。

use super::*;

impl FmState {
    /// 在已有的真实会话线程中追加一轮用户消息并进入流式等待态。
    pub fn start_live_user_turn(&mut self, key: &str, prompt: &str) {
        let text = prompt.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(&text));
        thread.items.push(ChatMessageItem::User {
            text,
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        });
        thread.is_live = true;
        thread.is_streaming = true;
        thread.live_phase = LivePhase::Processing;
        thread.live_status_hint = "正在思考与分析指令…".to_owned();
        thread.stream_started_at = Some(Instant::now());
        thread.telemetry.turn_speed_tokens = 0;
        thread.telemetry.turn_speed_ms = 0;
        thread.telemetry.turn_speed_requests = 0;
        thread.telemetry.first_token_at = None;
        thread.last_error = None;
        thread.missing_cli = None;
        thread.prompt_suggestion = None;
        thread.sync_nav_items();
    }

    /// 将真实 Agent 事件流增量应用到对应会话线程。
    pub fn apply_agent_event(&mut self, key: &str, event: &AgentEvent) {
        let next_step_id = self.next_id;
        self.next_id += 1;
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));

        let mut sync_tel: Option<crate::fm_state::SessionTelemetry> = None;
        let mut cached_models: Option<(String, Vec<arcpi_contract::AgentModelInfo>)> = None;
        let mut cached_commands: Option<(String, Vec<arcpi_contract::AgentCommandInfo>)> = None;
        let mut resume_handoff_label: Option<String> = None;
        let mut reset_fork_snapshot = false;
        let prev_items_len = thread.items.len();
        let mut tail_only_update = false;
        match event {
            AgentEvent::SessionStarted {
                external_session_id,
                model,
            } => {
                thread.external_session_id = Some(external_session_id.clone());
                thread.pending_resume = false;
                thread.launch_fork_session = false;
                if let Some(snapshot) = self.launch_snapshots.get_mut(key) {
                    snapshot.fork_session = false;
                }
                if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    thread.telemetry.live_model = Some(m.to_owned());
                    sync_tel = Some(thread.telemetry.clone());
                }
                thread.is_live = true;
                thread.is_streaming = true;
                thread.missing_cli = None;
                thread.prompt_suggestion = None;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "会话已就绪，正在处理指令…".to_owned();
                }
            }
            AgentEvent::ThinkingDelta { text } => {
                thread.is_streaming = true;
                thread.prompt_suggestion = None;
                thread
                    .telemetry
                    .first_token_at
                    .get_or_insert_with(Instant::now);
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "正在深度思考…".to_owned();
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                if let Some(step) = group
                    .steps
                    .iter_mut()
                    .rev()
                    .find(|s| s.kind == TraceKind::Thought)
                {
                    if step.thought_body.is_empty() {
                        step.thought_body.push(text.clone());
                    } else if let Some(last) = step.thought_body.last_mut() {
                        last.push_str(text);
                    }
                    step.detail = if step.thought_body.len() == 1 {
                        let body = &step.thought_body[0];
                        let mut end = body.len().min(256);
                        while !body.is_char_boundary(end) {
                            end -= 1;
                        }
                        summarize_inline(&body[..end])
                    } else {
                        summarize_inline(&step.thought_body.join(" "))
                    };
                    if step.status != TraceStatus::Running {
                        step.mark_running();
                    }
                } else {
                    let mut step = TraceStep::simple(
                        next_step_id,
                        TraceKind::Thought,
                        "思考",
                        &summarize_inline(text),
                        None,
                    );
                    step.thought_body = vec![text.clone()];
                    step.mark_running();
                    group.steps.push(step);
                }
                refresh_trace_summary(group);
                if thread.items.len() == prev_items_len
                    && matches!(thread.items.last(), Some(ChatMessageItem::Trace(_)))
                {
                    tail_only_update = true;
                }
            }
            AgentEvent::MessageDelta { text } => {
                thread.is_streaming = true;
                thread.prompt_suggestion = None;
                thread
                    .telemetry
                    .first_token_at
                    .get_or_insert_with(Instant::now);
                let was_replying = thread.live_phase == LivePhase::Replying;
                thread.live_phase = LivePhase::Replying;
                thread.live_status_hint = "正在流式输出回复…".to_owned();
                let mut closed_running_thought = false;
                if !was_replying {
                    for item in thread.items.iter_mut().rev() {
                        match item {
                            ChatMessageItem::Trace(group) => {
                                for step in group.steps.iter_mut() {
                                    if step.kind == TraceKind::Thought
                                        && step.status == TraceStatus::Running
                                    {
                                        step.finish(TraceStatus::Completed);
                                        closed_running_thought = true;
                                    }
                                }
                            }
                            ChatMessageItem::User { .. } => break,
                            _ => {}
                        }
                    }
                }
                if let Some(ChatMessageItem::Assistant { parts, .. }) = thread.items.last_mut() {
                    if let Some((false, existing)) = parts.last_mut() {
                        existing.push_str(text);
                    } else {
                        parts.push((false, text.clone()));
                    }
                } else {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, text.clone())],
                        meta: format!("{} · 流式生成中…", thread.agent_label),
                        changes: None,
                    });
                }
                if thread.items.len() == prev_items_len
                    && !closed_running_thought
                    && matches!(thread.items.last(), Some(ChatMessageItem::Assistant { .. }))
                {
                    tail_only_update = true;
                }
            }
            AgentEvent::ToolCallStarted {
                call_id,
                name,
                input_json,
            } => {
                thread.is_streaming = true;
                let (kind, label) = map_tool_kind_and_label(name);
                let detail = summarize_tool_input(name, input_json);
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                }
                thread.live_status_hint = format!("正在执行 · {label} {detail}");
                let mut step = TraceStep::simple(next_step_id, kind, label, &detail, None);
                step.mark_running();
                if !call_id.is_empty() {
                    step.command_text = Some(format!("[{call_id}] {detail}"));
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                group.steps.push(step);
                refresh_trace_summary(group);
            }
            AgentEvent::ToolCallFinished {
                call_id,
                output_text,
                is_error,
                inline_diff,
            } => {
                let tag = format!("[{call_id}]");
                let mut matched = false;
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|s| {
                            s.command_text
                                .as_deref()
                                .is_some_and(|c| c.starts_with(&tag))
                        }) {
                            if *is_error {
                                step.extra_lines_note = Some("执行返回错误".to_owned());
                            }
                            step.finish(if *is_error {
                                TraceStatus::Failed
                            } else {
                                TraceStatus::Completed
                            });
                            if !output_text.trim().is_empty() {
                                let truncated = output_text.len() > 50 * 1024;
                                step.output_text = Some(output_text.to_string());
                                step.output_truncated = truncated;
                                if truncated && step.extra_lines_note.is_none() {
                                    step.extra_lines_note = Some(format!(
                                        "输出较长（{} 字节），仅展示预览，可复制完整输出",
                                        output_text.len()
                                    ));
                                }
                            }
                            if let Some(diff) = inline_diff {
                                for line in diff.lines().take(24) {
                                    let kind = if line.starts_with('+') {
                                        step.additions += 1;
                                        DiffLineKind::Added
                                    } else if line.starts_with('-') {
                                        step.deletions += 1;
                                        DiffLineKind::Removed
                                    } else {
                                        DiffLineKind::Context
                                    };
                                    step.lines.push((None, line.to_owned(), kind));
                                }
                            } else if !output_text.trim().is_empty() && step.lines.is_empty() {
                                for line in output_text.lines().take(12) {
                                    step.lines
                                        .push((None, line.to_owned(), DiffLineKind::Context));
                                }
                            }
                            matched = true;
                            break;
                        }
                    }
                    if matches!(item, ChatMessageItem::User { .. }) {
                        break;
                    }
                }
                if !matched && *is_error && !output_text.trim().is_empty() {
                    thread.last_error = Some(summarize_inline(output_text));
                }
            }
            AgentEvent::ApprovalRequested {
                external_request_id,
                kind,
                summary,
                details_json,
                ..
            } => {
                if !thread
                    .pending_approvals
                    .iter()
                    .any(|p| p.external_request_id == *external_request_id)
                {
                    let kind_label = match kind {
                        ApprovalKind::CommandExec => "命令执行",
                        ApprovalKind::FileChange => "文件修改",
                        ApprovalKind::Permission => "工具调用",
                        ApprovalKind::UserInput => "用户输入",
                    }
                    .to_owned();
                    let safety_warning = approval_safety_warning(*kind, details_json);
                    thread.pending_approvals.push(PendingApproval {
                        external_request_id: external_request_id.clone(),
                        kind_label,
                        summary: summary.clone(),
                        details: summarize_inline(details_json),
                        raw_details_json: details_json.clone(),
                        safety_warning,
                        expanded: false,
                    });
                }
            }
            AgentEvent::ApprovalCancelled {
                external_request_id,
            } => {
                thread
                    .pending_approvals
                    .retain(|p| p.external_request_id != *external_request_id);
                self.approval_text_answers.remove(external_request_id);
            }
            AgentEvent::SubagentStarted {
                task_id,
                description,
                subagent_type,
                background,
            } => {
                let kind = subagent_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|kind| !kind.is_empty());
                let detail = if description.trim().is_empty() {
                    kind.unwrap_or("子任务").to_owned()
                } else if let Some(kind) = kind {
                    format!("{} · {kind}", description.trim())
                } else {
                    description.trim().to_owned()
                };
                thread.is_streaming = true;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                }
                thread.live_status_hint = format!("正在运行 · 子 Agent {detail}");
                let label = if *background {
                    "后台子 Agent"
                } else {
                    "子 Agent"
                };
                let mut step =
                    TraceStep::simple(next_step_id, TraceKind::Subagent, label, &detail, None);
                step.mark_running();
                step.command_text = Some(format!("[subagent:{task_id}] {detail}"));
                let group = ensure_current_trace_group(thread, next_step_id);
                group.steps.push(step);
                refresh_trace_summary(group);
            }
            AgentEvent::SubagentActivity { task_id, summary } => {
                let tag = format!("[subagent:{task_id}]");
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|step| {
                            step.command_text
                                .as_deref()
                                .is_some_and(|text| text.starts_with(&tag))
                        }) {
                            let activity = summary.trim();
                            if !activity.is_empty() {
                                let mut lines: Vec<String> = step
                                    .output_text
                                    .as_deref()
                                    .unwrap_or("")
                                    .lines()
                                    .map(str::to_owned)
                                    .collect();
                                if lines.last().map(String::as_str) != Some(activity) {
                                    lines.push(activity.to_owned());
                                    if lines.len() > 40 {
                                        let drop_n = lines.len() - 40;
                                        lines.drain(0..drop_n);
                                    }
                                    step.output_text = Some(lines.join("\n"));
                                }
                            }
                            break;
                        }
                    }
                }
            }
            AgentEvent::SubagentFinished {
                task_id,
                status,
                summary,
            } => {
                let tag = format!("[subagent:{task_id}]");
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|step| {
                            step.command_text
                                .as_deref()
                                .is_some_and(|text| text.starts_with(&tag))
                        }) {
                            let lower = status.to_ascii_lowercase();
                            let final_status = if lower.contains("fail") || lower.contains("error")
                            {
                                TraceStatus::Failed
                            } else if lower.contains("stop") || lower.contains("cancel") {
                                TraceStatus::Cancelled
                            } else {
                                TraceStatus::Completed
                            };
                            step.finish(final_status);
                            if let Some(summary) = summary
                                .as_deref()
                                .map(str::trim)
                                .filter(|summary| !summary.is_empty())
                            {
                                let existing = step.output_text.clone().unwrap_or_default();
                                if existing.trim().is_empty() {
                                    step.output_text = Some(summary.to_owned());
                                } else if !existing.lines().any(|line| line.trim() == summary) {
                                    step.output_text = Some(format!("{existing}\n{summary}"));
                                }
                                if final_status == TraceStatus::Failed {
                                    step.extra_lines_note = Some("子 Agent 执行失败".to_owned());
                                }
                            }
                            break;
                        }
                    }
                }
            }
            AgentEvent::ContextCompaction { phase, detail } => match phase.as_str() {
                "started" => {
                    thread.live_status_hint = "正在压缩上下文…".to_owned();
                }
                "aborted" => {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, "上下文压缩已中止".to_owned())],
                        meta: format!("{} · 上下文", thread.agent_label),
                        changes: None,
                    });
                }
                _ => {
                    let text = detail
                        .as_deref()
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(|text| format!("上下文已压缩：{text}"))
                        .unwrap_or_else(|| "上下文已压缩".to_owned());
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, text)],
                        meta: format!("{} · 上下文", thread.agent_label),
                        changes: None,
                    });
                }
            },
            AgentEvent::TurnCompleted { usage } => {
                let now = Instant::now();
                let elapsed_ms = thread
                    .stream_started_at
                    .map(|start| now.saturating_duration_since(start).as_millis() as u64)
                    .unwrap_or(0);
                let first_token_ms =
                    match (thread.stream_started_at, thread.telemetry.first_token_at) {
                        (Some(start), Some(first)) if first >= start => {
                            Some(first.saturating_duration_since(start).as_millis() as u64)
                        }
                        _ => None,
                    };
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                thread.telemetry.first_token_at = None;
                thread.pending_approvals.clear();
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.kind == TraceKind::Thought
                                && step.status == TraceStatus::Running
                            {
                                step.finish(TraceStatus::Completed);
                            }
                        }
                    }
                }
                thread.telemetry.last_request_ms = elapsed_ms;
                thread.telemetry.last_first_token_ms = first_token_ms;
                let meta = match usage {
                    Some(u) => {
                        let inp = u.input_tokens.unwrap_or(0);
                        let out = u.output_tokens.unwrap_or(0);
                        let cache_r = u.cache_read_tokens.unwrap_or(0);
                        let cache_w = u.cache_creation_tokens.unwrap_or(0);
                        let (ctx_inp, ctx_cache_r, ctx_cache_w) = match u.context_snapshot {
                            Some(snap) => (
                                snap.input_tokens,
                                snap.cache_read_tokens,
                                snap.cache_creation_tokens,
                            ),
                            None => (inp, cache_r, cache_w),
                        };
                        let tel = &mut thread.telemetry;
                        tel.last_input_tokens = ctx_inp;
                        tel.last_output_tokens = out;
                        tel.last_cache_read = ctx_cache_r;
                        tel.last_cache_creation = ctx_cache_w;
                        tel.total_input_tokens = tel.total_input_tokens.saturating_add(inp);
                        tel.total_output_tokens = tel.total_output_tokens.saturating_add(out);
                        tel.total_cache_read = tel.total_cache_read.saturating_add(cache_r);
                        tel.total_cache_creation = tel.total_cache_creation.saturating_add(cache_w);
                        if let Some(win) = u.context_window.filter(|w| *w > 0) {
                            tel.context_window = Some(win);
                        }
                        if let Some(cost) = u.total_cost_microusd {
                            tel.total_cost_microusd = Some(cost);
                        }
                        if inp + out + cache_r + cache_w > 0 {
                            tel.recent_requests.insert(
                                0,
                                arcpi_contract::RequestMetric {
                                    request_id: format!("live-{}", tel.session_speed_requests + 1),
                                    model: tel.live_model.clone(),
                                    timestamp: Some("刚刚".to_owned()),
                                    input_tokens: inp,
                                    output_tokens: out,
                                    cache_read_tokens: cache_r,
                                    cache_creation_tokens: cache_w,
                                    duration_ms: (elapsed_ms > 0).then_some(elapsed_ms),
                                    first_token_ms,
                                },
                            );
                            tel.recent_requests.truncate(50);
                        }
                        // 对齐 Kettu `SPEED_BASIS = 'overall'`：仅采样 >= 50 tokens 且 >= 500ms 的请求
                        if out >= 50 && elapsed_ms >= 500 {
                            tel.speed_readings.push((out, elapsed_ms));
                            if tel.speed_readings.len() > 12 {
                                let drop_n = tel.speed_readings.len() - 12;
                                tel.speed_readings.drain(0..drop_n);
                            }
                            tel.turn_speed_tokens = tel.turn_speed_tokens.saturating_add(out);
                            tel.turn_speed_ms = tel.turn_speed_ms.saturating_add(elapsed_ms);
                            tel.turn_speed_requests = tel.turn_speed_requests.saturating_add(1);
                            tel.session_speed_tokens = tel.session_speed_tokens.saturating_add(out);
                            tel.session_speed_ms = tel.session_speed_ms.saturating_add(elapsed_ms);
                            tel.session_speed_requests =
                                tel.session_speed_requests.saturating_add(1);
                            let rate =
                                (tel.turn_speed_tokens as f64 * 1000.0) / tel.turn_speed_ms as f64;
                            thread.tok_per_sec = rate.round() as u32;
                            let rates: Vec<f64> = tel
                                .speed_readings
                                .iter()
                                .map(|(t, ms)| (*t as f64 * 1000.0) / (*ms as f64).max(1.0))
                                .collect();
                            let max_r = rates.iter().copied().fold(1.0_f64, f64::max);
                            thread.speed_bars = rates
                                .into_iter()
                                .map(|r| ((r / max_r) * 9.0).round().clamp(1.0, 9.0) as u8)
                                .collect();
                        }
                        let used_ctx = ctx_inp
                            .saturating_add(ctx_cache_r)
                            .saturating_add(ctx_cache_w);
                        if let Some(win) = tel.context_window {
                            thread.context_pct =
                                ((used_ctx.saturating_mul(100)) / win).min(100) as u8;
                            thread.context_used_label = format!(
                                "{} / {}",
                                format_compact_tokens(used_ctx),
                                format_compact_tokens(win)
                            );
                        } else {
                            let total = used_ctx.saturating_add(out);
                            thread.context_used_label = format!("本轮 {total} token");
                        }
                        format!("刚刚 · 输入 {inp} / 输出 {out} token")
                    }
                    None => "刚刚 · 已完成".to_owned(),
                };
                if let Some(ChatMessageItem::Assistant { meta: m, .. }) = thread.items.last_mut() {
                    *m = meta;
                }
                sync_tel = Some(thread.telemetry.clone());
            }
            AgentEvent::PromptSuggestion { text } => {
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && !thread.is_streaming
                    && thread.pending_approvals.is_empty()
                {
                    thread.prompt_suggestion = Some(trimmed.to_owned());
                }
            }
            AgentEvent::SessionConfig {
                models,
                current_model,
                permission_mode,
                fast_mode_state,
                claude_code_version,
                commands,
            } => {
                if !commands.is_empty() {
                    thread.commands = commands.clone();
                    let agent_key = match thread.agent_label.to_ascii_lowercase().as_str() {
                        label if label.contains("codex") => "codex",
                        label if label.contains("pi") => "pi",
                        _ => "claude",
                    };
                    cached_commands = Some((agent_key.to_owned(), commands.clone()));
                }
                if !models.is_empty() {
                    thread.model_catalog = models.clone();
                    let agent_key = match thread.agent_label.to_ascii_lowercase().as_str() {
                        label if label.contains("codex") => "codex",
                        label if label.contains("pi") => "pi",
                        _ => "claude",
                    };
                    cached_models = Some((agent_key.to_owned(), models.clone()));
                }
                if let Some(model) = current_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    thread.config_model = Some(model.to_owned());
                    thread.telemetry.live_model = Some(model.to_owned());
                    sync_tel = Some(thread.telemetry.clone());
                }
                if let Some(mode) = permission_mode {
                    thread.config_permission = Some(*mode);
                    thread.launch_permission = Some(*mode);
                }
                thread.fast_mode_state = fast_mode_state.clone();
                if let Some(version) = claude_code_version
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    thread.claude_code_version = Some(version.to_owned());
                }
            }
            AgentEvent::TurnFailed { reason } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                thread.telemetry.first_token_at = None;
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.status == TraceStatus::Running {
                                step.finish(TraceStatus::Cancelled);
                            }
                        }
                    }
                }
                thread.pending_approvals.clear();
                let reason = if reason.trim().is_empty() {
                    "回合失败".to_owned()
                } else {
                    reason.trim().to_owned()
                };
                thread.last_error = Some(summarize_inline(&reason));
                thread.items.push(ChatMessageItem::Assistant {
                    parts: vec![(false, reason)],
                    meta: format!("{} · 回合失败", thread.agent_label),
                    changes: None,
                });
            }
            AgentEvent::ProtocolWarning { reason, .. } => {
                thread.last_error = Some(summarize_inline(reason));
                if !matches!(thread.items.last(), Some(ChatMessageItem::Assistant { .. })) {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, format!("提示：{reason}"))],
                        meta: format!("{} · 警告", thread.agent_label),
                        changes: None,
                    });
                }
            }
            AgentEvent::ProcessExited {
                exit_code,
                stderr_summary,
            } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.status == TraceStatus::Running {
                                step.finish(TraceStatus::Cancelled);
                            }
                        }
                    }
                }
                // 遵守 C4：进程退出时只清理未决审批，严禁自动放行
                thread.pending_approvals.clear();
                let resume_failed = thread.pending_resume;
                thread.pending_resume = false;
                if resume_failed {
                    thread.external_session_id = None;
                    thread.launch_fork_session = false;
                    resume_handoff_label = Some(thread.agent_label.clone());
                    reset_fork_snapshot = true;
                }
                let raw_err = stderr_summary.as_deref().unwrap_or("").trim();
                let needs_auth_hint = {
                    let lower = raw_err.to_ascii_lowercase();
                    lower.contains("not logged in")
                        || lower.contains("auth")
                        || lower.contains("login")
                        || lower.contains("401")
                        || lower.contains("api key")
                };
                if !raw_err.is_empty() || exit_code.is_some_and(|c| c != 0) || resume_failed {
                    let agent = thread.agent_label.clone();
                    let cli = thread.agent_cli_executable();
                    let mut msg = if needs_auth_hint {
                        if agent.to_ascii_lowercase().contains("claude") {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 登录或设置 `ANTHROPIC_API_KEY` 后重试。")
                        } else {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 完成登录后重试。")
                        }
                    } else if !raw_err.is_empty() {
                        format!("{agent} 进程已退出：{raw_err}")
                    } else {
                        format!("{agent} 进程异常退出（退出码：{exit_code:?}）")
                    };
                    if resume_failed {
                        msg.push_str("；已清除失效的恢复点，下次发送将继承历史重新开始");
                    }
                    thread.last_error = Some(msg.clone());
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, msg)],
                        meta: format!(
                            "{} · {}",
                            thread.agent_label,
                            if resume_failed {
                                "恢复失败"
                            } else {
                                "进程已退出"
                            }
                        ),
                        changes: None,
                    });
                }
            }
        }
        if tail_only_update {
            thread.touch_tail();
        } else {
            thread.touch_view();
        }
        if let Some(label) = resume_handoff_label {
            self.pending_agent_handoff.insert(key.to_owned(), label);
        }
        if reset_fork_snapshot {
            if let Some(snapshot) = self.launch_snapshots.get_mut(key) {
                snapshot.fork_session = false;
            }
        }
        if let Some(tel) = sync_tel {
            self.telemetry_snapshots.insert(key.to_owned(), tel);
        }
        if let Some((agent_key, models)) = cached_models {
            let kind = AgentKind::from_label(&agent_key);
            self.set_models_for_agent(kind, models);
        }
        if let Some((agent_key, commands)) = cached_commands {
            let kind = AgentKind::from_label(&agent_key);
            self.set_commands_for_agent(kind, commands);
        }
    }

    /// 切换某条未决审批的详情展开状态。
    pub fn toggle_pending_approval_details(&mut self, key: &str, external_request_id: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if let Some(req) = thread
                .pending_approvals
                .iter_mut()
                .find(|p| p.external_request_id == external_request_id)
            {
                req.expanded = !req.expanded;
            }
        }
    }

    /// 原子移除一条未决审批，防止双击重复回传决策（遵守 C3）。
    pub fn resolve_pending_approval(
        &mut self,
        key: &str,
        external_request_id: &str,
    ) -> Option<PendingApproval> {
        let thread = self.chat_threads.get_mut(key)?;
        let pos = thread
            .pending_approvals
            .iter()
            .position(|p| p.external_request_id == external_request_id)?;
        Some(thread.pending_approvals.remove(pos))
    }

    /// 判断本机是否至少有一个已检测到版本的 Agent Profile。
    pub fn has_any_verified_local_agent(&self) -> bool {
        self.profiles.iter().any(|p| p.detected_version.is_some())
    }

    /// 新建对话页是否应展示新用户 Agent 安装引导卡。
    pub fn should_show_new_chat_install_guide(&self) -> bool {
        self.initial_probe_done
            && !self.install_guide_dismissed
            && !self.has_any_verified_local_agent()
    }

    /// 打开指定 Agent 的安装确认弹窗，自动选中推荐路线。
    pub fn open_agent_install_modal(
        &mut self,
        kind: AgentKind,
        profile_id: Option<ProfileId>,
        wsl_distro: Option<String>,
    ) {
        let env = if wsl_distro.is_some() {
            arcpi_contract::AgentInstallEnv::Wsl
        } else {
            arcpi_contract::AgentInstallEnv::Windows
        };
        let guide = arcpi_contract::agent_install_guide(kind, env);
        let default_route = guide
            .routes
            .iter()
            .find(|r| r.recommended)
            .or_else(|| guide.routes.first())
            .map(|r| r.id.to_owned())
            .unwrap_or_default();
        self.overlay = Some(FmOverlay::AgentInstallModal(AgentInstallModalState {
            kind,
            profile_id,
            wsl_distro,
            selected_route_id: default_route,
        }));
    }

    pub fn record_live_error(&mut self, key: &str, message: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));
        thread.is_streaming = false;
        thread.live_phase = LivePhase::Idle;
        thread.live_status_hint.clear();
        thread.stream_started_at = None;
        thread.pending_approvals.clear();
        thread.last_error = Some(message.clone());
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![(false, message)],
            meta: format!("{} · 启动失败", thread.agent_label),
            changes: None,
        });
        thread.touch_view();
    }

    /// 零拷贝读取左侧导航条所需的标量指标，避免在 `render()` 每帧深拷贝整条对话。
    pub fn chat_nav_metrics(&self, key: &str) -> (usize, usize, Option<usize>, bool) {
        if let Some(t) = self.chat_threads.get(key) {
            (
                t.nav_active_idx,
                t.nav_items.len(),
                t.nav_hover_tick,
                t.nav_open,
            )
        } else {
            (0, 1, None, false)
        }
    }

    /// 若会话关联的项目尚未探测过本地 Git，则返回 `(thread_key, project_path)` 供异步后台探测。
    pub fn pending_git_probe_for_active(&self) -> Option<(String, String)> {
        let tab = self.active_tab();
        if tab.kind != TabKind::Workspace || tab.agent.is_none() {
            return None;
        }
        let key = tab.chat_key().to_owned();
        let already_probed = self.chat_threads.get(&key).is_some_and(|t| t.git_probed);
        if already_probed {
            return None;
        }
        let proj_name = tab.path.split('/').next()?;
        let proj = self.host_projects.iter().find(|p| p.name == proj_name)?;
        Some((key, proj.path.clone()))
    }

    pub fn toggle_trace_group(&mut self, key: &str, trace_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == trace_id {
                    group.expanded = !group.expanded;
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_trace_step(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.expanded = !step.expanded;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn set_trace_step_translation(
        &mut self,
        key: &str,
        group_id: u64,
        step_id: u64,
        translated: bool,
    ) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.show_translation = translated;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_trace_step_body(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.body_expanded = !step.body_expanded;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_chat_nav(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_open = !thread.nav_open;
        if !thread.nav_open {
            thread.nav_hover_tick = None;
        }
    }

    pub fn set_chat_nav_hover(&mut self, key: &str, tick: Option<usize>, open: bool) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_hover_tick = tick;
        thread.nav_open = open;
    }

    pub fn select_chat_nav_item(&mut self, key: &str, idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_active_idx = idx;
        thread.nav_open = false;
        thread.nav_hover_tick = None;
    }

    pub fn set_session_launch_snapshot(&mut self, key: &str, snapshot: SessionLaunchSnapshot) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.launch_profile_id = snapshot.profile_id.clone();
            thread.launch_model = snapshot.model.clone();
            thread.launch_permission = snapshot.permission;
            thread.launch_effort = snapshot.effort.clone();
            thread.launch_fast_mode = snapshot.fast_mode;
            thread.launch_ultracode = snapshot.ultracode;
            thread.launch_fork_session = snapshot.fork_session;
        }
        self.launch_snapshots.insert(key.to_owned(), snapshot);
    }

    pub fn apply_launch_snapshot_to_thread(&mut self, key: &str) {
        let snapshot = self.launch_snapshots.get(key).cloned();
        let Some(thread) = self.chat_threads.get_mut(key) else {
            return;
        };
        if let Some(snapshot) = snapshot {
            thread.launch_profile_id = snapshot.profile_id;
            thread.launch_model = snapshot.model;
            thread.launch_permission = snapshot.permission;
            thread.launch_effort = snapshot.effort;
            thread.launch_fast_mode = snapshot.fast_mode;
            thread.launch_ultracode = snapshot.ultracode;
            thread.launch_fork_session = snapshot.fork_session;
        }
        if thread.model_catalog.is_empty() {
            let kind = AgentKind::from_label(&thread.agent_label);
            let cached: &[arcpi_contract::AgentModelInfo] = match kind {
                AgentKind::Claude => &self.claude_models,
                AgentKind::Codex => &self.codex_models,
                AgentKind::Pi => &self.pi_models,
                other => self
                    .extra_agent_models
                    .get(other.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            };
            if !cached.is_empty() {
                thread.model_catalog = cached.to_vec();
            }
        }
        if thread.commands.is_empty() {
            let kind = AgentKind::from_label(&thread.agent_label);
            let cached: &[arcpi_contract::AgentCommandInfo] = match kind {
                AgentKind::Claude => &self.claude_commands,
                AgentKind::Codex => &self.codex_commands,
                AgentKind::Pi => &self.pi_commands,
                other => self
                    .extra_agent_commands
                    .get(other.as_str())
                    .map(Vec::as_slice)
                    .unwrap_or(&[]),
            };
            if !cached.is_empty() {
                thread.commands = cached.to_vec();
            }
        }
    }

    pub fn apply_telemetry_snapshot_to_thread(&mut self, key: &str) {
        let Some(tel) = self.telemetry_snapshots.get(key).cloned() else {
            return;
        };
        if let Some(thread) = self.chat_threads.get_mut(key) {
            tel.apply_to_thread(thread);
        }
    }

    pub fn toggle_chat_requests_drawer(&mut self, key: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.telemetry.requests_drawer_open = !thread.telemetry.requests_drawer_open;
        }
    }

    pub fn hydrate_thread_from_transcript(
        &mut self,
        key: &str,
        src: &arcpi_contract::TranscriptTelemetry,
    ) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.telemetry.hydrate_from_transcript(src);
            let snap = thread.telemetry.clone();
            snap.apply_to_thread(thread);
            self.telemetry_snapshots.insert(key.to_owned(), snap);
        }
    }

    /// 取得并同步线程级渲染缓存（版本未变时增量应用真实高度测量）。
    pub fn ensure_chat_view_index(
        &self,
        key: &str,
    ) -> Rc<RefCell<crate::chat_window::ChatWindowIndex>> {
        let cache = self
            .chat_view_caches
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone();
        if let Some(thread) = self.chat_threads.get(key) {
            let probe = self.chat_height_probe(key);
            let measured = probe.borrow();
            cache.borrow_mut().sync(thread, &measured);
        }
        cache
    }

    /// 取得（或创建）正文文本块的布局探针。
    pub fn text_block_probe(&self, block_id: &str) -> crate::chat_window::ChatTextBlockProbe {
        let mut map = self.chat_text_block_probes.borrow_mut();
        map.entry(block_id.to_owned()).or_default().clone()
    }

    /// 取得（或创建）指定会话的真实高度探针表。
    pub fn chat_height_probe(&self, key: &str) -> crate::chat_window::ChatHeightProbe {
        let mut map = self.chat_item_heights.borrow_mut();
        map.entry(key.to_owned()).or_default().clone()
    }

    pub fn grow_chat_render_limit(&mut self, key: &str, add: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.render_limit.saturating_add(add).max(80);
        }
    }

    pub fn expand_chat_render_all(&mut self, key: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.items.len().saturating_add(8);
        }
    }

    pub fn toggle_long_message(&mut self, key: &str, item_idx: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if !thread.expanded_long_messages.remove(&item_idx) {
                thread.expanded_long_messages.insert(item_idx);
            }
            thread.touch_view();
        }
    }

    pub fn set_chat_git_branch(&mut self, key: &str, branch: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.git_branch = Some(branch);
        thread.git_search.clear();
        thread.git_search_focused = false;
    }

    pub fn toggle_chat_context_detail(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.context_detail_open = !thread.context_detail_open;
    }

    pub fn toggle_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.expanded = !set.expanded;
            thread.touch_view();
        }
    }

    pub fn toggle_changed_file(&mut self, key: &str, msg_idx: usize, file_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            if let Some(file) = set.files.iter_mut().find(|f| f.id == file_id) {
                file.expanded = !file.expanded;
            }
            thread.touch_view();
        }
    }

    pub fn expand_all_changed_files(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            let all_open = set.expanded && set.files.iter().all(|f| f.expanded);
            if all_open {
                for f in &mut set.files {
                    f.expanded = false;
                }
            } else {
                set.expanded = true;
                for f in &mut set.files {
                    f.expanded = true;
                }
            }
            thread.touch_view();
        }
    }

    pub fn toggle_revert_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.reverted = !set.reverted;
            thread.touch_view();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_pct_uses_snapshot_instead_of_multi_tool_turn_sum() {
        let mut state = FmState::new();
        let key = "ctx-snap-test";
        state.start_live_user_turn(key, "run multi tools");
        state.apply_agent_event(
            key,
            &AgentEvent::TurnCompleted {
                usage: Some(arcpi_contract::TurnUsage {
                    input_tokens: Some(10_000),
                    output_tokens: Some(500),
                    cache_read_tokens: Some(380_000),
                    cache_creation_tokens: Some(10_000),
                    context_window: Some(200_000),
                    context_snapshot: Some(arcpi_contract::ContextUsageSnapshot {
                        input_tokens: 1_000,
                        cache_read_tokens: 38_000,
                        cache_creation_tokens: 1_000,
                    }),
                    ..arcpi_contract::TurnUsage::default()
                }),
            },
        );
        let thread = state.ensure_chat_thread(key);
        assert_eq!(thread.context_pct, 20);
        assert_eq!(thread.context_used_label, "4万 / 20万");
        // 用量统计仍累加整轮计费 Token
        assert_eq!(thread.telemetry.total_input_tokens, 10_000);
        assert_eq!(thread.telemetry.total_cache_read, 380_000);
        assert_eq!(thread.telemetry.total_cache_creation, 10_000);
    }
}
