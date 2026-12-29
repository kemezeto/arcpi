//! Codex `app-server --stdio` `ProtocolCodec` 实现与 JSON-RPC 解析（从 `codex.rs` 拆出）。

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    ContextUsageSnapshot, StreamingBehavior, TurnUsage,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

use super::{CodexAdapter, CodexTurnUsage};

impl ProtocolCodec for CodexAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Codex
    }

    fn handshake_complete(&self) -> bool {
        self.handshake_done
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            executable,
            extra_args,
            ..
        } = cmd
        else {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "CodexAdapter 仅接受 StartSession 构建启动参数",
            ));
        };
        let mut args = vec!["app-server".to_owned(), "--stdio".to_owned()];
        for arg in extra_args {
            let trimmed = arg.trim();
            if trimmed == "--dangerously-bypass-approvals-and-sandbox" {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "禁止传入绕过审批与沙盒的参数",
                ));
            }
            if !trimmed.is_empty() {
                args.push(trimmed.to_owned());
            }
        }
        Ok((executable.clone(), args))
    }

    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>> {
        match cmd {
            AgentCommand::StartSession {
                cwd,
                model,
                permission_mode,
                resume_external_id,
                fork_session,
                effort,
                fast_mode,
                ..
            } => {
                self.active_thread_id = None;
                self.active_turn_id = None;
                self.pending_init_id = None;
                self.pending_thread_request_id = None;
                self.pending_model_list_id = None;
                self.pending_model_list_cursor = None;
                self.pending_settings_update_id = None;
                self.pending_user_messages.clear();
                self.outgoing_frames.clear();
                self.pending_approvals.clear();
                self.models.clear();
                self.service_tiers.clear();
                self.initialized = false;
                self.turn_usage = None;
                self.last_usage_signature = None;
                self.model_context_window = None;
                self.last_error_reason = None;
                self.handshake_done = false;
                self.start_cwd = Some(cwd.to_string_lossy().into_owned());
                self.start_resume_id = resume_external_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                self.start_fork_session = *fork_session;
                self.start_model = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                self.permission_mode = *permission_mode;
                self.current_model = self.start_model.clone();
                self.effort = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                self.fast_mode = fast_mode.unwrap_or(false);

                let init_id = self.alloc_id();
                self.pending_init_id = Some(init_id);
                let init_req = json!({
                    "jsonrpc": "2.0",
                    "id": init_id,
                    "method": "initialize",
                    "params": {
                        "clientInfo": { "name": "ArcPi", "title": "ArcPi", "version": "0.1.0" },
                        "capabilities": {
                            "experimentalApi": true,
                            "requestAttestation": false
                        }
                    }
                });
                Ok(vec![serde_json::to_string(&init_req).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::SendUserMessage {
                text,
                streaming_behavior,
                attachments,
                ..
            } => {
                if self.active_thread_id.is_none() {
                    self.pending_user_messages
                        .push((text.clone(), attachments.clone()));
                    return Ok(Vec::new());
                }
                if *streaming_behavior == Some(StreamingBehavior::Steer) {
                    if let Some(expected_turn) = self.active_turn_id.clone() {
                        let id = self.alloc_id();
                        let frame = json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "method": "turn/steer",
                            "params": {
                                "threadId": self.active_thread_id.clone().unwrap_or_default(),
                                "input": self.turn_input(text, attachments),
                                "expectedTurnId": expected_turn
                            }
                        });
                        return Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                            AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                        })?]);
                    }
                }
                let frame = self.turn_start_frame(text, attachments).ok_or_else(|| {
                    AppError::new(AppErrorCode::AdapterProtocolError, "Codex 线程尚未建立")
                })?;
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                feedback,
                ..
            } => {
                let pending = self.pending_approvals.remove(external_request_id);
                let parsed_id: Value = external_request_id
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(external_request_id.clone()));
                let allow = matches!(
                    decision,
                    ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways
                );
                let result = match pending {
                    Some((method, params)) if method.contains("permissions") => {
                        if allow {
                            json!({
                                "permissions": params.get("permissions").cloned().unwrap_or(Value::Null),
                                "scope": if *decision == ApprovalDecision::AllowAlways { "session" } else { "turn" }
                            })
                        } else {
                            json!({ "permissions": {}, "scope": "turn" })
                        }
                    }
                    Some((method, params)) if method.contains("requestUserInput") => {
                        let answers = if allow {
                            params
                                .get("questions")
                                .and_then(Value::as_array)
                                .map(|questions| {
                                    parse_request_user_input_answers(
                                        questions,
                                        feedback.as_deref().unwrap_or(""),
                                    )
                                })
                                .unwrap_or_default()
                        } else {
                            serde_json::Map::new()
                        };
                        json!({ "answers": answers })
                    }
                    _ => {
                        let decision_str = match decision {
                            ApprovalDecision::AllowOnce => "accept",
                            ApprovalDecision::AllowAlways => "acceptForSession",
                            ApprovalDecision::Deny => "decline",
                            ApprovalDecision::Cancelled => "cancel",
                        };
                        json!({ "decision": decision_str })
                    }
                };
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": parsed_id,
                    "result": result
                });
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::InterruptTurn { .. } => {
                let id = self.alloc_id();
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "turn/interrupt",
                    "params": {
                        "threadId": self.active_thread_id.clone().unwrap_or_default(),
                        "turnId": self.active_turn_id.clone().unwrap_or_default(),
                    }
                });
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::SetModel { model, .. } => {
                let next_model = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if let Some(model_name) = next_model.as_deref() {
                    self.current_model = Some(model_name.to_owned());
                    if let Some(adjusted) =
                        self.adjusted_effort_for_model(model_name, self.effort.as_deref())
                    {
                        self.effort = Some(adjusted);
                    }
                }
                if let Some(frame) = self.queue_settings_update() {
                    Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?])
                } else {
                    Ok(Vec::new())
                }
            }
            AgentCommand::SetPermissionMode { mode, .. } => {
                self.permission_mode = *mode;
                if let Some(frame) = self.queue_settings_update() {
                    Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?])
                } else {
                    Ok(Vec::new())
                }
            }
            AgentCommand::SetEffort { effort, .. } => {
                self.effort = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                if let Some(frame) = self.queue_settings_update() {
                    Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?])
                } else {
                    Ok(Vec::new())
                }
            }
            AgentCommand::SetFastMode { fast, .. } => {
                self.fast_mode = *fast;
                if let Some(frame) = self.queue_settings_update() {
                    Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?])
                } else {
                    Ok(Vec::new())
                }
            }
            AgentCommand::StopSubagent { .. } => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Codex 暂不支持停止单个子任务",
            )),
            AgentCommand::SetUltracode { .. } => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Codex 暂不支持 Ultracode",
            )),
            AgentCommand::StopSession { .. } => Ok(Vec::new()),
        }
    }

    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let val = match parse_json_line(trimmed) {
            Ok(v) => v,
            Err(warn) => return vec![*warn],
        };

        let method = val.get("method").and_then(Value::as_str).unwrap_or("");
        let params = val.get("params").unwrap_or(&Value::Null);

        // JSON-RPC 响应
        if method.is_empty() {
            let response_id = val.get("id").and_then(Value::as_u64);
            if let Some(err) = val.get("error").filter(|e| !e.is_null()) {
                let handshake_request = response_id.is_some()
                    && (response_id == self.pending_init_id
                        || response_id == self.pending_thread_request_id);
                if handshake_request {
                    self.handshake_done = true;
                }
                if response_id == self.pending_init_id {
                    self.pending_init_id = None;
                }
                if response_id == self.pending_thread_request_id {
                    self.pending_thread_request_id = None;
                }
                if response_id == self.pending_model_list_id {
                    self.pending_model_list_id = None;
                }
                if response_id == self.pending_settings_update_id {
                    self.pending_settings_update_id = None;
                }
                if handshake_request {
                    return vec![AgentEvent::ProcessExited {
                        exit_code: None,
                        stderr_summary: Some(format!("启动 Codex 会话失败：{err}")),
                    }];
                }
                return vec![AgentEvent::ProtocolWarning {
                    raw_snippet: trimmed.chars().take(256).collect(),
                    reason: format!("Codex 请求失败：{err}"),
                }];
            }
            if response_id.is_some() && response_id == self.pending_init_id {
                self.pending_init_id = None;
                self.initialized = true;
                self.queue_frame(json!({ "jsonrpc": "2.0", "method": "initialized" }));
                self.pending_model_list_cursor = None;
                self.queue_model_list_page();
                self.queue_thread_request();
                return Vec::new();
            }
            if response_id.is_some() && response_id == self.pending_model_list_id {
                self.pending_model_list_id = None;
                let result = val.get("result").unwrap_or(&Value::Null);
                if let Some(data) = result.get("data").and_then(Value::as_array) {
                    for item in data {
                        if let Some((info, tiers)) = Self::parse_model_info(item) {
                            let value = info.value.clone();
                            if !self
                                .models
                                .iter()
                                .any(|existing| existing.value.eq_ignore_ascii_case(&value))
                            {
                                self.models.push(info);
                            }
                            self.service_tiers.insert(value, tiers);
                        }
                    }
                }
                let next_cursor = result
                    .get("nextCursor")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                if let Some(cursor) = next_cursor {
                    self.pending_model_list_cursor = Some(cursor);
                    self.queue_model_list_page();
                    return Vec::new();
                }
                self.pending_model_list_cursor = None;
                return vec![self.session_config_event()];
            }
            if response_id.is_some() && response_id == self.pending_thread_request_id {
                let result = val.get("result").unwrap_or(&Value::Null);
                let thread_id = result
                    .pointer("/thread/id")
                    .or_else(|| result.pointer("/threadId"))
                    .or_else(|| result.pointer("/thread_id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if !thread_id.is_empty() {
                    return self.bind_thread(thread_id, result);
                }
                self.pending_thread_request_id = None;
                self.handshake_done = true;
                return vec![AgentEvent::ProcessExited {
                    exit_code: None,
                    stderr_summary: Some("启动 Codex 会话失败：响应缺少 thread id".to_owned()),
                }];
            }
            if response_id.is_some() && response_id == self.pending_settings_update_id {
                self.pending_settings_update_id = None;
                return vec![self.session_config_event()];
            }
            return Vec::new();
        }

        match method {
            "thread/started" => {
                if self.active_thread_id.is_some() {
                    return Vec::new();
                }
                let thread_id = params
                    .pointer("/thread/id")
                    .or_else(|| params.pointer("/threadId"))
                    .or_else(|| params.get("threadId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if thread_id.is_empty() {
                    return Vec::new();
                }
                self.bind_thread(thread_id, params)
            }
            "turn/started" => {
                if let Some(turn_id) = params
                    .pointer("/turn/id")
                    .or_else(|| params.get("turnId"))
                    .and_then(Value::as_str)
                {
                    self.active_turn_id = Some(turn_id.to_owned());
                }
                self.turn_usage = Some(CodexTurnUsage::default());
                Vec::new()
            }
            "thread/tokenUsage/updated" => {
                let Some(token_usage) = params.get("tokenUsage") else {
                    return Vec::new();
                };
                if let Some(window) = token_usage
                    .get("modelContextWindow")
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0)
                {
                    self.model_context_window = Some(window);
                }
                if self.active_turn_id.is_some() {
                    if let (Some(last), Some(total)) =
                        (token_usage.get("last"), token_usage.get("total"))
                    {
                        let num = |value: &Value, key: &str| {
                            value.get(key).and_then(Value::as_u64).unwrap_or(0)
                        };
                        let input = num(last, "inputTokens");
                        let output = num(last, "outputTokens");
                        if input > 0 || output > 0 {
                            let cached = num(last, "cachedInputTokens");
                            let cache_write = num(last, "cacheWriteInputTokens");
                            let reasoning = num(last, "reasoningOutputTokens");
                            let signature = (
                                num(total, "inputTokens"),
                                num(total, "outputTokens"),
                                num(total, "cachedInputTokens"),
                                num(total, "cacheWriteInputTokens"),
                                num(total, "reasoningOutputTokens"),
                                num(total, "totalTokens"),
                            );
                            if self.last_usage_signature != Some(signature) {
                                let acc =
                                    self.turn_usage.get_or_insert_with(CodexTurnUsage::default);
                                acc.input = acc.input.saturating_add(input);
                                acc.output = acc.output.saturating_add(output);
                                acc.cached_input = acc.cached_input.saturating_add(cached);
                                acc.cache_write = acc.cache_write.saturating_add(cache_write);
                                acc.reasoning_output =
                                    acc.reasoning_output.saturating_add(reasoning);
                                acc.last_input = input;
                                acc.last_cached_input = cached;
                                acc.last_cache_write = cache_write;
                                self.last_usage_signature = Some(signature);
                            }
                        }
                    }
                }
                Vec::new()
            }
            "item/agentMessage/delta" => params
                .get("delta")
                .and_then(Value::as_str)
                .map(|t| vec![AgentEvent::MessageDelta { text: t.to_owned() }])
                .unwrap_or_default(),
            "item/reasoning/textDelta" | "item/reasoning/summaryTextDelta" => params
                .get("delta")
                .and_then(Value::as_str)
                .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                .unwrap_or_default(),
            "item/commandExecution/requestApproval"
            | "item/fileChange/requestApproval"
            | "item/permissions/requestApproval"
            | "item/tool/requestUserInput"
            | "applyPatchApproval"
            | "execCommandApproval" => self.parse_approval_request(method, &val, params),
            "item/started" => {
                let item = params.get("item").unwrap_or(params);
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                let call_id = item
                    .get("id")
                    .or_else(|| item.get("callId"))
                    .or_else(|| item.get("itemId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if call_id.is_empty()
                    || matches!(item_type, "agentMessage" | "reasoning" | "userMessage")
                {
                    Vec::new()
                } else if item_type == "contextCompaction" {
                    vec![AgentEvent::ContextCompaction {
                        phase: "completed".to_owned(),
                        detail: None,
                    }]
                } else {
                    let name = match item_type {
                        "commandExecution" => "Bash",
                        "fileChange" => "Edit",
                        "mcpToolCall" => item
                            .get("tool")
                            .and_then(Value::as_str)
                            .unwrap_or("mcpTool"),
                        "webSearch" => "WebSearch",
                        other => other,
                    };
                    vec![AgentEvent::ToolCallStarted {
                        call_id,
                        name: name.to_owned(),
                        input_json: item.to_string(),
                    }]
                }
            }
            "item/completed" => {
                let item = params.get("item").unwrap_or(params);
                let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
                let call_id = item
                    .get("id")
                    .or_else(|| item.get("callId"))
                    .or_else(|| item.get("itemId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if call_id.is_empty()
                    || matches!(item_type, "agentMessage" | "reasoning" | "userMessage")
                {
                    Vec::new()
                } else {
                    let output_text = item
                        .get("aggregatedOutput")
                        .or_else(|| item.get("aggregated_output"))
                        .or_else(|| item.get("output"))
                        .or_else(|| item.get("result"))
                        .map(|v| match v {
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                        .unwrap_or_default();
                    let inline_diff = item
                        .get("diff")
                        .or_else(|| item.get("patch"))
                        .or_else(|| item.pointer("/changes/diff"))
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let is_error = item.get("status").and_then(Value::as_str).is_some_and(|s| {
                        s.eq_ignore_ascii_case("failed") || s.eq_ignore_ascii_case("error")
                    }) || item.get("error").is_some_and(|e| !e.is_null());
                    vec![AgentEvent::ToolCallFinished {
                        call_id,
                        output_text,
                        is_error,
                        inline_diff,
                    }]
                }
            }
            "thread/settings/updated" => {
                let settings = params.get("threadSettings").unwrap_or(params);
                if let Some(model) = settings
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.current_model = Some(model.to_owned());
                }
                if let Some(effort) = settings
                    .get("reasoningEffort")
                    .or_else(|| settings.get("effort"))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.effort = Some(effort.to_owned());
                }
                vec![self.session_config_event()]
            }
            "turn/completed" => {
                self.active_turn_id = None;
                let turn = params.get("turn").unwrap_or(&Value::Null);
                let status = turn
                    .get("status")
                    .or_else(|| params.get("status"))
                    .and_then(Value::as_str)
                    .unwrap_or("completed");
                let turn_error = turn.get("error").filter(|err| !err.is_null());
                if status.eq_ignore_ascii_case("failed") || turn_error.is_some() {
                    let reason = turn_error
                        .and_then(|err| {
                            err.get("message")
                                .and_then(Value::as_str)
                                .or_else(|| err.as_str())
                        })
                        .map(str::trim)
                        .filter(|reason| !reason.is_empty())
                        .map(str::to_owned)
                        .or_else(|| self.last_error_reason.take())
                        .unwrap_or_else(|| "Codex 回合失败".to_owned());
                    self.turn_usage = None;
                    self.last_error_reason = None;
                    return vec![AgentEvent::TurnFailed { reason }];
                }
                self.last_error_reason = None;
                let usage = self
                    .turn_usage
                    .take()
                    .filter(|u| {
                        u.input > 0 || u.output > 0 || u.cached_input > 0 || u.cache_write > 0
                    })
                    .map(|u| {
                        let context_snapshot =
                            (u.last_input > 0 || u.last_cached_input > 0 || u.last_cache_write > 0)
                                .then_some(ContextUsageSnapshot {
                                    input_tokens: u
                                        .last_input
                                        .saturating_sub(u.last_cached_input)
                                        .saturating_sub(u.last_cache_write),
                                    cache_read_tokens: u.last_cached_input,
                                    cache_creation_tokens: u.last_cache_write,
                                });
                        TurnUsage {
                            input_tokens: Some(
                                u.input
                                    .saturating_sub(u.cached_input)
                                    .saturating_sub(u.cache_write),
                            ),
                            output_tokens: Some(u.output),
                            cache_read_tokens: Some(u.cached_input),
                            cache_creation_tokens: Some(u.cache_write),
                            context_window: self.model_context_window,
                            total_cost_microusd: None,
                            model_usage: None,
                            context_snapshot,
                        }
                    });
                vec![AgentEvent::TurnCompleted { usage }]
            }
            "error" => {
                let reason = params
                    .get("message")
                    .or_else(|| params.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Codex 返回错误")
                    .to_owned();
                self.last_error_reason = Some(reason.clone());
                vec![AgentEvent::ProtocolWarning {
                    raw_snippet: trimmed.chars().take(256).collect(),
                    reason,
                }]
            }
            _ => Vec::new(),
        }
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outgoing_frames)
    }
}

fn option_label_for_answer(question: &Value, answer: &str) -> Option<String> {
    let trimmed = answer.trim();
    if trimmed.is_empty() {
        return None;
    }
    question
        .get("options")
        .and_then(Value::as_array)
        .and_then(|options| {
            options.iter().find_map(|opt| {
                let label = opt.get("label").and_then(Value::as_str)?.trim();
                let description = opt
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                (label.eq_ignore_ascii_case(trimmed) || description.eq_ignore_ascii_case(trimmed))
                    .then(|| label.to_owned())
            })
        })
}

pub(super) fn parse_request_user_input_answers(
    questions: &[Value],
    feedback: &str,
) -> serde_json::Map<String, Value> {
    let mut answers = serde_json::Map::new();
    let feedback_text = feedback.trim();
    if feedback_text.is_empty() {
        return answers;
    }
    let structured = serde_json::from_str::<Value>(feedback_text)
        .ok()
        .and_then(|value| value.as_object().cloned());
    let single_question = questions.len() == 1;
    for question in questions {
        let question_id = question.get("id").and_then(Value::as_str).unwrap_or("");
        if question_id.is_empty() {
            continue;
        }
        let chosen: Option<String> = if let Some(map) = structured.as_ref() {
            let keys = [
                question.get("question").and_then(Value::as_str),
                Some(question_id),
                question.get("header").and_then(Value::as_str),
            ];
            keys.into_iter().flatten().find_map(|key| {
                map.get(key).and_then(|value| match value {
                    Value::String(text) => Some(text.clone()),
                    Value::Array(items) => items.iter().find_map(Value::as_str).map(str::to_owned),
                    Value::Object(obj) => obj
                        .get("answers")
                        .and_then(Value::as_array)
                        .and_then(|items| items.iter().find_map(Value::as_str).map(str::to_owned)),
                    _ => None,
                })
            })
        } else if single_question {
            Some(feedback_text.to_owned())
        } else {
            // 多问题但非 JSON：仅当文本恰好匹配某题选项时回传，不复制到所有题。
            option_label_for_answer(question, feedback_text)
        };
        let Some(chosen) = chosen else {
            continue;
        };
        let normalized = option_label_for_answer(question, &chosen).unwrap_or(chosen);
        if !normalized.trim().is_empty() {
            answers.insert(question_id.to_owned(), json!({ "answers": [normalized] }));
        }
    }
    answers
}
