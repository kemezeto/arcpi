//! 通用 ACP `ProtocolCodec` 实现与 JSON-RPC 2.0 解析（从 `acp.rs` 拆出）。

use arcpi_contract::{
    AgentCommand, AgentCommandInfo, AgentEvent, AgentKind, AgentModelInfo, AppError, AppErrorCode,
    AppResult, ApprovalDecision, ApprovalKind, PermissionMode, TurnUsage,
};
use serde_json::{json, Value};

use crate::attachments::read_image_attachment;
use crate::common::{extract_inline_diff, parse_json_line, protocol_warning};
use crate::ProtocolCodec;

use super::{AcpAdapter, AcpPermissionOption, PendingPermission, PendingPrompt};

const DANGEROUS_FLAGS: &[&str] = &[
    "--dangerously-skip-permissions",
    "--dangerously-bypass-approvals-and-sandbox",
    "--yolo",
    "--allow-all",
];

impl ProtocolCodec for AcpAdapter {
    fn kind(&self) -> AgentKind {
        self.kind
    }

    fn handshake_complete(&self) -> bool {
        self.handshake_done
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        self.outgoing_frames.drain(..).collect()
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
                "AcpAdapter 仅接受 StartSession 构建启动参数",
            ));
        };

        let mut cleaned_extra = Vec::new();
        for arg in extra_args {
            let trimmed = arg.trim();
            if trimmed.is_empty() {
                continue;
            }
            if DANGEROUS_FLAGS
                .iter()
                .any(|flag| trimmed == *flag || trimmed.starts_with(&format!("{flag}=")))
            {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    format!("禁止传入绕过审批或沙盒的参数: {trimmed}"),
                ));
            }
            cleaned_extra.push(trimmed.to_owned());
        }

        let defaults = self.kind.default_acp_args();
        let has_default_prefix = !defaults.is_empty()
            && cleaned_extra.len() >= defaults.len()
            && defaults
                .iter()
                .zip(cleaned_extra.iter())
                .all(|(expected, actual)| actual == expected);

        let mut args = Vec::new();
        if !has_default_prefix {
            for arg in defaults {
                args.push((*arg).to_owned());
            }
        }
        args.extend(cleaned_extra);

        let exec = if executable.trim().is_empty() {
            self.kind.default_executable().to_owned()
        } else {
            executable.clone()
        };
        Ok((exec, args))
    }

    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>> {
        match cmd {
            AgentCommand::StartSession {
                cwd,
                model,
                permission_mode,
                resume_external_id,
                effort,
                ..
            } => {
                self.reset_session_state();
                self.start_cwd = Some(cwd.to_string_lossy().into_owned());
                self.start_resume_id = resume_external_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned);
                self.start_model = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                self.current_model = self.start_model.clone();
                self.permission_mode = *permission_mode;
                self.effort = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);

                let init_id = self.alloc_id();
                self.pending_init_id = Some(init_id);
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": init_id,
                    "method": "initialize",
                    "params": {
                        "protocolVersion": 1,
                        "clientInfo": {
                            "name": "ArcPi",
                            "title": "ArcPi",
                            "version": "0.1.0"
                        },
                        "clientCapabilities": {
                            "fs": {
                                "readTextFile": false,
                                "writeTextFile": false
                            },
                            "terminal": false
                        }
                    }
                });
                Ok(vec![encode_json(&frame)?])
            }
            AgentCommand::SendUserMessage {
                text, attachments, ..
            } => {
                let prompt = PendingPrompt {
                    text: text.clone(),
                    attachments: attachments.clone(),
                };
                if !self.handshake_done || self.active_session_id.is_none() {
                    self.pending_prompts.push_back(prompt);
                    return Ok(Vec::new());
                }
                let frame = self.build_prompt_frame(&prompt)?;
                Ok(vec![frame])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                ..
            } => {
                let Some(pending) = self.pending_approvals.remove(external_request_id) else {
                    return Ok(Vec::new());
                };
                let outcome = match (*decision, Self::pick_option_id(&pending.options, *decision)) {
                    (ApprovalDecision::Cancelled, _) | (_, None) => {
                        json!({ "outcome": "cancelled" })
                    }
                    (_, Some(option_id)) => {
                        json!({ "outcome": "selected", "optionId": option_id })
                    }
                };
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": pending.rpc_id,
                    "result": { "outcome": outcome }
                });
                Ok(vec![encode_json(&frame)?])
            }
            AgentCommand::InterruptTurn { .. } => {
                let Some(session_id) = self.active_session_id.clone() else {
                    return Ok(Vec::new());
                };
                let frame = json!({
                    "jsonrpc": "2.0",
                    "method": "session/cancel",
                    "params": { "sessionId": session_id }
                });
                Ok(vec![encode_json(&frame)?])
            }
            AgentCommand::SetModel { model, .. } => {
                let next_model = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                self.current_model = next_model.clone();
                let Some(model_id) = next_model else {
                    return Ok(Vec::new());
                };
                self.encode_set_model(&model_id)
            }
            AgentCommand::SetPermissionMode { mode, .. } => {
                self.permission_mode = *mode;
                self.encode_set_permission_mode(*mode)
            }
            AgentCommand::SetEffort { effort, .. } => {
                let next_effort = effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                    .map(str::to_owned);
                self.effort = next_effort.clone();
                self.encode_set_effort(next_effort.as_deref())
            }
            AgentCommand::StopSession { .. } => {
                self.active_session_id = None;
                self.pending_approvals.clear();
                self.pending_prompts.clear();
                Ok(Vec::new())
            }
            AgentCommand::StopSubagent { .. }
            | AgentCommand::SetFastMode { .. }
            | AgentCommand::SetUltracode { .. } => Ok(Vec::new()),
        }
    }

    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let value = match parse_json_line(line) {
            Ok(v) => v,
            Err(warn) => return vec![*warn],
        };

        // 服务端通知或请求（携带 method 字段）。
        if let Some(method) = value.get("method").and_then(Value::as_str) {
            return self.handle_incoming_method(method, &value, line);
        }

        // JSON-RPC 响应（匹配 id）。
        let Some(id) = value.get("id").and_then(Value::as_u64) else {
            return Vec::new();
        };
        if let Some(err) = value.get("error") {
            return self.handle_rpc_error(id, err);
        }
        let result = value.get("result").unwrap_or(&Value::Null);
        self.handle_rpc_result(id, result)
    }
}

