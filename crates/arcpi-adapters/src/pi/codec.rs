//! `PiAdapter` 的 `ProtocolCodec` 实现（自 `pi.rs` 纯结构拆分）。

use super::*;

impl ProtocolCodec for PiAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Pi
    }

    fn handshake_complete(&self) -> bool {
        self.handshake_done
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            session_id,
            cwd,
            executable,
            model,
            permission_mode,
            effort,
            resume_external_id,
            fork_session,
            extra_args,
            ..
        } = cmd
        else {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "PiAdapter 仅接受 StartSession 构建启动参数",
            ));
        };
        let mut args = vec!["--mode".to_owned(), "rpc".to_owned()];
        let wsl_distro =
            arcpi_contract::wsl_target_for_path(&cwd.to_string_lossy()).map(|(distro, _)| distro);
        let (mode_file, extension) =
            install_pi_permission_gate(&pi_extension_dir(), session_id.as_str(), *permission_mode)?;
        *self.permission_mode_file.borrow_mut() = Some(mode_file.clone());
        let mut env_pairs = Vec::new();
        if let Some(distro) = wsl_distro {
            let map_wsl_path = |path: &std::path::Path| -> AppResult<String> {
                arcpi_contract::map_windows_path_to_wsl(&path.to_string_lossy(), &distro)
                    .ok_or_else(|| {
                        AppError::new(
                            AppErrorCode::AdapterProtocolError,
                            "无法将 Pi 权限门控路径映射到 WSL 发行版，请检查 Windows 与发行版挂载配置",
                        )
                    })
            };
            args.push("-e".to_owned());
            args.push(map_wsl_path(&extension)?);
            env_pairs.push((
                "ARCPI_PI_PERMISSION_FILE".to_owned(),
                map_wsl_path(&mode_file)?,
            ));
            let mut wsl_env = std::env::var("WSLENV").unwrap_or_default();
            let has_var = wsl_env
                .split(':')
                .any(|part| part.split('/').next() == Some("ARCPI_PI_PERMISSION_FILE"));
            if !has_var {
                if !wsl_env.is_empty() {
                    wsl_env.push(':');
                }
                wsl_env.push_str("ARCPI_PI_PERMISSION_FILE");
            }
            env_pairs.push(("WSLENV".to_owned(), wsl_env));
        } else {
            args.push("-e".to_owned());
            args.push(extension.to_string_lossy().into_owned());
            env_pairs.push((
                "ARCPI_PI_PERMISSION_FILE".to_owned(),
                mode_file.to_string_lossy().into_owned(),
            ));
        }
        *self.spawn_env_pairs.borrow_mut() = env_pairs;
        if let Some(session) = resume_external_id
            .as_deref()
            .map(str::trim)
            .filter(|session| !session.is_empty())
        {
            args.push(if *fork_session { "--fork" } else { "--session" }.to_owned());
            args.push(session.to_owned());
        }
        if let Some(m) = model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            args.push("--model".to_owned());
            args.push(m.to_owned());
        }
        if let Some(level) = effort
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            args.push("--thinking".to_owned());
            args.push(level.to_owned());
        }
        for arg in extra_args {
            let trimmed = arg.trim();
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("dangerously-skip")
                || lower.contains("skip-permissions")
                || lower.contains("bypass-approvals")
                || lower.contains("bypass-approval")
            {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "禁止传入跳过审批参数",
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
                permission_mode, ..
            } => {
                self.pending_requests.clear();
                self.models.clear();
                self.commands.clear();
                self.available_levels.clear();
                self.current_model = None;
                self.thinking_level = None;
                self.session_emitted = false;
                self.outgoing_frames.clear();
                self.cumulative_tokens = (0, 0, 0, 0);
                self.context_window = None;
                self.permission_mode = *permission_mode;
                self.turn_error = None;
                self.turn_aborted = false;
                self.handshake_done = false;
                self.write_permission_mode_file(*permission_mode)
                    .map_err(|err| {
                        AppError::new(
                            AppErrorCode::AdapterProtocolError,
                            format!("更新 Pi 权限模式失败：{err}"),
                        )
                    })?;
                let state =
                    self.request_frame(PiPendingRequest::GetState, json!({ "type": "get_state" }))?;
                let models = self.request_frame(
                    PiPendingRequest::GetModels,
                    json!({ "type": "get_available_models" }),
                )?;
                let levels = self.request_frame(
                    PiPendingRequest::GetLevels,
                    json!({ "type": "get_available_thinking_levels" }),
                )?;
                let commands = self.request_frame(
                    PiPendingRequest::GetCommands,
                    json!({ "type": "get_commands" }),
                )?;
                Ok(vec![state, models, levels, commands])
            }
            AgentCommand::SendUserMessage {
                text,
                streaming_behavior,
                attachments,
                ..
            } => {
                let images: Vec<Value> = attachments
                    .iter()
                    .filter_map(|attachment| {
                        crate::attachments::read_image_attachment(attachment).map(
                            |(mime_type, data)| {
                                json!({
                                    "type": "image",
                                    "data": data,
                                    "mimeType": mime_type,
                                })
                            },
                        )
                    })
                    .collect();
                let mut frame = if *streaming_behavior == Some(StreamingBehavior::Steer) {
                    json!({
                        "id": self.alloc_id(),
                        "type": "steer",
                        "message": text,
                    })
                } else {
                    let mut frame = json!({
                        "id": self.alloc_id(),
                        "type": "prompt",
                        "message": text,
                    });
                    if let Some(behavior) = streaming_behavior {
                        frame["streamingBehavior"] = Value::String(
                            match behavior {
                                StreamingBehavior::Steer => "steer",
                                StreamingBehavior::FollowUp => "followUp",
                            }
                            .to_owned(),
                        );
                    }
                    frame
                };
                if !images.is_empty() {
                    frame["images"] = Value::Array(images);
                }
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::InterruptTurn { .. } => {
                let clear = json!({ "id": self.alloc_id(), "type": "clear_queue" });
                let abort = json!({ "id": self.alloc_id(), "type": "abort" });
                Ok(vec![
                    serde_json::to_string(&clear).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                    serde_json::to_string(&abort).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                ])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                feedback,
                ..
            } => {
                let allow = matches!(
                    decision,
                    ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways
                );
                let pending = self.pending_dialogs.remove(external_request_id);
                let mut frame = json!({
                    "type": "extension_ui_response",
                    "id": external_request_id,
                });
                match pending {
                    Some(PiPendingDialog::Select { choices }) => {
                        if !allow {
                            frame["cancelled"] = Value::Bool(true);
                        } else if let Some(value) =
                            feedback.as_deref().map(str::trim).filter(|s| !s.is_empty())
                        {
                            frame["value"] = Value::String(value.to_owned());
                        } else if let Some(first) = choices.first() {
                            frame["value"] = Value::String(first.clone());
                        } else {
                            frame["cancelled"] = Value::Bool(true);
                        }
                    }
                    Some(PiPendingDialog::Confirm) | None => {
                        frame["confirmed"] = Value::Bool(allow);
                    }
                    Some(PiPendingDialog::Input) => {
                        if allow {
                            if let Some(value) =
                                feedback.as_deref().map(str::trim).filter(|s| !s.is_empty())
                            {
                                frame["value"] = Value::String(value.to_owned());
                            } else {
                                frame["cancelled"] = Value::Bool(true);
                            }
                        } else {
                            frame["cancelled"] = Value::Bool(true);
                        }
                    }
                }
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::SetModel { model, .. } => {
                let Some(raw) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    return Ok(Vec::new());
                };
                let Some((provider, model_id)) = raw
                    .split_once('/')
                    .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
                else {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("Pi 模型切换需要 provider/modelId 格式，收到：{raw}"),
                    ));
                };
                let frame = self.request_frame(
                    PiPendingRequest::SetModel,
                    json!({
                        "type": "set_model",
                        "provider": provider,
                        "modelId": model_id,
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetEffort { effort, .. } => {
                let level = match effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                {
                    Some(level) => level.to_owned(),
                    None => {
                        if self.available_levels.iter().any(|l| l == "medium") {
                            "medium".to_owned()
                        } else if let Some(first) = self.available_levels.first() {
                            first.clone()
                        } else {
                            return Ok(Vec::new());
                        }
                    }
                };
                let frame = self.request_frame(
                    PiPendingRequest::SetThinkingLevel(Some(level.clone())),
                    json!({ "type": "set_thinking_level", "level": level }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::StopSubagent { .. } => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Pi 暂不支持停止单个子任务",
            )),
            AgentCommand::SetPermissionMode { mode, .. } => {
                if self.permission_mode_file.borrow().is_none() {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        "Pi 权限门控仅支持本机 Windows/桌面会话",
                    ));
                }
                self.permission_mode = *mode;
                let result = self.write_permission_mode_file(*mode);
                if let Err(err) = result {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("更新 Pi 权限模式失败：{err}"),
                    ));
                }
                Ok(Vec::new())
            }
            AgentCommand::SetFastMode { .. } | AgentCommand::SetUltracode { .. } => {
                Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "Pi 暂不支持该会话配置项",
                ))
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
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "response" => self.parse_response(&val, trimmed),
            "session" | "session_started" => {
                let session_id = val
                    .get("sessionId")
                    .or_else(|| val.get("session_id"))
                    .or_else(|| val.pointer("/session/id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if session_id.is_empty() {
                    Vec::new()
                } else {
                    self.session_emitted = true;
                    vec![AgentEvent::SessionStarted {
                        external_session_id: session_id,
                        model: self.current_model.clone().or_else(|| {
                            val.get("model").and_then(Value::as_str).map(str::to_owned)
                        }),
                    }]
                }
            }
            "message_update" => {
                let delta_type = val
                    .pointer("/assistantMessageEvent/type")
                    .or_else(|| val.get("deltaType"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let delta = val
                    .pointer("/assistantMessageEvent/delta")
                    .or_else(|| val.get("delta"))
                    .and_then(Value::as_str);
                if delta_type == "thinking_delta" {
                    delta
                        .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                        .unwrap_or_default()
                } else if delta_type == "toolcall_end" {
                    let call = val.pointer("/assistantMessageEvent/toolCall");
                    if let Some(call) = call {
                        let call_id = call
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let name = call
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Tool")
                            .to_owned();
                        let input = call.get("arguments").cloned().unwrap_or(Value::Null);
                        if call_id.is_empty() || !self.started_tool_call_ids.insert(call_id.clone())
                        {
                            Vec::new()
                        } else {
                            vec![AgentEvent::ToolCallStarted {
                                call_id,
                                name,
                                input_json: input.to_string(),
                            }]
                        }
                    } else {
                        Vec::new()
                    }
                } else {
                    delta
                        .map(|t| vec![AgentEvent::MessageDelta { text: t.to_owned() }])
                        .unwrap_or_default()
                }
            }
            "thinking_delta" | "thinking" => val
                .get("delta")
                .or_else(|| val.get("text"))
                .and_then(Value::as_str)
                .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                .unwrap_or_default(),
            "thinking_level_changed" => {
                if let Some(level) = val
                    .get("level")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.thinking_level = Some(level.to_owned());
                }
                Vec::new()
            }
            "tool_execution_start" | "tool_call" | "tool_call_start" => {
                let call_id = val
                    .get("toolCallId")
                    .or_else(|| val.get("tool_call_id"))
                    .or_else(|| val.get("callId"))
                    .or_else(|| val.get("id"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let name = val
                    .get("toolName")
                    .or_else(|| val.get("tool_name"))
                    .or_else(|| val.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Tool")
                    .to_owned();
                let input_json = val
                    .get("args")
                    .or_else(|| val.get("input"))
                    .or_else(|| val.get("arguments"))
                    .cloned()
                    .unwrap_or(Value::Null)
                    .to_string();
                if call_id.is_empty() || !self.started_tool_call_ids.insert(call_id.clone()) {
                    return Vec::new();
                }
                vec![AgentEvent::ToolCallStarted {
                    call_id,
                    name,
                    input_json,
                }]
            }
            "tool_execution_end" | "tool_call_end" | "tool_result" => {
                let call_id = val
                    .get("toolCallId")
                    .or_else(|| val.get("tool_call_id"))
                    .or_else(|| val.get("callId"))
                    .or_else(|| val.get("id"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let output_text = val
                    .get("result")
                    .or_else(|| val.get("output"))
                    .or_else(|| val.get("partialResult"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let is_error = val
                    .get("isError")
                    .or_else(|| val.get("is_error"))
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| val.get("error").is_some_and(|e| !e.is_null()));
                let inline_diff = val
                    .get("diff")
                    .or_else(|| val.pointer("/result/diff"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                vec![AgentEvent::ToolCallFinished {
                    call_id,
                    output_text,
                    is_error,
                    inline_diff,
                }]
            }
            "compaction_start" => vec![AgentEvent::ContextCompaction {
                phase: "started".to_owned(),
                detail: val.get("reason").and_then(Value::as_str).map(str::to_owned),
            }],
            "compaction_end" => {
                let aborted = val.get("aborted").and_then(Value::as_bool).unwrap_or(false);
                let detail = val
                    .get("errorMessage")
                    .or_else(|| val.pointer("/result/summary"))
                    .and_then(Value::as_str)
                    .map(|text| text.chars().take(160).collect::<String>());
                vec![AgentEvent::ContextCompaction {
                    phase: if aborted { "aborted" } else { "completed" }.to_owned(),
                    detail,
                }]
            }
            "extension_ui_request" => self.parse_extension_ui_request(&val),
            "approval_request" | "tool_approval_request" | "permission_request" => {
                let req_id = val
                    .get("id")
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let summary = val
                    .get("summary")
                    .or_else(|| val.get("message"))
                    .or_else(|| val.get("toolName"))
                    .and_then(Value::as_str)
                    .unwrap_or("Pi 请求确认")
                    .to_owned();
                vec![AgentEvent::ApprovalRequested {
                    external_request_id: req_id,
                    kind: ApprovalKind::Permission,
                    summary,
                    details_json: val.to_string(),
                    options: Vec::new(),
                }]
            }
            "message_end" => {
                let message = val.get("message").unwrap_or(&val);
                let is_assistant = message
                    .get("role")
                    .and_then(Value::as_str)
                    .is_some_and(|role| role.eq_ignore_ascii_case("assistant"));
                if is_assistant
                    && message
                        .get("stopReason")
                        .and_then(Value::as_str)
                        .is_some_and(|reason| reason.eq_ignore_ascii_case("error"))
                {
                    let reason = message
                        .get("errorMessage")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .unwrap_or("Pi 回合失败")
                        .to_owned();
                    self.turn_error = Some(reason);
                }
                Vec::new()
            }
            "error" | "extension_error" => {
                let reason = val
                    .get("error")
                    .or_else(|| val.get("message"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_else(|| trimmed.chars().take(256).collect());
                vec![AgentEvent::ProtocolWarning {
                    raw_snippet: trimmed.chars().take(256).collect(),
                    reason,
                }]
            }
            "agent_settled" => {
                self.started_tool_call_ids.clear();
                self.turn_aborted = val.get("aborted").and_then(Value::as_bool).unwrap_or(false);
                // 以 agent_settled 作为整轮真正结束：再请求一次会话统计以换算单轮 usage。
                match self.request_frame(
                    PiPendingRequest::GetStats,
                    json!({ "type": "get_session_stats" }),
                ) {
                    Ok(frame) => {
                        self.outgoing_frames.push(frame);
                        Vec::new()
                    }
                    Err(_) => {
                        let event = self.finish_turn_event(None);
                        vec![event]
                    }
                }
            }
            "agent_end" | "turn_end" => Vec::new(),
            _ => Vec::new(),
        }
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outgoing_frames)
    }

    fn spawn_env(&self) -> Vec<(String, String)> {
        self.spawn_env_pairs.borrow().clone()
    }
}
