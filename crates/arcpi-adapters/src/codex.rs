use std::collections::HashMap;

use arcpi_contract::{
    AgentAttachment, AgentCommand, AgentEvent, AgentKind, AgentModelInfo, AppError, AppErrorCode,
    AppResult, ApprovalDecision, ApprovalKind, ApprovalOption, PermissionMode, StreamingBehavior,
    TurnUsage,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

#[derive(Debug, Clone, Copy, Default)]
struct CodexTurnUsage {
    input: u64,
    output: u64,
    cached_input: u64,
    cache_write: u64,
    reasoning_output: u64,
}

/// Codex `app-server --stdio` JSON-RPC 2.0 编解码器（对齐 Kettu / Codex 0.166+ 协议）。
pub struct CodexAdapter {
    next_rpc_id: u64,
    active_thread_id: Option<String>,
    active_turn_id: Option<String>,
    pending_init_id: Option<u64>,
    pending_thread_request_id: Option<u64>,
    pending_model_list_id: Option<u64>,
    pending_model_list_cursor: Option<String>,
    pending_settings_update_id: Option<u64>,
    pending_user_messages: Vec<(String, Vec<AgentAttachment>)>,
    outgoing_frames: Vec<String>,
    start_cwd: Option<String>,
    start_model: Option<String>,
    start_resume_id: Option<String>,
    start_fork_session: bool,
    permission_mode: PermissionMode,
    current_model: Option<String>,
    effort: Option<String>,
    fast_mode: bool,
    models: Vec<AgentModelInfo>,
    service_tiers: HashMap<String, Vec<String>>,
    pending_approvals: HashMap<String, (String, Value)>,
    initialized: bool,
    turn_usage: Option<CodexTurnUsage>,
    last_usage_signature: Option<(u64, u64, u64, u64, u64, u64)>,
    model_context_window: Option<u64>,
    /// 最近一次 `error` 通知的文本，供 `turn/completed` 缺少原因时复用。
    last_error_reason: Option<String>,
    /// 启动握手（initialize + 线程绑定）是否完成。
    handshake_done: bool,
}

impl Default for CodexAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl CodexAdapter {
    pub fn new() -> Self {
        Self {
            next_rpc_id: 1,
            active_thread_id: None,
            active_turn_id: None,
            pending_init_id: None,
            pending_thread_request_id: None,
            pending_model_list_id: None,
            pending_model_list_cursor: None,
            pending_settings_update_id: None,
            pending_user_messages: Vec::new(),
            outgoing_frames: Vec::new(),
            start_cwd: None,
            start_model: None,
            start_resume_id: None,
            start_fork_session: false,
            permission_mode: PermissionMode::Manual,
            current_model: None,
            effort: None,
            fast_mode: false,
            models: Vec::new(),
            service_tiers: HashMap::new(),
            pending_approvals: HashMap::new(),
            initialized: false,
            turn_usage: None,
            last_usage_signature: None,
            model_context_window: None,
            last_error_reason: None,
            handshake_done: false,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        id
    }

    fn queue_frame(&mut self, frame: Value) {
        if let Ok(raw) = serde_json::to_string(&frame) {
            self.outgoing_frames.push(raw);
        }
    }

    fn approval_policy(mode: PermissionMode) -> &'static str {
        match mode {
            PermissionMode::FullAccess => "never",
            _ => "on-request",
        }
    }

    fn approvals_reviewer(mode: PermissionMode) -> &'static str {
        match mode {
            PermissionMode::Auto => "auto_review",
            _ => "user",
        }
    }

    fn sandbox_mode(mode: PermissionMode) -> &'static str {
        match mode {
            PermissionMode::ReadOnly => "read-only",
            PermissionMode::FullAccess => "danger-full-access",
            _ => "workspace-write",
        }
    }

    fn sandbox_policy(mode: PermissionMode) -> Value {
        match mode {
            PermissionMode::ReadOnly => json!({
                "type": "readOnly",
                "networkAccess": false
            }),
            PermissionMode::FullAccess => json!({ "type": "dangerFullAccess" }),
            _ => json!({
                "type": "workspaceWrite",
                "writableRoots": [],
                "networkAccess": false,
                "excludeTmpdirEnvVar": false,
                "excludeSlashTmp": false
            }),
        }
    }

    fn collaboration_mode() -> &'static str {
        "default"
    }

    fn model_tiers(&self, model: &str) -> Option<&Vec<String>> {
        self.service_tiers.get(model).or_else(|| {
            self.models
                .iter()
                .find(|info| {
                    info.value.eq_ignore_ascii_case(model)
                        || info
                            .resolved_model
                            .as_deref()
                            .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
                })
                .and_then(|info| self.service_tiers.get(&info.value))
        })
    }

    fn service_tier_param(&self) -> Option<String> {
        let tiers = self.model_tiers(self.current_model.as_deref()?)?;
        if tiers.is_empty() {
            return None;
        }
        if !self.fast_mode {
            return Some("default".to_owned());
        }
        let pick = tiers
            .iter()
            .find(|tier| {
                let lower = tier.to_ascii_lowercase();
                lower.contains("fast") || lower.contains("priority")
            })
            .or_else(|| tiers.first())
            .cloned();
        Some(pick.unwrap_or_else(|| "default".to_owned()))
    }

    fn collaboration_param(&self) -> Option<Value> {
        let model = self.current_model.as_deref()?.trim();
        if model.is_empty() {
            return None;
        }
        Some(json!({
            "mode": Self::collaboration_mode(),
            "settings": {
                "model": model,
                "reasoning_effort": self.effort,
                "developer_instructions": null
            }
        }))
    }

    fn settings_update_params(&self, thread_id: &str) -> Value {
        let mut params = json!({
            "threadId": thread_id,
            "summary": "auto",
            "approvalPolicy": Self::approval_policy(self.permission_mode),
            "approvalsReviewer": Self::approvals_reviewer(self.permission_mode),
            "sandboxPolicy": Self::sandbox_policy(self.permission_mode),
        });
        if let Some(model) = self
            .current_model
            .as_deref()
            .filter(|m| !m.trim().is_empty())
        {
            params["model"] = Value::String(model.to_owned());
        }
        if let Some(effort) = self.effort.as_deref().filter(|e| !e.trim().is_empty()) {
            params["effort"] = Value::String(effort.to_owned());
        }
        if let Some(tier) = self.service_tier_param() {
            params["serviceTier"] = Value::String(tier);
        }
        if let Some(collab) = self.collaboration_param() {
            params["collaborationMode"] = collab;
        }
        params
    }

    fn turn_input(&self, text: &str, attachments: &[AgentAttachment]) -> Value {
        let wsl_distro = self
            .start_cwd
            .as_deref()
            .and_then(arcpi_contract::wsl_target_for_path)
            .map(|(distro, _)| distro);
        let mut input = vec![json!({ "type": "text", "text": text })];
        for attachment in attachments {
            let path = attachment.path.trim();
            if attachment.is_image && !path.is_empty() {
                let mapped = wsl_distro
                    .as_deref()
                    .and_then(|distro| arcpi_contract::map_windows_path_to_wsl(path, distro))
                    .unwrap_or_else(|| path.to_owned());
                input.push(json!({ "type": "localImage", "path": mapped }));
            }
        }
        Value::Array(input)
    }

    fn turn_start_frame(&mut self, text: &str, attachments: &[AgentAttachment]) -> Option<Value> {
        let thread_id = self.active_thread_id.clone()?;
        let id = self.alloc_id();
        let mut params = self.settings_update_params(&thread_id);
        params["input"] = self.turn_input(text, attachments);
        Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "turn/start",
            "params": params,
        }))
    }

    fn flush_pending_messages(&mut self) {
        if self.active_thread_id.is_none() {
            return;
        }
        let messages = std::mem::take(&mut self.pending_user_messages);
        for (text, attachments) in messages {
            if let Some(frame) = self.turn_start_frame(&text, &attachments) {
                self.queue_frame(frame);
            }
        }
    }

    fn bind_thread(&mut self, thread_id: String, response: &Value) -> Vec<AgentEvent> {
        self.active_thread_id = Some(thread_id.clone());
        self.pending_thread_request_id = None;
        self.handshake_done = true;
        let model = response
            .get("model")
            .and_then(Value::as_str)
            .or_else(|| response.pointer("/thread/model").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let Some(model) = model {
            self.current_model = Some(model.to_owned());
        }
        if let Some(effort) = response
            .get("reasoningEffort")
            .and_then(Value::as_str)
            .or_else(|| {
                response
                    .pointer("/thread/reasoningEffort")
                    .and_then(Value::as_str)
            })
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            self.effort = Some(effort.to_owned());
        }
        self.flush_pending_messages();
        vec![
            AgentEvent::SessionStarted {
                external_session_id: thread_id,
                model: self.current_model.clone(),
            },
            self.session_config_event(),
        ]
    }

    fn session_config_event(&self) -> AgentEvent {
        AgentEvent::SessionConfig {
            models: self.models.clone(),
            current_model: self.current_model.clone(),
            permission_mode: Some(self.permission_mode),
            fast_mode_state: Some(if self.fast_mode { "on" } else { "off" }.to_owned()),
            claude_code_version: None,
            commands: Vec::new(),
        }
    }

    fn parse_model_info(value: &Value) -> Option<(AgentModelInfo, Vec<String>)> {
        let id = value
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())?;
        if value.get("hidden").and_then(Value::as_bool) == Some(true) {
            return None;
        }
        let slug = value
            .get("model")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case(id))
            .map(str::to_owned);
        let display_name = value
            .get("displayName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id)
            .to_owned();
        let description = value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let effort_levels: Vec<String> = value
            .get("supportedReasoningEfforts")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        item.get("reasoningEffort")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let mut tiers: Vec<String> = Vec::new();
        if let Some(service_tiers) = value.get("serviceTiers").and_then(Value::as_array) {
            for tier in service_tiers {
                if let Some(tier_id) = tier
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    let lower = tier_id.to_ascii_lowercase();
                    if matches!(lower.as_str(), "default" | "standard" | "off" | "normal") {
                        continue;
                    }
                    if !tiers
                        .iter()
                        .any(|existing| existing.eq_ignore_ascii_case(tier_id))
                    {
                        tiers.push(tier_id.to_owned());
                    }
                }
            }
        }
        if tiers.is_empty() {
            if let Some(additional) = value.get("additionalSpeedTiers").and_then(Value::as_array) {
                for tier in additional {
                    if let Some(tier_id) = tier.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                        let lower = tier_id.to_ascii_lowercase();
                        if matches!(lower.as_str(), "default" | "standard" | "off" | "normal") {
                            continue;
                        }
                        if !tiers
                            .iter()
                            .any(|existing| existing.eq_ignore_ascii_case(tier_id))
                        {
                            tiers.push(tier_id.to_owned());
                        }
                    }
                }
            }
        }
        let supports_fast = !tiers.is_empty();
        let info = AgentModelInfo {
            value: id.to_owned(),
            resolved_model: slug,
            display_name,
            description,
            supports_effort: !effort_levels.is_empty(),
            supported_effort_levels: effort_levels,
            supports_fast_mode: supports_fast,
            supports_auto_mode: false,
        };
        Some((info, tiers))
    }

    fn adjusted_effort_for_model(&self, model: &str, current: Option<&str>) -> Option<String> {
        let info = self.models.iter().find(|info| {
            info.value.eq_ignore_ascii_case(model)
                || info
                    .resolved_model
                    .as_deref()
                    .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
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

    fn queue_model_list_page(&mut self) {
        let id = self.alloc_id();
        self.pending_model_list_id = Some(id);
        let cursor = self.pending_model_list_cursor.clone();
        self.queue_frame(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "model/list",
            "params": { "cursor": cursor, "limit": null }
        }));
    }

    fn queue_thread_request(&mut self) {
        let Some(cwd) = self.start_cwd.clone() else {
            return;
        };
        let id = self.alloc_id();
        self.pending_thread_request_id = Some(id);
        let frame = if let Some(resume_id) = self.start_resume_id.clone() {
            let mut params = json!({
                "threadId": resume_id,
                "approvalPolicy": Self::approval_policy(self.permission_mode),
                "approvalsReviewer": Self::approvals_reviewer(self.permission_mode),
                "sandbox": Self::sandbox_mode(self.permission_mode),
            });
            if let Some(model) = self.start_model.clone() {
                params["model"] = Value::String(model);
            }
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": if self.start_fork_session { "thread/fork" } else { "thread/resume" },
                "params": params,
            })
        } else {
            let mut params = json!({
                "cwd": cwd,
                "approvalPolicy": Self::approval_policy(self.permission_mode),
                "approvalsReviewer": Self::approvals_reviewer(self.permission_mode),
                "sandbox": Self::sandbox_mode(self.permission_mode),
                "config": {},
                "ephemeral": false,
                "experimentalRawEvents": false,
            });
            if let Some(model) = self.start_model.clone() {
                params["model"] = Value::String(model);
            }
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "thread/start",
                "params": params,
            })
        };
        self.queue_frame(frame);
    }

    fn queue_settings_update(&mut self) -> Option<Value> {
        let thread_id = self.active_thread_id.clone()?;
        let id = self.alloc_id();
        self.pending_settings_update_id = Some(id);
        Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": "thread/settings/update",
            "params": self.settings_update_params(&thread_id),
        }))
    }

    fn parse_approval_request(
        &mut self,
        method: &str,
        val: &Value,
        params: &Value,
    ) -> Vec<AgentEvent> {
        let req_id = val
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        if req_id.is_empty() {
            return Vec::new();
        }
        let kind = if method.contains("file") || method.contains("Patch") {
            ApprovalKind::FileChange
        } else if method.contains("permissions") {
            ApprovalKind::Permission
        } else if method.contains("requestUserInput") {
            ApprovalKind::UserInput
        } else {
            ApprovalKind::CommandExec
        };
        let summary = params
            .get("command")
            .or_else(|| params.get("reason"))
            .and_then(Value::as_str)
            .map(|s| format!("Codex 审批：{s}"))
            .unwrap_or_else(|| format!("Codex 审批：{method}"));
        self.pending_approvals
            .insert(req_id.clone(), (method.to_owned(), params.clone()));
        vec![AgentEvent::ApprovalRequested {
            external_request_id: req_id,
            kind,
            summary,
            details_json: params.to_string(),
            options: vec![
                ApprovalOption {
                    decision: ApprovalDecision::AllowOnce,
                    label: "允许一次".to_owned(),
                },
                ApprovalOption {
                    decision: ApprovalDecision::AllowAlways,
                    label: "本会话允许".to_owned(),
                },
                ApprovalOption {
                    decision: ApprovalDecision::Deny,
                    label: "拒绝".to_owned(),
                },
            ],
        }]
    }
}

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
                    .map(|u| TurnUsage {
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

fn parse_request_user_input_answers(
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

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;

    fn start_cmd() -> AgentCommand {
        AgentCommand::StartSession {
            session_id: SessionId::from_raw("s1"),
            cwd: std::path::PathBuf::from("."),
            executable: "codex".to_owned(),
            model: None,
            permission_mode: PermissionMode::Manual,
            extra_args: Vec::new(),
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: false,
        }
    }

    fn complete_handshake(adapter: &mut CodexAdapter) -> Vec<String> {
        let init = adapter.encode_command(&start_cmd()).expect("start frames");
        assert_eq!(init.len(), 1);
        let init_req: Value = serde_json::from_str(&init[0]).expect("init json");
        assert_eq!(init_req["method"], json!("initialize"));
        let init_id = init_req["id"].as_u64().expect("init id");
        let _ = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{init_id},"result":{{"userAgent":"ArcPi/0.180.0"}}}}"#
        ));
        adapter.take_pending_frames()
    }

    #[test]
    fn codex_handshake_sends_initialized_model_list_and_thread_start() {
        let mut adapter = CodexAdapter::new();
        let frames = complete_handshake(&mut adapter);
        assert!(!frames.is_empty());
        let parsed: Vec<Value> = frames
            .iter()
            .map(|frame| serde_json::from_str(frame).expect("frame json"))
            .collect();
        assert_eq!(parsed[0]["method"], json!("initialized"));
        assert!(parsed
            .iter()
            .any(|frame| frame["method"] == json!("model/list")));
        let thread = parsed
            .iter()
            .find(|frame| frame["method"] == json!("thread/start"))
            .expect("thread/start frame");
        assert_eq!(thread["params"]["approvalPolicy"], json!("on-request"));
        assert_eq!(thread["params"]["approvalsReviewer"], json!("user"));
        assert_eq!(thread["params"]["sandbox"], json!("workspace-write"));
    }

    #[test]
    fn codex_handshake_complete_after_thread_bound() {
        let mut adapter = CodexAdapter::new();
        let frames = complete_handshake(&mut adapter);
        assert!(!adapter.handshake_complete());
        let parsed: Vec<Value> = frames
            .iter()
            .map(|frame| serde_json::from_str(frame).expect("frame json"))
            .collect();
        let req_id = parsed
            .iter()
            .find(|frame| frame["method"] == json!("thread/start"))
            .and_then(|frame| frame["id"].as_u64())
            .expect("thread/start id");
        let events = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{req_id},"result":{{"thread":{{"id":"thr-hand"}}}}}}"#
        ));
        assert!(events.iter().any(|event| matches!(
            event,
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-hand"
        )));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn codex_thread_error_reports_startup_failure() {
        let mut adapter = CodexAdapter::new();
        let frames = complete_handshake(&mut adapter);
        let parsed: Vec<Value> = frames
            .iter()
            .map(|frame| serde_json::from_str(frame).expect("frame json"))
            .collect();
        let req_id = parsed
            .iter()
            .find(|frame| frame["method"] == json!("thread/start"))
            .and_then(|frame| frame["id"].as_u64())
            .expect("thread/start id");
        let events = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{req_id},"error":{{"message":"thread locked"}}}}"#
        ));
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ProcessExited { stderr_summary: Some(reason), .. }]
                if reason.contains("启动 Codex 会话失败") && reason.contains("thread locked")
        ));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn codex_model_list_populates_catalog_and_turn_uses_settings() {
        let mut adapter = CodexAdapter::new();
        let frames = complete_handshake(&mut adapter);
        let model_list_id = frames
            .iter()
            .map(|f| serde_json::from_str::<Value>(f).expect("json"))
            .find(|f| f["method"] == json!("model/list"))
            .and_then(|f| f["id"].as_u64())
            .expect("model list id");
        let events = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{model_list_id},"result":{{"data":[{{"id":"gpt-6-luna","model":"gpt-6-luna","displayName":"GPT-6-Luna","description":"Fast","supportedReasoningEfforts":[{{"reasoningEffort":"low"}},{{"reasoningEffort":"medium"}},{{"reasoningEffort":"high"}}],"defaultReasoningEffort":"medium","serviceTiers":[{{"id":"fast","name":"Fast"}}],"additionalSpeedTiers":[],"isDefault":true}}],"nextCursor":null}}}}"#
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig { models, .. }
                if models.len() == 1
                    && models[0].value == "gpt-6-luna"
                    && models[0].supported_effort_levels == vec!["low", "medium", "high"]
                    && models[0].supports_fast_mode
        ));

        let frames = frames
            .iter()
            .map(|f| serde_json::from_str::<Value>(f).expect("json"))
            .collect::<Vec<_>>();
        let thread_id = frames
            .iter()
            .find(|f| f["method"] == json!("thread/start"))
            .and_then(|f| f["id"].as_u64())
            .expect("thread id");
        let events = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{thread_id},"result":{{"thread":{{"id":"thr-settings","model":"gpt-6-luna"}},"model":"gpt-6-luna","reasoningEffort":"medium","approvalPolicy":"on-request","sandbox":{{"type":"workspaceWrite"}}}}}}"#
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-settings"
        ));
        let queued = adapter
            .encode_command(&AgentCommand::SendUserMessage {
                session_id: SessionId::from_raw("s1"),
                client_msg_id: "c1".to_owned(),
                text: "hello".to_owned(),
                streaming_behavior: None,
                attachments: Vec::new(),
            })
            .expect("turn start");
        let turn: Value = serde_json::from_str(&queued[0]).expect("turn json");
        assert_eq!(turn["method"], json!("turn/start"));
        assert_eq!(turn["params"]["model"], json!("gpt-6-luna"));
        assert_eq!(turn["params"]["effort"], json!("medium"));
        assert_eq!(
            turn["params"]["sandboxPolicy"]["type"],
            json!("workspaceWrite")
        );
        assert_eq!(
            turn["params"]["collaborationMode"]["mode"],
            json!("default")
        );
    }

    #[test]
    fn codex_settings_commands_update_thread_settings_and_emit_config() {
        let mut adapter = CodexAdapter::new();
        let _ = complete_handshake(&mut adapter);
        // Bind thread via notification
        let _ = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"thread/started","params":{"thread":{"id":"thr-1","model":"gpt-6-luna"}}}"#,
        );
        let frames = adapter
            .encode_command(&AgentCommand::SetPermissionMode {
                session_id: SessionId::from_raw("s1"),
                mode: PermissionMode::FullAccess,
            })
            .expect("permission update");
        let update: Value = serde_json::from_str(&frames[0]).expect("update json");
        assert_eq!(update["method"], json!("thread/settings/update"));
        assert_eq!(update["params"]["approvalPolicy"], json!("never"));
        assert_eq!(
            update["params"]["sandboxPolicy"]["type"],
            json!("dangerFullAccess")
        );
        let id = update["id"].as_u64().expect("id");
        let events = adapter.parse_line(&format!(r#"{{"jsonrpc":"2.0","id":{id},"result":{{}}}}"#));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig {
                permission_mode: Some(PermissionMode::FullAccess),
                ..
            }
        ));

        let frames = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("gpt-6-luna".to_owned()),
            })
            .expect("set model");
        let update: Value = serde_json::from_str(&frames[0]).expect("update json");
        assert_eq!(update["params"]["model"], json!("gpt-6-luna"));
    }

    #[test]
    fn codex_approval_permissions_returns_permissions_and_scope() {
        let mut adapter = CodexAdapter::new();
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":21,"method":"item/permissions/requestApproval","params":{"permissions":{"fileSystem":{"write":["/tmp/x"]}}}}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, kind: ApprovalKind::Permission, .. }
                if external_request_id == "21"
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "21".to_owned(),
                decision: ApprovalDecision::AllowAlways,
                feedback: None,
            })
            .expect("encode permissions response");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["result"]["scope"], json!("session"));
        assert!(parsed["result"]["permissions"].is_object());
    }

    #[test]
    fn codex_jsonrpc_fixture_parses_delta_reasoning_and_approval() {
        let mut adapter = CodexAdapter::new();
        let fixture = [
            r#"{"jsonrpc":"2.0","method":"thread/started","params":{"thread":{"id":"thr-1"}}}"#,
            r#"{"jsonrpc":"2.0","method":"item/reasoning/textDelta","params":{"delta":"thinking..."}}"#,
            r#"{"jsonrpc":"2.0","method":"item/agentMessage/delta","params":{"delta":"done!"}}"#,
            r#"{"jsonrpc":"2.0","id":7,"method":"item/commandExecution/requestApproval","params":{"command":"cargo test"}}"#,
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{}}"#,
        ];
        let mut events = Vec::new();
        for line in fixture {
            events.extend(adapter.parse_line(line));
        }
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-1"
        ));
        assert!(matches!(&events[1], AgentEvent::SessionConfig { .. }));
        assert!(matches!(&events[2], AgentEvent::ThinkingDelta { text } if text == "thinking..."));
        assert!(matches!(&events[3], AgentEvent::MessageDelta { text } if text == "done!"));
        assert!(matches!(
            &events[4],
            AgentEvent::ApprovalRequested { external_request_id, kind: ApprovalKind::CommandExec, .. } if external_request_id == "7"
        ));
        assert!(matches!(&events[5], AgentEvent::TurnCompleted { .. }));
    }

    #[test]
    fn codex_failed_turn_reports_turn_failed_with_reason() {
        let mut adapter = CodexAdapter::new();
        let _ = complete_handshake(&mut adapter);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"t1","status":"failed","error":{"message":"rate limited","codexErrorInfo":null}}}}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::TurnFailed { reason }] if reason == "rate limited"
        ));
    }

    #[test]
    fn codex_failed_turn_reuses_last_error_notification_reason() {
        let mut adapter = CodexAdapter::new();
        let _ = complete_handshake(&mut adapter);
        let warning = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"error","params":{"message":"provider overloaded"}}"#,
        );
        assert!(matches!(
            &warning[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason == "provider overloaded"
        ));
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"t1","status":"failed"}}}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::TurnFailed { reason }] if reason == "provider overloaded"
        ));
    }

    #[test]
    fn codex_interrupted_turn_still_completes_normally() {
        let mut adapter = CodexAdapter::new();
        let _ = complete_handshake(&mut adapter);
        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"t1","status":"interrupted"}}}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::TurnCompleted { .. }]
        ));
    }

    #[test]
    fn codex_wsl_turn_input_maps_local_image_path_to_posix() {
        let mut adapter = CodexAdapter::new();
        adapter.start_cwd = Some(r"\\wsl.localhost\Ubuntu-24.04\home\dev\repo".to_owned());
        let attachments = vec![AgentAttachment {
            path: r"C:\Users\dev\AppData\Local\ArcPi\paste-1.png".to_owned(),
            is_image: true,
        }];
        let input = adapter.turn_input("看图", &attachments);
        assert_eq!(input[1]["type"], json!("localImage"));
        assert_eq!(
            input[1]["path"],
            json!("/mnt/c/Users/dev/AppData/Local/ArcPi/paste-1.png")
        );
    }

    #[test]
    fn codex_queues_prompt_until_thread_started_then_flushes_turn() {
        let mut adapter = CodexAdapter::new();
        let _ = complete_handshake(&mut adapter);
        let queued = adapter
            .encode_command(&AgentCommand::SendUserMessage {
                session_id: SessionId::from_raw("s1"),
                client_msg_id: "c1".to_owned(),
                text: "hello codex".to_owned(),
                streaming_behavior: None,
                attachments: Vec::new(),
            })
            .expect("queue prompt");
        assert!(queued.is_empty(), "prompt must wait for thread id");

        let events = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"thread/started","params":{"thread":{"id":"thr-9"}}}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-9"
        ));
        let frames = adapter.take_pending_frames();
        let turn_frame = frames
            .iter()
            .map(|f| serde_json::from_str::<Value>(f).expect("frame"))
            .find(|f| f["method"] == json!("turn/start"))
            .expect("turn frame");
        assert_eq!(turn_frame["params"]["threadId"], json!("thr-9"));
        assert_eq!(
            turn_frame["params"]["input"][0]["text"],
            json!("hello codex")
        );
    }

    #[test]
    fn codex_response_binds_thread_and_parses_tool_items() {
        let mut adapter = CodexAdapter::new();
        let frames = complete_handshake(&mut adapter);
        let parsed_frames: Vec<Value> = frames
            .iter()
            .map(|f| serde_json::from_str(f).expect("frame"))
            .collect();
        let req_id = parsed_frames
            .iter()
            .find(|f| f["method"] == json!("thread/start"))
            .and_then(|f| f["id"].as_u64())
            .expect("id");
        let events = adapter.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{req_id},"result":{{"thread":{{"id":"thr-resp"}}}}}}"#
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-resp"
        ));

        let started = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"item/started","params":{"item":{"id":"call-1","type":"commandExecution","command":"cargo test"}}}"#,
        );
        assert!(matches!(
            &started[0],
            AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "call-1" && name == "Bash"
        ));
        let finished = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"item/completed","params":{"item":{"id":"call-1","type":"commandExecution","aggregatedOutput":"ok","status":"completed"}}}"#,
        );
        assert!(matches!(
            &finished[0],
            AgentEvent::ToolCallFinished { call_id, output_text, is_error, .. }
                if call_id == "call-1" && output_text == "ok" && !is_error
        ));
    }

    #[test]
    fn codex_approval_response_matches_request_id() {
        let mut adapter = CodexAdapter::new();
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "7".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: None,
            })
            .expect("encode approval");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["id"], json!(7));
        assert_eq!(parsed["result"]["decision"], json!("accept"));
    }

    #[test]
    fn codex_request_user_input_answers_each_question_independently() {
        let mut adapter = CodexAdapter::new();
        let request = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":41,"method":"item/tool/requestUserInput","params":{"itemId":"i1","threadId":"t1","turnId":"turn-1","questions":[{"id":"q1","header":"布局","question":"布局？","options":[{"label":"单栏","description":"简单"},{"label":"分屏","description":"并排"}]},{"id":"q2","header":"审批","question":"审批模式？","options":[{"label":"手动","description":"逐次确认"},{"label":"自动","description":"自动批准"}]}]}}"#,
        );
        assert!(matches!(
            &request[0],
            AgentEvent::ApprovalRequested { external_request_id, .. } if external_request_id == "41"
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "41".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some(r#"{"布局？":"分屏","审批模式？":"自动"}"#.to_owned()),
            })
            .expect("encode answers");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["id"], json!(41));
        assert_eq!(
            parsed["result"]["answers"]["q1"]["answers"],
            json!(["分屏"])
        );
        assert_eq!(
            parsed["result"]["answers"]["q2"]["answers"],
            json!(["自动"])
        );
    }

    #[test]
    fn codex_request_user_input_single_free_text_and_multi_plain_text_guarded() {
        let mut adapter = CodexAdapter::new();
        let _ = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":42,"method":"item/tool/requestUserInput","params":{"itemId":"i2","threadId":"t1","turnId":"turn-1","questions":[{"id":"q1","header":"分支","question":"分支名？","options":null}]}}"#,
        );
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "42".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some("feature-x".to_owned()),
            })
            .expect("encode free text answer");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(
            parsed["result"]["answers"]["q1"]["answers"],
            json!(["feature-x"])
        );

        let questions = vec![
            json!({"id":"q1","header":"布局","question":"布局？","options":[{"label":"单栏"},{"label":"分屏"}]}),
            json!({"id":"q2","header":"审批","question":"审批模式？","options":[{"label":"手动"},{"label":"自动"}]}),
        ];
        let answers = parse_request_user_input_answers(&questions, "分屏");
        assert_eq!(answers["q1"]["answers"], json!(["分屏"]));
        assert!(!answers.contains_key("q2"));
    }

    #[test]
    fn codex_token_usage_accumulates_per_turn_and_dedupes_repeats() {
        let mut adapter = CodexAdapter::new();
        adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"turn-1"}}}"#,
        );
        let usage_line = r#"{"jsonrpc":"2.0","method":"thread/tokenUsage/updated","params":{"threadId":"thr","turnId":"turn-1","tokenUsage":{"last":{"inputTokens":100,"cachedInputTokens":20,"cacheWriteInputTokens":5,"outputTokens":30,"reasoningOutputTokens":10,"totalTokens":135},"total":{"inputTokens":300,"cachedInputTokens":60,"cacheWriteInputTokens":5,"outputTokens":90,"reasoningOutputTokens":30,"totalTokens":395},"modelContextWindow":200000}}}"#;
        adapter.parse_line(usage_line);
        adapter.parse_line(usage_line);
        let completed = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"turn-1","status":"completed"}}}"#,
        );
        assert!(matches!(
            &completed[0],
            AgentEvent::TurnCompleted { usage: Some(usage) }
                if usage.input_tokens == Some(75)
                    && usage.output_tokens == Some(30)
                    && usage.cache_read_tokens == Some(20)
                    && usage.cache_creation_tokens == Some(5)
                    && usage.context_window == Some(200000)
        ));
    }
}