impl AcpAdapter {
    fn build_prompt_frame(&mut self, prompt: &PendingPrompt) -> AppResult<String> {
        let session_id = self.active_session_id.clone().ok_or_else(|| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                "ACP 会话尚未建立，无法发送消息",
            )
        })?;
        let mut blocks = Vec::new();
        for attachment in &prompt.attachments {
            if let Some((mime_type, data)) = read_image_attachment(attachment) {
                blocks.push(json!({
                    "type": "image",
                    "mimeType": mime_type,
                    "data": data
                }));
            }
        }
        let mut text = prompt.text.clone();
        let non_image_paths: Vec<&str> = prompt
            .attachments
            .iter()
            .filter(|a| !a.is_image && !a.path.trim().is_empty())
            .map(|a| a.path.trim())
            .collect();
        if !non_image_paths.is_empty() {
            if !text.is_empty() {
                text.push_str("\n\n");
            }
            text.push_str("附加文件：\n");
            for path in non_image_paths {
                text.push_str("- ");
                text.push_str(path);
                text.push('\n');
            }
        }
        blocks.push(json!({ "type": "text", "text": text }));

        let rpc_id = self.alloc_id();
        self.pending_prompt_id = Some(rpc_id);
        let frame = json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "method": "session/prompt",
            "params": {
                "sessionId": session_id,
                "prompt": blocks
            }
        });
        encode_json(&frame)
    }

    fn encode_set_model(&mut self, model_id: &str) -> AppResult<Vec<String>> {
        let Some(session_id) = self.active_session_id.clone() else {
            return Ok(Vec::new());
        };
        let rpc_id = self.alloc_id();
        self.pending_config_ids.insert(rpc_id, "model".to_owned());
        let frame = if let Some(option_id) = self.model_option_id.clone() {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_config_option",
                "params": {
                    "sessionId": session_id,
                    "configId": option_id,
                    "value": model_id
                }
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_model",
                "params": {
                    "sessionId": session_id,
                    "modelId": model_id
                }
            })
        };
        Ok(vec![encode_json(&frame)?])
    }

    fn encode_set_effort(&mut self, effort: Option<&str>) -> AppResult<Vec<String>> {
        let (Some(session_id), Some(option_id), Some(value)) = (
            self.active_session_id.clone(),
            self.effort_option_id.clone(),
            effort,
        ) else {
            return Ok(Vec::new());
        };
        let rpc_id = self.alloc_id();
        self.pending_config_ids.insert(rpc_id, "effort".to_owned());
        let frame = json!({
            "jsonrpc": "2.0",
            "id": rpc_id,
            "method": "session/set_config_option",
            "params": {
                "sessionId": session_id,
                "configId": option_id,
                "value": value
            }
        });
        Ok(vec![encode_json(&frame)?])
    }

    fn encode_set_permission_mode(&mut self, mode: PermissionMode) -> AppResult<Vec<String>> {
        let Some(session_id) = self.active_session_id.clone() else {
            return Ok(Vec::new());
        };
        let key = mode.as_str();
        let Some(mode_id) = self.mode_values.get(key).cloned() else {
            return Ok(Vec::new());
        };
        let rpc_id = self.alloc_id();
        self.pending_config_ids.insert(rpc_id, "mode".to_owned());
        let frame = if let Some(option_id) = self.mode_option_id.clone() {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_config_option",
                "params": {
                    "sessionId": session_id,
                    "configId": option_id,
                    "value": mode_id
                }
            })
        } else {
            json!({
                "jsonrpc": "2.0",
                "id": rpc_id,
                "method": "session/set_mode",
                "params": {
                    "sessionId": session_id,
                    "modeId": mode_id
                }
            })
        };
        Ok(vec![encode_json(&frame)?])
    }

    fn handle_rpc_error(&mut self, id: u64, err: &Value) -> Vec<AgentEvent> {
        let message = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("ACP 请求失败");
        let code = err.get("code").and_then(Value::as_i64);
        let formatted = match code {
            Some(c) => format!("{message} (code {c})"),
            None => message.to_owned(),
        };
        if self.pending_init_id == Some(id) {
            self.pending_init_id = None;
            self.handshake_done = true;
            self.pending_prompts.clear();
            return vec![AgentEvent::ProcessExited {
                exit_code: None,
                stderr_summary: Some(format!("ACP 初始化失败: {formatted}")),
            }];
        }
        if self.pending_session_id == Some(id) {
            self.pending_session_id = None;
            self.handshake_done = true;
            self.pending_prompts.clear();
            return vec![AgentEvent::ProcessExited {
                exit_code: None,
                stderr_summary: Some(format!("ACP 会话创建失败: {formatted}")),
            }];
        }
        if self.pending_prompt_id == Some(id) {
            self.pending_prompt_id = None;
            return vec![AgentEvent::TurnFailed { reason: formatted }];
        }
        if let Some(kind) = self.pending_config_ids.remove(&id) {
            return vec![protocol_warning(
                &err.to_string(),
                format!("ACP 更新 {kind} 失败: {formatted}"),
            )];
        }
        Vec::new()
    }

    fn handle_rpc_result(&mut self, id: u64, result: &Value) -> Vec<AgentEvent> {
        if self.pending_init_id == Some(id) {
            self.pending_init_id = None;
            self.initialized = true;
            let cwd = self.start_cwd.clone().unwrap_or_else(|| ".".to_owned());
            let req_id = self.alloc_id();
            self.pending_session_id = Some(req_id);
            let frame = if let Some(resume_id) = self.start_resume_id.clone() {
                json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "method": "session/load",
                    "params": {
                        "sessionId": resume_id,
                        "cwd": cwd,
                        "mcpServers": []
                    }
                })
            } else {
                json!({
                    "jsonrpc": "2.0",
                    "id": req_id,
                    "method": "session/new",
                    "params": {
                        "cwd": cwd,
                        "mcpServers": []
                    }
                })
            };
            if let Ok(encoded) = encode_json(&frame) {
                self.outgoing_frames.push_back(encoded);
            }
            return Vec::new();
        }

        if self.pending_session_id == Some(id) {
            self.pending_session_id = None;
            let ext_id = result
                .get("sessionId")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .or_else(|| self.start_resume_id.clone())
                .unwrap_or_else(|| format!("acp-{}", self.kind.as_str()));
            self.active_session_id = Some(ext_id.clone());
            self.handshake_done = true;

            self.ingest_session_metadata(result);
            let mut events = vec![AgentEvent::SessionStarted {
                external_session_id: ext_id,
                model: self.current_model.clone(),
            }];
            if !self.models.is_empty() || self.current_model.is_some() || !self.commands.is_empty()
            {
                events.push(self.snapshot_config_event());
            }

            if let Some(desired_model) = self.start_model.clone() {
                let matches_current = self
                    .current_model
                    .as_deref()
                    .is_some_and(|cur| cur.eq_ignore_ascii_case(&desired_model));
                if !matches_current {
                    if let Ok(frames) = self.encode_set_model(&desired_model) {
                        for frame in frames {
                            self.outgoing_frames.push_back(frame);
                        }
                    }
                }
            }
            if let Some(desired_effort) = self.effort.clone() {
                if let Ok(frames) = self.encode_set_effort(Some(&desired_effort)) {
                    for frame in frames {
                        self.outgoing_frames.push_back(frame);
                    }
                }
            }
            if self.permission_mode != PermissionMode::Manual {
                if let Ok(frames) = self.encode_set_permission_mode(self.permission_mode) {
                    for frame in frames {
                        self.outgoing_frames.push_back(frame);
                    }
                }
            }

            while let Some(prompt) = self.pending_prompts.pop_front() {
                if let Ok(frame) = self.build_prompt_frame(&prompt) {
                    self.outgoing_frames.push_back(frame);
                }
            }
            return events;
        }

        if self.pending_prompt_id == Some(id) {
            self.pending_prompt_id = None;
            let usage = parse_usage(result.get("usage"));
            return vec![AgentEvent::TurnCompleted { usage }];
        }

        let _ = self.pending_config_ids.remove(&id);
        Vec::new()
    }

    fn handle_incoming_method(
        &mut self,
        method: &str,
        value: &Value,
        raw: &str,
    ) -> Vec<AgentEvent> {
        let params = value.get("params").unwrap_or(&Value::Null);
        match method {
            "session/update" => self.handle_session_update(params),
            "session/request_permission" => self.handle_permission_request(value, params, raw),
            _ => {
                // 对未实现的服务端请求（含 id）立即返回 -32601，防止子进程阻塞。
                if let Some(rpc_id) = value.get("id").cloned() {
                    let reply = json!({
                        "jsonrpc": "2.0",
                        "id": rpc_id,
                        "error": {
                            "code": -32601,
                            "message": format!("ArcPi 尚未实现 ACP 客户端方法: {method}")
                        }
                    });
                    if let Ok(encoded) = encode_json(&reply) {
                        self.outgoing_frames.push_back(encoded);
                    }
                }
                Vec::new()
            }
        }
    }

    fn handle_session_update(&mut self, params: &Value) -> Vec<AgentEvent> {
        let update = params.get("update").unwrap_or(params);
        let kind = update
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .unwrap_or("");
        match kind {
            "agent_message_chunk" => extract_chunk_text(update)
                .map(|text| vec![AgentEvent::MessageDelta { text }])
                .unwrap_or_default(),
            "agent_thought_chunk" => extract_chunk_text(update)
                .map(|text| vec![AgentEvent::ThinkingDelta { text }])
                .unwrap_or_default(),
            "tool_call" => {
                let call_id = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .unwrap_or("acp-tool")
                    .to_owned();
                let name = update
                    .get("title")
                    .or_else(|| update.get("kind"))
                    .and_then(Value::as_str)
                    .unwrap_or("tool")
                    .to_owned();
                let raw_input = update.get("rawInput").cloned().unwrap_or_else(|| json!({}));
                self.tool_names.insert(call_id.clone(), name.clone());
                self.tool_inputs.insert(call_id.clone(), raw_input.clone());
                vec![AgentEvent::ToolCallStarted {
                    call_id,
                    name,
                    input_json: raw_input.to_string(),
                }]
            }
            "tool_call_update" => {
                let call_id = update
                    .get("toolCallId")
                    .and_then(Value::as_str)
                    .unwrap_or("acp-tool")
                    .to_owned();
                if let Some(title) = update.get("title").and_then(Value::as_str) {
                    self.tool_names.insert(call_id.clone(), title.to_owned());
                }
                if let Some(raw_input) = update.get("rawInput") {
                    self.tool_inputs.insert(call_id.clone(), raw_input.clone());
                }
                let status = update
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_ascii_lowercase();
                if status == "completed" || status == "failed" {
                    let output_text = extract_tool_output(update);
                    let input_val = self.tool_inputs.remove(&call_id).unwrap_or(Value::Null);
                    let inline_diff =
                        extract_tool_diff(update).or_else(|| extract_inline_diff(&input_val));
                    vec![AgentEvent::ToolCallFinished {
                        call_id,
                        output_text,
                        is_error: status == "failed",
                        inline_diff,
                    }]
                } else {
                    Vec::new()
                }
            }
            "available_commands_update" => {
                if let Some(list) = update.get("availableCommands").and_then(Value::as_array) {
                    self.commands = list
                        .iter()
                        .filter_map(|item| {
                            let name = item.get("name").and_then(Value::as_str)?.trim();
                            if name.is_empty() {
                                return None;
                            }
                            let description = item
                                .get("description")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_owned();
                            let argument_hint = item
                                .get("input")
                                .and_then(|input| input.get("hint"))
                                .and_then(Value::as_str)
                                .map(str::to_owned);
                            Some(AgentCommandInfo {
                                name: name.to_owned(),
                                description,
                                source: Some("acp".to_owned()),
                                argument_hint,
                            })
                        })
                        .collect();
                    vec![self.snapshot_config_event()]
                } else {
                    Vec::new()
                }
            }
            "config_option_update" => {
                if let Some(opts) = update.get("configOptions").and_then(Value::as_array) {
                    self.ingest_config_options(opts);
                    vec![self.snapshot_config_event()]
                } else {
                    Vec::new()
                }
            }
            "current_mode_update" => {
                if let Some(mode_id) = update.get("currentModeId").and_then(Value::as_str) {
                    if let Some(mapped) = map_acp_mode_id(mode_id) {
                        self.permission_mode = mapped;
                    }
                    vec![self.snapshot_config_event()]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        }
    }

    fn handle_permission_request(
        &mut self,
        value: &Value,
        params: &Value,
        raw: &str,
    ) -> Vec<AgentEvent> {
        let Some(rpc_id) = value.get("id").cloned() else {
            return vec![protocol_warning(raw, "ACP 权限请求缺少 id 字段")];
        };
        let req_key = format!("acp-perm-{rpc_id}");
        let options: Vec<AcpPermissionOption> = params
            .get("options")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let option_id = item.get("optionId").and_then(Value::as_str)?.to_owned();
                        let kind = item
                            .get("kind")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        Some(AcpPermissionOption {
                            option_id,
                            kind,
                            name,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();

        let ui_options = Self::map_permission_options(&options);
        self.pending_approvals
            .insert(req_key.clone(), PendingPermission { rpc_id, options });

        let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
        let summary = tool_call
            .get("title")
            .or_else(|| tool_call.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("请求执行操作")
            .to_owned();
        let kind = match tool_call
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "execute" => ApprovalKind::CommandExec,
            "edit" | "delete" | "move" => ApprovalKind::FileChange,
            _ => ApprovalKind::Permission,
        };
        let details_json = tool_call
            .get("rawInput")
            .map(Value::to_string)
            .unwrap_or_else(|| "{}".to_owned());

        vec![AgentEvent::ApprovalRequested {
            external_request_id: req_key,
            kind,
            summary,
            details_json,
            options: ui_options,
        }]
    }

    fn ingest_session_metadata(&mut self, result: &Value) {
        if let Some(models_obj) = result.get("models") {
            if let Some(cur) = models_obj.get("currentModelId").and_then(Value::as_str) {
                self.current_model = Some(cur.to_owned());
            }
            if let Some(arr) = models_obj.get("availableModels").and_then(Value::as_array) {
                let parsed: Vec<AgentModelInfo> = arr
                    .iter()
                    .filter_map(|item| {
                        let id = item.get("modelId").and_then(Value::as_str)?.trim();
                        if id.is_empty() {
                            return None;
                        }
                        let name = item
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(id)
                            .to_owned();
                        let description = item
                            .get("description")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        Some(AgentModelInfo {
                            value: id.to_owned(),
                            resolved_model: None,
                            display_name: name,
                            description,
                            supports_effort: false,
                            supported_effort_levels: Vec::new(),
                            supports_fast_mode: false,
                            supports_auto_mode: false,
                        })
                    })
                    .collect();
                if !parsed.is_empty() {
                    self.models = parsed;
                }
            }
        }

        if let Some(modes_obj) = result.get("modes") {
            if let Some(arr) = modes_obj.get("availableModes").and_then(Value::as_array) {
                for item in arr {
                    if let Some(mode_id) = item.get("id").and_then(Value::as_str) {
                        if let Some(mapped) = map_acp_mode_id(mode_id) {
                            self.mode_values
                                .insert(mapped.as_str().to_owned(), mode_id.to_owned());
                        }
                    }
                }
            }
            if let Some(cur) = modes_obj.get("currentModeId").and_then(Value::as_str) {
                if let Some(mapped) = map_acp_mode_id(cur) {
                    self.permission_mode = mapped;
                }
            }
        }

        if let Some(opts) = result.get("configOptions").and_then(Value::as_array) {
            self.ingest_config_options(opts);
        }
    }

    fn ingest_config_options(&mut self, options: &[Value]) {
        for opt in options {
            let Some(opt_id) = opt.get("id").and_then(Value::as_str) else {
                continue;
            };
            let category = opt
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_ascii_lowercase();
            let current = opt.get("currentValue").and_then(Value::as_str);
            let choices = flatten_config_choices(opt.get("options"));

            if category == "model" || opt_id.eq_ignore_ascii_case("model") {
                self.model_option_id = Some(opt_id.to_owned());
                if let Some(val) = current {
                    self.current_model = Some(val.to_owned());
                }
                if !choices.is_empty() {
                    self.models = choices
                        .into_iter()
                        .map(|(value, name, description)| AgentModelInfo {
                            value,
                            resolved_model: None,
                            display_name: name,
                            description,
                            supports_effort: self.effort_option_id.is_some(),
                            supported_effort_levels: Vec::new(),
                            supports_fast_mode: false,
                            supports_auto_mode: false,
                        })
                        .collect();
                }
            } else if category == "mode" || opt_id.eq_ignore_ascii_case("mode") {
                self.mode_option_id = Some(opt_id.to_owned());
                if let Some(val) = current.and_then(map_acp_mode_id) {
                    self.permission_mode = val;
                }
                for (val, _, _) in choices {
                    if let Some(mapped) = map_acp_mode_id(&val) {
                        self.mode_values.insert(mapped.as_str().to_owned(), val);
                    }
                }
            } else if category == "thought_level"
                || opt_id.eq_ignore_ascii_case("thought_level")
                || opt_id.eq_ignore_ascii_case("effort")
            {
                self.effort_option_id = Some(opt_id.to_owned());
                let levels: Vec<String> = choices.into_iter().map(|(v, _, _)| v).collect();
                if !levels.is_empty() {
                    for model in &mut self.models {
                        model.supports_effort = true;
                        model.supported_effort_levels = levels.clone();
                    }
                }
            }
        }
    }

    fn snapshot_config_event(&self) -> AgentEvent {
        AgentEvent::SessionConfig {
            models: self.models.clone(),
            current_model: self.current_model.clone(),
            permission_mode: Some(self.permission_mode),
            fast_mode_state: None,
            claude_code_version: None,
            commands: self.commands.clone(),
        }
    }
}

fn encode_json(value: &Value) -> AppResult<String> {
    serde_json::to_string(value)
        .map_err(|err| AppError::new(AppErrorCode::AdapterProtocolError, err.to_string()))
}

fn extract_chunk_text(update: &Value) -> Option<String> {
    let content = update.get("content")?;
    if let Some(text) = content.get("text").and_then(Value::as_str) {
        return (!text.is_empty()).then(|| text.to_owned());
    }
    None
}

fn extract_tool_output(update: &Value) -> String {
    let mut parts = Vec::new();
    if let Some(items) = update.get("content").and_then(Value::as_array) {
        for item in items {
            if let Some(text) = item
                .get("content")
                .and_then(|inner| inner.get("text"))
                .and_then(Value::as_str)
            {
                parts.push(text.to_owned());
            } else if let Some(text) = item.get("text").and_then(Value::as_str) {
                parts.push(text.to_owned());
            }
        }
    }
    if !parts.is_empty() {
        return parts.join("\n");
    }
    update
        .get("rawOutput")
        .map(|val| match val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        })
        .unwrap_or_default()
}

fn extract_tool_diff(update: &Value) -> Option<String> {
    let items = update.get("content")?.as_array()?;
    let mut diffs = Vec::new();
    for item in items {
        if item.get("type").and_then(Value::as_str) != Some("diff") {
            continue;
        }
        let path = item.get("path").and_then(Value::as_str).unwrap_or("");
        let old = item.get("oldText").and_then(Value::as_str).unwrap_or("");
        let new = item.get("newText").and_then(Value::as_str).unwrap_or("");
        let mut block = String::new();
        if !path.is_empty() {
            block.push_str(&format!("--- {path}\n+++ {path}\n"));
        }
        for line in old.lines() {
            block.push_str(&format!("- {line}\n"));
        }
        for line in new.lines() {
            block.push_str(&format!("+ {line}\n"));
        }
        if !block.trim().is_empty() {
            diffs.push(block.trim_end().to_owned());
        }
    }
    (!diffs.is_empty()).then(|| diffs.join("\n\n"))
}

fn flatten_config_choices(raw: Option<&Value>) -> Vec<(String, String, String)> {
    let Some(items) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in items {
        if let Some(nested) = item.get("options").and_then(Value::as_array) {
            for sub in nested {
                if let Some(entry) = parse_choice_item(sub) {
                    out.push(entry);
                }
            }
        } else if let Some(entry) = parse_choice_item(item) {
            out.push(entry);
        }
    }
    out
}

fn parse_choice_item(item: &Value) -> Option<(String, String, String)> {
    let value = item.get("value").and_then(Value::as_str)?.trim();
    if value.is_empty() {
        return None;
    }
    let name = item
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or(value)
        .to_owned();
    let description = item
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Some((value.to_owned(), name, description))
}

fn map_acp_mode_id(mode_id: &str) -> Option<PermissionMode> {
    let lower = mode_id.trim().to_ascii_lowercase();
    match lower.as_str() {
        "default" | "ask" | "manual" | "plan" => Some(PermissionMode::Manual),
        "accept_edits" | "acceptedits" | "auto_edit" | "autoedit" => {
            Some(PermissionMode::AcceptEdits)
        }
        "read_only" | "readonly" => Some(PermissionMode::ReadOnly),
        "auto" => Some(PermissionMode::Auto),
        "full_access" | "fullaccess" | "yolo" | "bypass" => Some(PermissionMode::FullAccess),
        _ => None,
    }
}

fn parse_usage(raw: Option<&Value>) -> Option<TurnUsage> {
    let obj = raw?.as_object()?;
    let input_tokens = obj
        .get("inputTokens")
        .or_else(|| obj.get("input_tokens"))
        .and_then(Value::as_u64);
    let output_tokens = obj
        .get("outputTokens")
        .or_else(|| obj.get("output_tokens"))
        .and_then(Value::as_u64);
    let cache_read_tokens = obj
        .get("cacheReadTokens")
        .or_else(|| obj.get("cache_read_tokens"))
        .and_then(Value::as_u64);
    let cache_creation_tokens = obj
        .get("cacheWriteTokens")
        .or_else(|| obj.get("cache_creation_tokens"))
        .and_then(Value::as_u64);
    if input_tokens.is_none() && output_tokens.is_none() {
        return None;
    }
    Some(TurnUsage {
        input_tokens,
        output_tokens,
        cache_read_tokens,
        cache_creation_tokens,
        ..TurnUsage::default()
    })
}
