//! Claude Code `stream-json` `ProtocolCodec` 实现与事件解析（从 `claude.rs` 拆出）。

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    ApprovalKind, ApprovalOption, ContextUsageSnapshot, PermissionMode, TurnUsage,
};
use serde_json::{json, Value};

use crate::claude_transcript::{parse_model_usage_map, spent_since_model_usage, usd_to_microusd};
use crate::common::{extract_inline_diff, parse_json_line, protocol_warning};
use crate::ProtocolCodec;

use super::{ClaudeAdapter, ClaudePendingRequest};

impl ProtocolCodec for ClaudeAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Claude
    }

    fn handshake_complete(&self) -> bool {
        self.handshake_complete
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            executable,
            model,
            permission_mode,
            extra_args,
            resume_external_id,
            fork_session,
            effort,
            prompt_suggestions,
            ..
        } = cmd
        else {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "ClaudeAdapter 仅接受 StartSession 构建启动参数",
            ));
        };

        let mut args = vec![
            "-p".to_owned(),
            "--input-format".to_owned(),
            "stream-json".to_owned(),
            "--output-format".to_owned(),
            "stream-json".to_owned(),
            "--verbose".to_owned(),
            "--include-partial-messages".to_owned(),
            "--replay-user-messages".to_owned(),
            "--forward-subagent-text".to_owned(),
            "--setting-sources".to_owned(),
            "user,project,local".to_owned(),
            "--permission-mode".to_owned(),
            Self::permission_mode_arg(*permission_mode).to_owned(),
            "--permission-prompts".to_owned(),
            "host".to_owned(),
            "--permission-prompt-tool".to_owned(),
            "stdio".to_owned(),
        ];
        if *permission_mode == PermissionMode::FullAccess {
            args.push("--allow-dangerously-skip-permissions".to_owned());
        }
        if *prompt_suggestions {
            args.push("--prompt-suggestions".to_owned());
            args.push("true".to_owned());
        }
        if let Some(m) = model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            args.push("--model".to_owned());
            args.push(m.to_owned());
        }
        if let Some(level) = effort.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            args.push("--effort".to_owned());
            args.push(level.to_owned());
        }
        if let Some(resume_id) = resume_external_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            args.push("--resume".to_owned());
            args.push(resume_id.to_owned());
            if *fork_session {
                args.push("--fork-session".to_owned());
            }
        }
        for arg in extra_args {
            let trimmed = arg.trim();
            if trimmed == "--dangerously-skip-permissions"
                || trimmed == "--allow-dangerously-skip-permissions"
            {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "禁止传入跳过权限审批的参数",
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
            AgentCommand::SendUserMessage {
                text, attachments, ..
            } => {
                let mut content = vec![json!({ "type": "text", "text": text })];
                for attachment in attachments {
                    if let Some((mime_type, data)) =
                        crate::attachments::read_image_attachment(attachment)
                    {
                        content.push(json!({
                            "type": "image",
                            "source": {
                                "type": "base64",
                                "media_type": mime_type,
                                "data": data,
                            }
                        }));
                    }
                }
                let frame = json!({
                    "type": "user",
                    "message": {
                        "role": "user",
                        "content": content
                    }
                });
                let encoded = serde_json::to_string(&frame).map_err(|err| {
                    AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("序列化 Claude 用户消息失败: {err}"),
                    )
                })?;
                Ok(vec![encoded])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                feedback,
                ..
            } => {
                let behavior = match decision {
                    ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways => "allow",
                    ApprovalDecision::Deny | ApprovalDecision::Cancelled => "deny",
                };
                let mut response = json!({ "behavior": behavior });
                let pending = self.pending_permission_inputs.remove(external_request_id);
                let mut used_updated_input = false;
                if behavior == "allow" {
                    if let Some((tool_name, input)) = pending.as_ref() {
                        if let Some(feedback) = feedback.as_deref().filter(|s| !s.trim().is_empty())
                        {
                            if tool_name == "AskUserQuestion" || input.get("questions").is_some() {
                                let answers = parse_question_answers(input, feedback);
                                if !answers.is_empty() {
                                    let mut updated = input.clone();
                                    updated["answers"] = Value::Object(answers);
                                    response["updatedInput"] = updated;
                                    used_updated_input = true;
                                }
                            }
                        }
                        if !used_updated_input && input.is_object() {
                            response["updatedInput"] = input.clone();
                        }
                    }
                }
                if !used_updated_input {
                    if let Some(msg) = feedback.as_deref().filter(|s| !s.trim().is_empty()) {
                        response["message"] = Value::String(msg.to_owned());
                    }
                }
                // Claude CLI 2.1 stream-json 控制协议：request_id 嵌在 response 对象内
                let frame = json!({
                    "type": "control_response",
                    "response": {
                        "subtype": "success",
                        "request_id": external_request_id,
                        "response": response,
                    },
                });
                let encoded = serde_json::to_string(&frame).map_err(|err| {
                    AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("序列化 Claude 审批响应失败: {err}"),
                    )
                })?;
                Ok(vec![encoded])
            }
            AgentCommand::InterruptTurn { .. } => {
                let frame = self.control_request_frame(
                    ClaudePendingRequest::Interrupt,
                    json!({ "subtype": "interrupt" }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::StopSubagent { task_id, .. } => {
                let frame = self.control_request_frame(
                    ClaudePendingRequest::StopSubagent,
                    json!({ "subtype": "stop_task", "task_id": task_id }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetModel { model, .. } => {
                let model_val = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(|s| Value::String(s.to_owned()))
                    .unwrap_or(Value::Null);
                let frame = self.control_request_frame(
                    ClaudePendingRequest::SetModel,
                    json!({ "subtype": "set_model", "model": model_val }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetPermissionMode { mode, .. } => {
                let frame = self.control_request_frame(
                    ClaudePendingRequest::SetPermissionMode,
                    json!({
                        "subtype": "set_permission_mode",
                        "mode": Self::permission_mode_arg(*mode),
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetEffort { effort, .. } => {
                let value = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(|s| Value::String(s.to_owned()))
                    .unwrap_or(Value::Null);
                let frame = self.control_request_frame(
                    ClaudePendingRequest::ApplyFlags,
                    json!({
                        "subtype": "apply_flag_settings",
                        "settings": { "effortLevel": value },
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetFastMode { fast, .. } => {
                let frame = self.control_request_frame(
                    ClaudePendingRequest::ApplyFlags,
                    json!({
                        "subtype": "apply_flag_settings",
                        "settings": { "fastMode": *fast },
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetUltracode { enabled, .. } => {
                let frame = self.control_request_frame(
                    ClaudePendingRequest::ApplyFlags,
                    json!({
                        "subtype": "apply_flag_settings",
                        "settings": { "ultracode": *enabled },
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::StartSession {
                effort,
                fast_mode,
                ultracode,
                ..
            } => {
                self.handshake_complete = false;
                let mut frames = vec![self.control_request_frame(
                    ClaudePendingRequest::Initialize,
                    json!({ "subtype": "initialize" }),
                )?];
                let mut settings = serde_json::Map::new();
                if let Some(level) = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                {
                    settings.insert("effortLevel".to_owned(), Value::String(level.to_owned()));
                }
                if let Some(fast) = fast_mode {
                    settings.insert("fastMode".to_owned(), Value::Bool(*fast));
                }
                if let Some(enabled) = ultracode {
                    settings.insert("ultracode".to_owned(), Value::Bool(*enabled));
                }
                if !settings.is_empty() {
                    frames.push(self.control_request_frame(
                        ClaudePendingRequest::ApplyFlags,
                        json!({
                            "subtype": "apply_flag_settings",
                            "settings": Value::Object(settings),
                        }),
                    )?);
                }
                Ok(frames)
            }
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
        // 子 Agent 转发消息带 parent_tool_use_id：不混入主对话，提取为子任务动态摘要。
        if let Some(parent_tool_use_id) = val
            .get("parent_tool_use_id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
        {
            let task_id = val
                .get("agent_id")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .unwrap_or(parent_tool_use_id)
                .to_owned();
            let Some(summary) = Self::subagent_activity_summary(&val) else {
                return Vec::new();
            };
            return vec![AgentEvent::SubagentActivity { task_id, summary }];
        }

        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "prompt_suggestion" => {
                let text = val
                    .get("suggestion")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                match text {
                    Some(text) => vec![AgentEvent::PromptSuggestion { text }],
                    None => Vec::new(),
                }
            }
            "system" => match val.get("subtype").and_then(Value::as_str).unwrap_or("") {
                // 仅 Init 帧代表会话启动；hook 等后续 system 帧不能重置 UI 状态
                "init" => {
                    let session_id = val
                        .get("session_id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    if session_id.is_empty() {
                        return Vec::new();
                    }
                    let model = val.get("model").and_then(Value::as_str).map(str::to_owned);
                    if model.is_some() {
                        self.session_model = model.clone();
                        self.current_model = model.clone();
                    }
                    let mut out = vec![AgentEvent::SessionStarted {
                        external_session_id: session_id,
                        model,
                    }];
                    if !self.models.is_empty() {
                        out.push(self.session_config_event());
                    }
                    out
                }
                // 子 Agent 任务生命周期（Claude Code `system/task_started` / `task_notification`）
                "task_started" => {
                    let Some(task_id) = val
                        .get("task_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|task_id| !task_id.is_empty())
                    else {
                        return Vec::new();
                    };
                    let description = val
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .unwrap_or("")
                        .to_owned();
                    let subagent_type = val
                        .get("subagent_type")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|kind| !kind.is_empty())
                        .map(str::to_owned);
                    let background = val
                        .get("is_backgrounded")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    vec![AgentEvent::SubagentStarted {
                        task_id: task_id.to_owned(),
                        description,
                        subagent_type,
                        background,
                    }]
                }
                "compact_boundary" => vec![AgentEvent::ContextCompaction {
                    phase: "completed".to_owned(),
                    detail: val
                        .get("summary")
                        .and_then(Value::as_str)
                        .map(|text| text.chars().take(160).collect::<String>()),
                }],
                "task_progress" => {
                    let Some(task_id) = val
                        .get("task_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|task_id| !task_id.is_empty())
                    else {
                        return Vec::new();
                    };
                    let Some(summary) = val
                        .get("description")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|description| !description.is_empty())
                    else {
                        return Vec::new();
                    };
                    vec![AgentEvent::SubagentActivity {
                        task_id: task_id.to_owned(),
                        summary: summary.to_owned(),
                    }]
                }
                "task_notification" => {
                    let Some(task_id) = val
                        .get("task_id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|task_id| !task_id.is_empty())
                    else {
                        return Vec::new();
                    };
                    let status = val
                        .get("status")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|status| !status.is_empty())
                        .unwrap_or("completed")
                        .to_owned();
                    let summary = val
                        .get("summary")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|summary| !summary.is_empty())
                        .map(str::to_owned);
                    vec![AgentEvent::SubagentFinished {
                        task_id: task_id.to_owned(),
                        status,
                        summary,
                    }]
                }
                // CLI 在 /plan、审批切换等场景主动回报当前权限模式（如 system/status permissionMode=plan）
                "status" => {
                    let Some(mode) = val
                        .get("permissionMode")
                        .and_then(Value::as_str)
                        .and_then(Self::parse_permission_mode)
                    else {
                        return Vec::new();
                    };
                    if self.permission_mode == Some(mode) {
                        return Vec::new();
                    }
                    self.permission_mode = Some(mode);
                    vec![self.session_config_event()]
                }
                _ => Vec::new(),
            },
            "stream_event" => {
                let Some(delta) = val.pointer("/event/delta") else {
                    return Vec::new();
                };
                match delta.get("type").and_then(Value::as_str) {
                    Some("text_delta") => delta
                        .get("text")
                        .and_then(Value::as_str)
                        .map(|t| {
                            self.saw_stream_text_delta = true;
                            vec![AgentEvent::MessageDelta { text: t.to_owned() }]
                        })
                        .unwrap_or_default(),
                    Some("thinking_delta") => delta
                        .get("thinking")
                        .and_then(Value::as_str)
                        .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                        .unwrap_or_default(),
                    _ => Vec::new(),
                }
            }
            "assistant" => self.parse_assistant_message(&val),
            "user" => self.parse_user_tool_results(&val),
            "control_request" => self.parse_control_request(&val, trimmed),
            "control_cancel_request" => {
                if let Some(request_id) = val.get("request_id").and_then(Value::as_str) {
                    self.pending_permission_inputs.remove(request_id);
                    vec![AgentEvent::ApprovalCancelled {
                        external_request_id: request_id.to_owned(),
                    }]
                } else {
                    Vec::new()
                }
            }
            "control_response" => self.parse_control_response(&val, trimmed),
            "result" => {
                self.saw_stream_text_delta = false;
                self.pending_permission_inputs.clear();
                let last_context = self.last_request_context.take();
                if val.get("is_error").and_then(Value::as_bool) == Some(true) {
                    let reason = val
                        .get("result")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_owned)
                        .or_else(|| {
                            val.get("errors")
                                .and_then(Value::as_array)
                                .and_then(|errors| {
                                    errors.iter().find_map(|item| {
                                        item.as_str()
                                            .map(str::trim)
                                            .filter(|text| !text.is_empty())
                                            .map(str::to_owned)
                                    })
                                })
                        })
                        .unwrap_or_else(|| "Claude 回合失败".to_owned());
                    return vec![AgentEvent::TurnFailed { reason }];
                }
                let mut out = Vec::new();
                let parsed_model_usage = val
                    .get("modelUsage")
                    .map(parse_model_usage_map)
                    .filter(|m| !m.is_empty());
                let delta_model_usage = parsed_model_usage.as_ref().map(|totals| {
                    let base = self
                        .session_totals
                        .as_ref()
                        .or(self.inherited_totals.as_ref());
                    let diff = match base {
                        Some(before) => spent_since_model_usage(totals, before),
                        None => totals.clone(),
                    };
                    self.session_totals = Some(totals.clone());
                    diff
                });
                let total_cost_microusd = val
                    .get("total_cost_usd")
                    .and_then(Value::as_f64)
                    .and_then(usd_to_microusd);
                let context_window = parsed_model_usage
                    .as_ref()
                    .and_then(|mu| {
                        let preferred = self
                            .session_model
                            .as_deref()
                            .and_then(|m| mu.get(m))
                            .and_then(|v| v.context_window)
                            .filter(|w| *w > 0);
                        preferred.or_else(|| {
                            mu.values()
                                .filter_map(|v| {
                                    let win = v.context_window?;
                                    if win == 0 {
                                        return None;
                                    }
                                    let inp = v.input_tokens
                                        + v.cache_read_tokens
                                        + v.cache_creation_tokens;
                                    Some((inp, win))
                                })
                                .max_by_key(|(inp, _)| *inp)
                                .map(|(_, win)| win)
                        })
                    })
                    .or_else(|| {
                        self.session_model
                            .as_deref()
                            .filter(|m| m.trim().to_ascii_lowercase().ends_with("[1m]"))
                            .map(|_| 1_000_000)
                    });
                let usage = val.get("usage").map(|u| TurnUsage {
                    input_tokens: u.get("input_tokens").and_then(Value::as_u64),
                    output_tokens: u.get("output_tokens").and_then(Value::as_u64),
                    cache_read_tokens: u.get("cache_read_input_tokens").and_then(Value::as_u64),
                    cache_creation_tokens: u
                        .get("cache_creation_input_tokens")
                        .and_then(Value::as_u64),
                    context_window,
                    total_cost_microusd,
                    model_usage: delta_model_usage.or(parsed_model_usage),
                    context_snapshot: last_context,
                });
                out.push(AgentEvent::TurnCompleted { usage });
                out
            }
            _ => Vec::new(),
        }
    }
}

fn parse_question_answers(input: &Value, feedback: &str) -> serde_json::Map<String, Value> {
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(feedback) {
        return map.into_iter().collect();
    }
    let mut answers = serde_json::Map::new();
    if let Some(question) = input
        .get("questions")
        .and_then(Value::as_array)
        .and_then(|questions| questions.first())
        .and_then(|item| item.get("question"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        answers.insert(
            question.to_owned(),
            Value::String(feedback.trim().to_owned()),
        );
    }
    answers
}

impl ClaudeAdapter {
    fn parse_assistant_message(&mut self, val: &Value) -> Vec<AgentEvent> {
        if let Some(u) = val.pointer("/message/usage") {
            let input_tokens = u.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
            let cache_read_tokens = u
                .get("cache_read_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let cache_creation_tokens = u
                .get("cache_creation_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let snap = ContextUsageSnapshot {
                input_tokens,
                cache_read_tokens,
                cache_creation_tokens,
            };
            if snap.total_input() > 0 {
                self.last_request_context = Some(snap);
            }
        }
        let Some(items) = val.pointer("/message/content").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            match item.get("type").and_then(Value::as_str) {
                Some("text") if !self.saw_stream_text_delta => {
                    if let Some(t) = item
                        .get("text")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                    {
                        out.push(AgentEvent::MessageDelta { text: t.to_owned() });
                    }
                }
                Some("tool_use") => {
                    let call_id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned();
                    let name = item
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_owned();
                    let input = item.get("input").cloned().unwrap_or_else(|| json!({}));
                    let diff = extract_inline_diff(&input);
                    if !call_id.is_empty() {
                        self.tool_diffs.insert(call_id.clone(), diff);
                    }
                    let input_json =
                        serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_owned());
                    out.push(AgentEvent::ToolCallStarted {
                        call_id,
                        name,
                        input_json,
                    });
                }
                _ => {}
            }
        }
        out
    }

    fn parse_user_tool_results(&mut self, val: &Value) -> Vec<AgentEvent> {
        let Some(items) = val.pointer("/message/content").and_then(Value::as_array) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in items {
            if item.get("type").and_then(Value::as_str) == Some("tool_result") {
                let call_id = item
                    .get("tool_use_id")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let output_text = match item.get("content") {
                    Some(Value::String(s)) => s.clone(),
                    Some(other) => other.to_string(),
                    None => String::new(),
                };
                let is_error = item
                    .get("is_error")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let inline_diff = self.tool_diffs.remove(&call_id).flatten();
                out.push(AgentEvent::ToolCallFinished {
                    call_id,
                    output_text,
                    is_error,
                    inline_diff,
                });
            }
        }
        out
    }

    fn parse_control_request(&mut self, val: &Value, raw: &str) -> Vec<AgentEvent> {
        let Some(request_id) = val.get("request_id").and_then(Value::as_str) else {
            return vec![protocol_warning(raw, "control_request 缺少 request_id")];
        };
        let Some(req) = val.get("request") else {
            return vec![protocol_warning(raw, "control_request 缺少 request")];
        };
        if req.get("subtype").and_then(Value::as_str) != Some("can_use_tool") {
            return Vec::new();
        }
        let tool_name = req
            .get("tool_name")
            .and_then(Value::as_str)
            .unwrap_or("Tool");
        let input = req.get("input").cloned().unwrap_or_else(|| json!({}));
        self.pending_permission_inputs
            .insert(request_id.to_owned(), (tool_name.to_owned(), input.clone()));
        let kind = match tool_name {
            "Bash" => ApprovalKind::CommandExec,
            "Write" | "Edit" | "MultiEdit" => ApprovalKind::FileChange,
            _ => ApprovalKind::Permission,
        };
        let summary = format!("请求调用工具 {tool_name}");
        let details_json = serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_owned());
        vec![AgentEvent::ApprovalRequested {
            external_request_id: request_id.to_owned(),
            kind,
            summary,
            details_json,
            options: vec![
                ApprovalOption {
                    decision: ApprovalDecision::AllowOnce,
                    label: "允许一次".to_owned(),
                },
                ApprovalOption {
                    decision: ApprovalDecision::Deny,
                    label: "拒绝".to_owned(),
                },
            ],
        }]
    }
}
