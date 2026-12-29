mod codec;

use std::collections::HashMap;

use arcpi_contract::{
    AgentAttachment, AgentEvent, AgentModelInfo, ApprovalDecision, ApprovalKind, ApprovalOption,
    PermissionMode,
};
use serde_json::{json, Value};

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct CodexTurnUsage {
    pub(super) input: u64,
    pub(super) output: u64,
    pub(super) cached_input: u64,
    pub(super) cache_write: u64,
    pub(super) reasoning_output: u64,
    pub(super) last_input: u64,
    pub(super) last_cached_input: u64,
    pub(super) last_cache_write: u64,
}

/// Codex `app-server --stdio` JSON-RPC 2.0 编解码器（对齐 Kettu / Codex 0.166+ 协议）。
pub struct CodexAdapter {
    next_rpc_id: u64,
    pub(super) active_thread_id: Option<String>,
    pub(super) active_turn_id: Option<String>,
    pub(super) pending_init_id: Option<u64>,
    pub(super) pending_thread_request_id: Option<u64>,
    pub(super) pending_model_list_id: Option<u64>,
    pub(super) pending_model_list_cursor: Option<String>,
    pub(super) pending_settings_update_id: Option<u64>,
    pub(super) pending_user_messages: Vec<(String, Vec<AgentAttachment>)>,
    pub(super) outgoing_frames: Vec<String>,
    pub(super) start_cwd: Option<String>,
    pub(super) start_model: Option<String>,
    pub(super) start_resume_id: Option<String>,
    pub(super) start_fork_session: bool,
    pub(super) permission_mode: PermissionMode,
    pub(super) current_model: Option<String>,
    pub(super) effort: Option<String>,
    pub(super) fast_mode: bool,
    pub(super) models: Vec<AgentModelInfo>,
    pub(super) service_tiers: HashMap<String, Vec<String>>,
    pub(super) pending_approvals: HashMap<String, (String, Value)>,
    pub(super) initialized: bool,
    pub(super) turn_usage: Option<CodexTurnUsage>,
    pub(super) last_usage_signature: Option<(u64, u64, u64, u64, u64, u64)>,
    pub(super) model_context_window: Option<u64>,
    /// 最近一次 `error` 通知的文本，供 `turn/completed` 缺少原因时复用。
    pub(super) last_error_reason: Option<String>,
    /// 启动握手（initialize + 线程绑定）是否完成。
    pub(super) handshake_done: bool,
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

    pub(super) fn alloc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        id
    }

    pub(super) fn queue_frame(&mut self, frame: Value) {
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

    pub(super) fn turn_start_frame(
        &mut self,
        text: &str,
        attachments: &[AgentAttachment],
    ) -> Option<Value> {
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

    pub(super) fn flush_pending_messages(&mut self) {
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

    pub(super) fn bind_thread(&mut self, thread_id: String, response: &Value) -> Vec<AgentEvent> {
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

    pub(super) fn session_config_event(&self) -> AgentEvent {
        AgentEvent::SessionConfig {
            models: self.models.clone(),
            current_model: self.current_model.clone(),
            permission_mode: Some(self.permission_mode),
            fast_mode_state: Some(if self.fast_mode { "on" } else { "off" }.to_owned()),
            claude_code_version: None,
            commands: Vec::new(),
        }
    }

    pub(super) fn parse_model_info(value: &Value) -> Option<(AgentModelInfo, Vec<String>)> {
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

    pub(super) fn adjusted_effort_for_model(
        &self,
        model: &str,
        current: Option<&str>,
    ) -> Option<String> {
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

    pub(super) fn queue_model_list_page(&mut self) {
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

    pub(super) fn queue_thread_request(&mut self) {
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

    pub(super) fn queue_settings_update(&mut self) -> Option<Value> {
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

    pub(super) fn parse_approval_request(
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

#[cfg(test)]
mod tests {
    use super::codec::parse_request_user_input_answers;
    use super::*;
    use crate::ProtocolCodec;
    use arcpi_contract::{AgentCommand, ApprovalDecision, SessionId};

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
                    && usage.context_snapshot.is_some_and(|c| {
                        c.input_tokens == 75
                            && c.cache_read_tokens == 20
                            && c.cache_creation_tokens == 5
                    })
        ));
    }

    #[test]
    fn codex_context_snapshot_tracks_last_request_not_multi_step_sum() {
        let mut adapter = CodexAdapter::new();
        adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/started","params":{"turn":{"id":"turn-multi"}}}"#,
        );
        for step in 1..=5u64 {
            let line = format!(
                r#"{{"jsonrpc":"2.0","method":"thread/tokenUsage/updated","params":{{"threadId":"thr","turnId":"turn-multi","tokenUsage":{{"last":{{"inputTokens":60000,"cachedInputTokens":45000,"cacheWriteInputTokens":5000,"outputTokens":100,"reasoningOutputTokens":0,"totalTokens":60100}},"total":{{"inputTokens":{},"cachedInputTokens":{},"cacheWriteInputTokens":{},"outputTokens":{},"reasoningOutputTokens":0,"totalTokens":{}}},"modelContextWindow":258000}}}}}}"#,
                step * 60_000,
                step * 45_000,
                step * 5_000,
                step * 100,
                step * 60_100
            );
            adapter.parse_line(&line);
        }
        let completed = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"turn/completed","params":{"turn":{"id":"turn-multi","status":"completed"}}}"#,
        );
        assert!(matches!(
            &completed[0],
            AgentEvent::TurnCompleted { usage: Some(usage) }
                if usage.input_tokens == Some(50_000)
                    && usage.cache_read_tokens == Some(225_000)
                    && usage.cache_creation_tokens == Some(25_000)
                    && usage.context_window == Some(258_000)
                    && usage.context_snapshot.is_some_and(|c| c.total_input() == 60_000)
        ));
    }
}
