mod codec;

use std::collections::{BTreeMap, HashMap};

use arcpi_contract::{
    AgentCommandInfo, AgentEvent, AgentModelInfo, AppError, AppErrorCode, AppResult,
    ContextUsageSnapshot, ModelUsageSnapshot, PermissionMode,
};
use serde_json::{json, Value};

use crate::common::protocol_warning;

#[derive(Debug, Clone)]
pub(super) enum ClaudePendingRequest {
    Initialize,
    SetModel,
    SetPermissionMode,
    ApplyFlags,
    Interrupt,
    StopSubagent,
}

/// Claude Code `stream-json` 双向协议编解码器。
#[derive(Debug, Clone, Default)]
pub struct ClaudeAdapter {
    pub(super) tool_diffs: HashMap<String, Option<String>>,
    pub(super) saw_stream_text_delta: bool,
    pub(super) session_model: Option<String>,
    /// 等待宿主审批的工具名与原始 input（用于 `AskUserQuestion` 回传 `updatedInput.answers`）。
    pub(super) pending_permission_inputs: HashMap<String, (String, Value)>,
    /// 控制通道待响应请求（唯一 request_id -> 类型）。
    next_request_id: u64,
    pub(super) pending_requests: HashMap<String, ClaudePendingRequest>,
    /// `initialize` / `list_models` 返回的实时模型目录。
    pub(super) models: Vec<AgentModelInfo>,
    pub(super) commands: Vec<AgentCommandInfo>,
    pub(super) current_model: Option<String>,
    pub(super) permission_mode: Option<PermissionMode>,
    pub(super) fast_mode_state: Option<String>,
    pub(super) claude_code_version: Option<String>,
    /// 上一次 `result.modelUsage` 累计快照，用于计算单轮增量。
    pub(super) session_totals: Option<BTreeMap<String, ModelUsageSnapshot>>,
    /// `--resume` 前从本地 `.jsonl` `cost-state` 读取的基线快照（防止重开后 Token 双倍计数）。
    pub(super) inherited_totals: Option<BTreeMap<String, ModelUsageSnapshot>>,
    /// 当前回合最近一次 `assistant` 事件的单请求上下文占用（避免多工具回合误用 `result.usage` 累计值）。
    pub(super) last_request_context: Option<ContextUsageSnapshot>,
    /// 启动握手（initialize 控制请求）是否已收到响应。
    pub(super) handshake_complete: bool,
}

impl ClaudeAdapter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_inherited_totals(mut self, totals: BTreeMap<String, ModelUsageSnapshot>) -> Self {
        if !totals.is_empty() {
            self.inherited_totals = Some(totals);
        }
        self
    }

    pub(super) fn permission_mode_arg(mode: PermissionMode) -> &'static str {
        match mode {
            PermissionMode::Manual => "manual",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::ReadOnly => "plan",
            PermissionMode::Auto => "auto",
            PermissionMode::FullAccess => "bypassPermissions",
        }
    }

    pub(super) fn parse_permission_mode(raw: &str) -> Option<PermissionMode> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "manual" | "default" | "dontask" => Some(PermissionMode::Manual),
            "acceptedits" | "accept_edits" => Some(PermissionMode::AcceptEdits),
            "plan" | "read_only" => Some(PermissionMode::ReadOnly),
            "auto" => Some(PermissionMode::Auto),
            "bypasspermissions" | "full_access" => Some(PermissionMode::FullAccess),
            _ => None,
        }
    }

    fn parse_model_info(value: &Value) -> Option<AgentModelInfo> {
        let value_str = value.get("value").and_then(Value::as_str)?.trim();
        if value_str.is_empty() {
            return None;
        }
        let resolved_model = value
            .get("resolvedModel")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let display_name = value
            .get("displayName")
            .or_else(|| value.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(value_str)
            .to_owned();
        let description = value
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let supported_effort_levels: Vec<String> = value
            .get("supportedEffortLevels")
            .and_then(Value::as_array)
            .map(|levels| {
                levels
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        Some(AgentModelInfo {
            value: value_str.to_owned(),
            resolved_model,
            display_name,
            description,
            supports_effort: value
                .get("supportsEffort")
                .and_then(Value::as_bool)
                .unwrap_or(!supported_effort_levels.is_empty()),
            supported_effort_levels,
            supports_fast_mode: value
                .get("supportsFastMode")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            supports_auto_mode: value
                .get("supportsAutoMode")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        })
    }

    fn parse_models(payload: &Value) -> Vec<AgentModelInfo> {
        payload
            .get("models")
            .and_then(Value::as_array)
            .map(|models| models.iter().filter_map(Self::parse_model_info).collect())
            .unwrap_or_default()
    }

    fn parse_commands(payload: &Value) -> Vec<AgentCommandInfo> {
        payload
            .get("commands")
            .and_then(Value::as_array)
            .map(|commands| {
                commands
                    .iter()
                    .filter_map(|entry| {
                        let name = entry
                            .get("name")
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|name| !name.is_empty())?
                            .trim_start_matches('/')
                            .to_owned();
                        let description = entry
                            .get("description")
                            .or_else(|| entry.get("menuDescription"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .unwrap_or("")
                            .to_owned();
                        let source = entry
                            .get("source")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .or_else(|| {
                                entry
                                    .get("builtin")
                                    .and_then(Value::as_bool)
                                    .filter(|builtin| *builtin)
                                    .map(|_| "builtin".to_owned())
                            });
                        let argument_hint = entry
                            .get("argumentHint")
                            .or_else(|| entry.get("argument_hint"))
                            .and_then(Value::as_str)
                            .map(str::trim)
                            .filter(|hint| !hint.is_empty())
                            .map(str::to_owned);
                        Some(AgentCommandInfo {
                            name,
                            description,
                            source,
                            argument_hint,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn session_config_event(&self) -> AgentEvent {
        AgentEvent::SessionConfig {
            models: self.models.clone(),
            current_model: self.current_model.clone(),
            permission_mode: self.permission_mode,
            fast_mode_state: self.fast_mode_state.clone(),
            claude_code_version: self.claude_code_version.clone(),
            commands: self.commands.clone(),
        }
    }

    pub(super) fn next_request_id(&mut self, kind: ClaudePendingRequest) -> String {
        self.next_request_id = self.next_request_id.saturating_add(1);
        let prefix = match kind {
            ClaudePendingRequest::Initialize => "init",
            ClaudePendingRequest::SetModel => "model",
            ClaudePendingRequest::SetPermissionMode => "mode",
            ClaudePendingRequest::ApplyFlags => "flags",
            ClaudePendingRequest::Interrupt => "interrupt",
            ClaudePendingRequest::StopSubagent => "stop",
        };
        let id = format!("arcpi-{prefix}-{}", self.next_request_id);
        self.pending_requests.insert(id.clone(), kind);
        id
    }

    pub(super) fn control_request_frame(
        &mut self,
        kind: ClaudePendingRequest,
        request: Value,
    ) -> AppResult<String> {
        let request_id = self.next_request_id(kind);
        let frame = json!({
            "type": "control_request",
            "request_id": request_id,
            "request": request,
        });
        serde_json::to_string(&frame).map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("序列化 Claude 控制请求失败：{err}"),
            )
        })
    }

    pub(super) fn parse_control_response(&mut self, val: &Value, raw: &str) -> Vec<AgentEvent> {
        let Some(response) = val.get("response") else {
            return vec![protocol_warning(raw, "control_response 缺少 response")];
        };
        let request_id = response
            .get("request_id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let subtype = response
            .get("subtype")
            .and_then(Value::as_str)
            .unwrap_or("");
        let pending = if request_id.is_empty() {
            None
        } else {
            self.pending_requests.remove(&request_id)
        };
        if subtype != "success" {
            let is_initialize = matches!(&pending, Some(ClaudePendingRequest::Initialize));
            if is_initialize {
                self.handshake_complete = true;
            }
            let error_text = response
                .get("error")
                .or_else(|| response.get("message"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Claude 控制请求失败");
            if is_initialize {
                return vec![AgentEvent::ProcessExited {
                    exit_code: None,
                    stderr_summary: Some(format!("启动 Claude Code 会话失败：{error_text}")),
                }];
            }
            let reason = match pending {
                Some(ClaudePendingRequest::SetModel) => format!("切换模型失败：{error_text}"),
                Some(ClaudePendingRequest::SetPermissionMode) => {
                    format!("切换权限模式失败：{error_text}")
                }
                Some(ClaudePendingRequest::ApplyFlags) => {
                    format!("更新会话选项失败：{error_text}")
                }
                Some(ClaudePendingRequest::Initialize) => {
                    format!("初始化 Claude 会话失败：{error_text}")
                }
                Some(ClaudePendingRequest::StopSubagent) => {
                    format!("停止子任务失败：{error_text}")
                }
                _ => error_text.to_owned(),
            };
            return vec![AgentEvent::ProtocolWarning {
                reason,
                raw_snippet: raw.chars().take(256).collect(),
            }];
        }
        let payload = response.get("response").cloned().unwrap_or(Value::Null);
        match pending {
            Some(ClaudePendingRequest::Initialize) => {
                self.handshake_complete = true;
                let models = Self::parse_models(&payload);
                if !models.is_empty() {
                    self.models = models;
                }
                let commands = Self::parse_commands(&payload);
                if !commands.is_empty() {
                    self.commands = commands;
                }
                if let Some(mode) = payload
                    .get("current_permission_mode")
                    .and_then(Value::as_str)
                    .and_then(Self::parse_permission_mode)
                {
                    self.permission_mode = Some(mode);
                }
                if let Some(state) = payload.get("fast_mode_state").and_then(Value::as_str) {
                    self.fast_mode_state = Some(state.to_owned());
                }
                if let Some(version) = payload
                    .get("claude_code_version")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.claude_code_version = Some(version.to_owned());
                }
                if let Some(model) = payload
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.current_model = Some(model.to_owned());
                    self.session_model = Some(model.to_owned());
                }
                vec![self.session_config_event()]
            }
            Some(ClaudePendingRequest::SetModel) => {
                if let Some(model) = payload
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.current_model = Some(model.to_owned());
                    self.session_model = Some(model.to_owned());
                }
                vec![self.session_config_event()]
            }
            Some(ClaudePendingRequest::SetPermissionMode) => {
                if let Some(mode) = payload
                    .get("mode")
                    .and_then(Value::as_str)
                    .and_then(Self::parse_permission_mode)
                {
                    self.permission_mode = Some(mode);
                }
                vec![self.session_config_event()]
            }
            Some(ClaudePendingRequest::ApplyFlags) => vec![self.session_config_event()],
            _ => Vec::new(),
        }
    }

    pub(super) fn subagent_activity_summary(val: &Value) -> Option<String> {
        let content = val.pointer("/message/content").and_then(Value::as_array)?;
        for block in content {
            match block.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => {
                    if let Some(text) = block
                        .get("text")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                    {
                        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
                        let snippet: String = flat.chars().take(120).collect();
                        return Some(snippet);
                    }
                }
                "tool_use" => {
                    if let Some(name) = block
                        .get("name")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|name| !name.is_empty())
                    {
                        return Some(format!("调用工具 {name}"));
                    }
                }
                _ => {}
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ProtocolCodec;
    use arcpi_contract::{AgentCommand, ApprovalDecision, ApprovalKind, SessionId, TurnUsage};
    use std::path::PathBuf;

    #[test]
    fn claude_args_never_include_skip_permissions() {
        let adapter = ClaudeAdapter::new();
        let start = AgentCommand::StartSession {
            session_id: SessionId::from_raw("s1"),
            cwd: PathBuf::from("E:\\repo"),
            executable: "claude".to_owned(),
            model: Some("sonnet".to_owned()),
            permission_mode: PermissionMode::Manual,
            extra_args: vec![],
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: false,
        };
        let (exec, args) = adapter.build_spawn_args(&start).expect("build args");
        assert_eq!(exec, "claude");
        assert!(args.contains(&"--permission-mode".to_owned()));
        assert!(args.contains(&"manual".to_owned()));
        assert!(args.contains(&"--permission-prompts".to_owned()));
        assert!(args.contains(&"host".to_owned()));
        assert!(args.contains(&"--permission-prompt-tool".to_owned()));
        assert!(args.contains(&"stdio".to_owned()));
        assert!(args.contains(&"--setting-sources".to_owned()));
        assert!(args.contains(&"user,project,local".to_owned()));
        assert!(args.contains(&"--replay-user-messages".to_owned()));
        assert!(args.contains(&"--forward-subagent-text".to_owned()));
        assert!(!args.iter().any(|a| a.contains("skip-permissions")));
        assert!(args.contains(&"--model".to_owned()));
        assert!(args.contains(&"sonnet".to_owned()));

        let full_access = AgentCommand::StartSession {
            session_id: SessionId::from_raw("s1"),
            cwd: PathBuf::from("E:\\repo"),
            executable: "claude".to_owned(),
            model: Some("default".to_owned()),
            permission_mode: PermissionMode::FullAccess,
            extra_args: vec![],
            resume_external_id: None,
            fork_session: false,
            effort: Some("high".to_owned()),
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: true,
        };
        let (_, args) = adapter
            .build_spawn_args(&full_access)
            .expect("full access args");
        assert!(args.contains(&"bypassPermissions".to_owned()));
        assert!(args.contains(&"--allow-dangerously-skip-permissions".to_owned()));
        assert!(args.contains(&"--prompt-suggestions".to_owned()));
        assert!(args.contains(&"--effort".to_owned()));
        assert!(args.contains(&"high".to_owned()));
        assert!(!args.contains(&"--model".to_owned()));

        let bad = AgentCommand::StartSession {
            session_id: SessionId::from_raw("s1"),
            cwd: PathBuf::from("E:\\repo"),
            executable: "claude".to_owned(),
            model: None,
            permission_mode: PermissionMode::Manual,
            extra_args: vec!["--dangerously-skip-permissions".to_owned()],
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: false,
        };
        let err = adapter
            .build_spawn_args(&bad)
            .expect_err("must reject skip permissions");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }

    #[test]
    fn claude_start_session_emits_initialize_and_flag_settings() {
        let mut adapter = ClaudeAdapter::new();
        let frames = adapter
            .encode_command(&AgentCommand::StartSession {
                session_id: SessionId::from_raw("s1"),
                cwd: PathBuf::from("E:\\repo"),
                executable: "claude".to_owned(),
                model: None,
                permission_mode: PermissionMode::Manual,
                extra_args: vec![],
                resume_external_id: None,
                fork_session: false,
                effort: Some("medium".to_owned()),
                fast_mode: Some(true),
                ultracode: Some(false),
                prompt_suggestions: false,
            })
            .expect("encode start");
        assert_eq!(frames.len(), 2);
        let init: Value = serde_json::from_str(&frames[0]).expect("init json");
        assert_eq!(init["type"], "control_request");
        assert_eq!(init["request"]["subtype"], "initialize");
        let flags: Value = serde_json::from_str(&frames[1]).expect("flags json");
        assert_eq!(flags["request"]["subtype"], "apply_flag_settings");
        assert_eq!(flags["request"]["settings"]["effortLevel"], "medium");
        assert_eq!(flags["request"]["settings"]["fastMode"], true);
        assert_eq!(flags["request"]["settings"]["ultracode"], false);
        assert_ne!(init["request_id"], flags["request_id"]);
    }

    #[test]
    fn claude_handshake_complete_tracks_initialize_response() {
        let mut adapter = ClaudeAdapter::new();
        let frames = adapter
            .encode_command(&AgentCommand::StartSession {
                session_id: SessionId::from_raw("s1"),
                cwd: PathBuf::from("E:\\repo"),
                executable: "claude".to_owned(),
                model: None,
                permission_mode: PermissionMode::Manual,
                extra_args: vec![],
                resume_external_id: None,
                fork_session: false,
                effort: None,
                fast_mode: None,
                ultracode: None,
                prompt_suggestions: false,
            })
            .expect("encode start");
        assert!(!adapter.handshake_complete());
        let init: Value = serde_json::from_str(&frames[0]).expect("init json");
        let request_id = init["request_id"].as_str().expect("request id");
        let _ = adapter.parse_line(&format!(
            r#"{{"type":"control_response","response":{{"subtype":"success","request_id":"{request_id}","response":{{"model":"sonnet"}}}}}}"#
        ));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn claude_initialize_error_reports_startup_failure() {
        let mut adapter = ClaudeAdapter::new();
        let frames = adapter
            .encode_command(&AgentCommand::StartSession {
                session_id: SessionId::from_raw("s1"),
                cwd: PathBuf::from("E:\\repo"),
                executable: "claude".to_owned(),
                model: None,
                permission_mode: PermissionMode::Manual,
                extra_args: vec![],
                resume_external_id: None,
                fork_session: false,
                effort: None,
                fast_mode: None,
                ultracode: None,
                prompt_suggestions: false,
            })
            .expect("encode start");
        let init: Value = serde_json::from_str(&frames[0]).expect("init json");
        let request_id = init["request_id"].as_str().expect("request id");
        let events = adapter.parse_line(&format!(
            r#"{{"type":"control_response","response":{{"subtype":"error","request_id":"{request_id}","error":"bad init"}}}}"#
        ));
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ProcessExited { stderr_summary: Some(reason), .. }]
                if reason.contains("启动 Claude Code 会话失败") && reason.contains("bad init")
        ));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn claude_initialize_response_populates_models_and_config() {
        let mut adapter = ClaudeAdapter::new();
        let frames = adapter
            .encode_command(&AgentCommand::StartSession {
                session_id: SessionId::from_raw("s1"),
                cwd: PathBuf::from("E:\\repo"),
                executable: "claude".to_owned(),
                model: None,
                permission_mode: PermissionMode::Manual,
                extra_args: vec![],
                resume_external_id: None,
                fork_session: false,
                effort: None,
                fast_mode: None,
                ultracode: None,
                prompt_suggestions: false,
            })
            .expect("encode start");
        let init: Value = serde_json::from_str(&frames[0]).expect("init json");
        let request_id = init["request_id"].as_str().expect("request id");
        let line = serde_json::json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": request_id,
                "response": {
                    "models": [
                        {
                            "value": "default",
                            "resolvedModel": "claude-opus-5-5[1m]",
                            "displayName": "Default (recommended)",
                            "description": "Use the default model",
                            "supportsEffort": true,
                            "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"],
                            "supportsAutoMode": true
                        },
                        {
                            "value": "sonnet",
                            "resolvedModel": "claude-sonnet-5-5",
                            "displayName": "Sonnet 5.5",
                            "description": "Balanced",
                            "supportsEffort": true,
                            "supportedEffortLevels": ["low", "medium", "high"]
                        }
                    ],
                    "current_permission_mode": "manual",
                    "fast_mode_state": "off",
                    "claude_code_version": "2.1.332"
                }
            }
        })
        .to_string();
        let events = adapter.parse_line(&line);
        match &events[0] {
            AgentEvent::SessionConfig {
                models,
                permission_mode,
                fast_mode_state,
                claude_code_version,
                ..
            } => {
                assert_eq!(models.len(), 2);
                assert_eq!(models[0].value, "default");
                assert_eq!(
                    models[0].resolved_model.as_deref(),
                    Some("claude-opus-5-5[1m]")
                );
                assert_eq!(
                    models[0].supported_effort_levels,
                    vec!["low", "medium", "high", "xhigh", "max"]
                );
                assert!(models[0].supports_effort);
                assert_eq!(models[1].value, "sonnet");
                assert_eq!(*permission_mode, Some(PermissionMode::Manual));
                assert_eq!(fast_mode_state.as_deref(), Some("off"));
                assert_eq!(claude_code_version.as_deref(), Some("2.1.332"));
            }
            other => panic!("expected SessionConfig, got {other:?}"),
        }

        let frames = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("sonnet".to_owned()),
            })
            .expect("encode set_model");
        let set_model: Value = serde_json::from_str(&frames[0]).expect("set_model json");
        assert_eq!(set_model["request"]["subtype"], "set_model");
        assert_eq!(set_model["request"]["model"], "sonnet");
        let response = serde_json::json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": set_model["request_id"],
                "response": { "model": "claude-sonnet-5-5" }
            }
        })
        .to_string();
        let events = adapter.parse_line(&response);
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig { current_model: Some(model), models, .. }
                if model == "claude-sonnet-5-5" && models.len() == 2
        ));

        let frames = adapter
            .encode_command(&AgentCommand::SetPermissionMode {
                session_id: SessionId::from_raw("s1"),
                mode: PermissionMode::ReadOnly,
            })
            .expect("encode set_permission_mode");
        let set_mode: Value = serde_json::from_str(&frames[0]).expect("set_mode json");
        assert_eq!(set_mode["request"]["subtype"], "set_permission_mode");
        assert_eq!(set_mode["request"]["mode"], "plan");
        let response = serde_json::json!({
            "type": "control_response",
            "response": {
                "subtype": "success",
                "request_id": set_mode["request_id"],
                "response": { "mode": "plan" }
            }
        })
        .to_string();
        let events = adapter.parse_line(&response);
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig {
                permission_mode: Some(PermissionMode::ReadOnly),
                ..
            }
        ));
    }

    #[test]
    fn claude_status_permission_mode_and_control_error_are_handled() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"system","subtype":"status","status":null,"permissionMode":"plan","session_id":"s"}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig {
                permission_mode: Some(PermissionMode::ReadOnly),
                ..
            }
        ));

        let frames = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("missing".to_owned()),
            })
            .expect("encode set_model");
        let set_model: Value = serde_json::from_str(&frames[0]).expect("set_model json");
        let response = serde_json::json!({
            "type": "control_response",
            "response": {
                "subtype": "error",
                "request_id": set_model["request_id"],
                "error": "unknown model"
            }
        })
        .to_string();
        let events = adapter.parse_line(&response);
        assert!(matches!(
            &events[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason.contains("unknown model")
        ));
    }

    #[test]
    fn claude_stream_json_fixture_parses_deltas_tools_approval_and_result() {
        let mut adapter = ClaudeAdapter::new();
        let fixture = [
            r#"{"type":"system","subtype":"init","session_id":"ext-1","model":"claude-sonnet"}"#,
            r#"{"type":"stream_event","event":{"delta":{"type":"thinking_delta","thinking":"先分析"}}}"#,
            r#"{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"你好"}}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Edit","input":{"old_string":"let a = 1;","new_string":"let a = 2;"}}]}}"#,
            r#"{"type":"control_request","request_id":"req-9","request":{"subtype":"can_use_tool","tool_name":"Edit","input":{"file_path":"a.rs"}}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"t1","content":"ok","is_error":false}]}}"#,
            r#"{"type":"result","usage":{"input_tokens":10,"output_tokens":20}}"#,
        ];

        let mut events = Vec::new();
        for line in fixture {
            events.extend(adapter.parse_line(line));
        }
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "ext-1"
        ));
        assert!(matches!(&events[1], AgentEvent::ThinkingDelta { text } if text == "先分析"));
        assert!(matches!(&events[2], AgentEvent::MessageDelta { text } if text == "你好"));
        assert!(matches!(
            &events[3],
            AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "t1" && name == "Edit"
        ));
        assert!(matches!(
            &events[4],
            AgentEvent::ApprovalRequested { external_request_id, kind: ApprovalKind::FileChange, .. } if external_request_id == "req-9"
        ));
        assert!(matches!(
            &events[5],
            AgentEvent::ToolCallFinished { call_id, is_error: false, inline_diff: Some(diff), .. }
            if call_id == "t1" && diff.contains("- let a = 1;") && diff.contains("+ let a = 2;")
        ));
        assert!(matches!(
            &events[6],
            AgentEvent::TurnCompleted {
                usage: Some(TurnUsage {
                    input_tokens: Some(10),
                    output_tokens: Some(20),
                    ..
                })
            }
        ));
    }

    #[test]
    fn claude_approval_response_uses_stream_json_control_envelope() {
        let mut adapter = ClaudeAdapter::new();
        adapter.parse_line(
            r#"{"type":"control_request","request_id":"req-9","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"hello.txt","content":"你好"}}}"#,
        );
        let frames = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "req-9".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: None,
            })
            .expect("encode approval");
        assert_eq!(frames.len(), 1);
        let value: Value = serde_json::from_str(&frames[0]).expect("valid json");
        assert_eq!(value["type"], "control_response");
        assert_eq!(value["response"]["subtype"], "success");
        assert_eq!(value["response"]["request_id"], "req-9");
        assert_eq!(value["response"]["response"]["behavior"], "allow");
        assert_eq!(
            value["response"]["response"]["updatedInput"],
            json!({ "file_path": "hello.txt", "content": "你好" })
        );

        let deny = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "req-10".to_owned(),
                decision: ApprovalDecision::Deny,
                feedback: Some("不安全".to_owned()),
            })
            .expect("encode deny");
        let value: Value = serde_json::from_str(&deny[0]).expect("valid json");
        assert_eq!(value["response"]["response"]["behavior"], "deny");
        assert_eq!(value["response"]["response"]["message"], "不安全");
    }

    #[test]
    fn claude_control_cancel_request_emits_approval_cancelled() {
        let mut adapter = ClaudeAdapter::new();
        adapter.parse_line(
            r#"{"type":"control_request","request_id":"req-c1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"a.txt","content":"hi"}}}"#,
        );
        assert!(adapter.pending_permission_inputs.contains_key("req-c1"));
        let events =
            adapter.parse_line(r#"{"type":"control_cancel_request","request_id":"req-c1"}"#);
        assert!(!adapter.pending_permission_inputs.contains_key("req-c1"));
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ApprovalCancelled { external_request_id }] if external_request_id == "req-c1"
        ));
    }

    #[test]
    fn claude_ask_user_question_answers_are_returned_as_updated_input() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"control_request","request_id":"q-1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"header":"方案","question":"布局？","options":[{"label":"单栏"},{"label":"分屏"}]}]}}}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, .. } if external_request_id == "q-1"
        ));
        let frames = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "q-1".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some("分屏".to_owned()),
            })
            .expect("encode question answer");
        let value: Value = serde_json::from_str(&frames[0]).expect("valid json");
        assert_eq!(value["response"]["response"]["behavior"], "allow");
        assert_eq!(
            value["response"]["response"]["updatedInput"]["answers"]["布局？"],
            "分屏"
        );

        let _ = adapter.parse_line(
            r#"{"type":"control_request","request_id":"q-2","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"A？","options":[]},{"question":"B？","options":[]}]}}}"#,
        );
        let frames = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "q-2".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some(r#"{"A？":"x","B？":"y"}"#.to_owned()),
            })
            .expect("encode multi answers");
        let value: Value = serde_json::from_str(&frames[0]).expect("valid json");
        assert_eq!(
            value["response"]["response"]["updatedInput"]["answers"]["A？"],
            "x"
        );
        assert_eq!(
            value["response"]["response"]["updatedInput"]["answers"]["B？"],
            "y"
        );
    }

    #[test]
    fn claude_non_init_system_frames_do_not_emit_session_started() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter
            .parse_line(r#"{"type":"system","subtype":"hook_started","session_id":"ext-1"}"#);
        assert!(events.is_empty());
        let events =
            adapter.parse_line(r#"{"type":"system","subtype":"status","session_id":"ext-1"}"#);
        assert!(events.is_empty());
        let events = adapter.parse_line(
            r#"{"type":"system","subtype":"init","session_id":"ext-1","model":"sonnet"}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::SessionStarted { external_session_id, .. }] if external_session_id == "ext-1"
        ));
    }

    #[test]
    fn claude_malformed_jsonl_emits_truncated_warning_and_continues() {
        let mut adapter = ClaudeAdapter::new();
        let long_dirty = format!("not-json-{}", "x".repeat(400));
        let warn_events = adapter.parse_line(&long_dirty);
        assert_eq!(warn_events.len(), 1);
        match &warn_events[0] {
            AgentEvent::ProtocolWarning { raw_snippet, .. } => {
                assert!(raw_snippet.chars().count() <= 259);
                assert!(raw_snippet.ends_with("..."));
            }
            other => panic!("expected warning, got {other:?}"),
        }

        let valid = adapter.parse_line(
            r#"{"type":"stream_event","event":{"delta":{"type":"text_delta","text":"继续"}}}"#,
        );
        assert!(matches!(&valid[0], AgentEvent::MessageDelta { text } if text == "继续"));
    }

    #[test]
    fn claude_assistant_text_fallback_and_error_result_work() {
        let mut adapter = ClaudeAdapter::new();
        // 未收到 stream_event 时，从 assistant.message.content 提取正文兜底
        let evs = adapter.parse_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"直接回复"}]}}"#,
        );
        assert!(matches!(
            evs.as_slice(),
            [AgentEvent::MessageDelta { text }] if text == "直接回复"
        ));

        // result.is_error 转为 TurnFailed 并保留可读错误信息
        let err_evs =
            adapter.parse_line(r#"{"type":"result","is_error":true,"result":"Not logged in"}"#);
        assert_eq!(err_evs.len(), 1);
        assert!(matches!(
            &err_evs[0],
            AgentEvent::TurnFailed { reason } if reason == "Not logged in"
        ));
        let fallback = adapter.parse_line(r#"{"type":"result","is_error":true}"#);
        assert!(matches!(
            fallback.as_slice(),
            [AgentEvent::TurnFailed { reason }] if reason == "Claude 回合失败"
        ));
    }

    #[test]
    fn claude_result_extracts_cache_tokens_and_context_window() {
        let mut adapter = ClaudeAdapter::new();
        let _ = adapter.parse_line(
            r#"{"type":"system","subtype":"init","session_id":"ext-cw","model":"claude-sonnet-4-5"}"#,
        );
        let evs = adapter.parse_line(
            r#"{"type":"result","usage":{"input_tokens":1200,"output_tokens":320,"cache_read_input_tokens":48000,"cache_creation_input_tokens":800},"modelUsage":{"claude-sonnet-4-5":{"contextWindow":200000,"inputTokens":1200}}}"#,
        );
        assert!(matches!(
            evs.as_slice(),
            [AgentEvent::TurnCompleted {
                usage: Some(TurnUsage {
                    input_tokens: Some(1200),
                    output_tokens: Some(320),
                    cache_read_tokens: Some(48000),
                    cache_creation_tokens: Some(800),
                    context_window: Some(200000),
                    ..
                })
            }]
        ));
    }

    #[test]
    fn claude_parses_subagent_task_started_and_notification() {
        let mut adapter = ClaudeAdapter::new();
        let started = adapter.parse_line(
            r#"{"type":"system","subtype":"task_started","task_id":"task-1","tool_use_id":"toolu_a","description":"Explore","subagent_type":"Explore","task_type":"local_agent","prompt":"Find it"}"#,
        );
        assert!(matches!(
            &started[0],
            AgentEvent::SubagentStarted {
                task_id,
                description,
                subagent_type,
                background,
            } if task_id == "task-1"
                && description == "Explore"
                && subagent_type.as_deref() == Some("Explore")
                && !background
        ));
        let progress = adapter.parse_line(
            r#"{"type":"system","subtype":"task_progress","task_id":"task-1","description":"Running ls","usage":{"total_tokens":120,"tool_uses":1,"duration_ms":800}}"#,
        );
        assert!(matches!(
            &progress[0],
            AgentEvent::SubagentActivity { task_id, summary }
                if task_id == "task-1" && summary == "Running ls"
        ));
        let forwarded = adapter.parse_line(
            r#"{"type":"assistant","parent_tool_use_id":"toolu_a","agent_id":"task-1","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_ls","name":"Bash","input":{}}]}}"#,
        );
        assert!(matches!(
            &forwarded[0],
            AgentEvent::SubagentActivity { task_id, summary }
                if task_id == "task-1" && summary == "调用工具 Bash"
        ));
        let finished = adapter.parse_line(
            r#"{"type":"system","subtype":"task_notification","task_id":"task-1","status":"completed","summary":"Found it"}"#,
        );
        assert!(matches!(
            &finished[0],
            AgentEvent::SubagentFinished { task_id, status, summary }
                if task_id == "task-1"
                    && status == "completed"
                    && summary.as_deref() == Some("Found it")
        ));
    }

    #[test]
    fn claude_parses_prompt_suggestion_and_command_argument_hint() {
        let mut adapter = ClaudeAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"prompt_suggestion","suggestion":"  运行测试验证改动  ","session_id":"s1"}"#,
        );
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::PromptSuggestion { text }] if text == "运行测试验证改动"
        ));
        assert!(adapter
            .parse_line(r#"{"type":"prompt_suggestion","suggestion":"   ","session_id":"s1"}"#)
            .is_empty());

        let commands = ClaudeAdapter::parse_commands(&serde_json::json!({
            "commands": [
                {
                    "name": "/review",
                    "description": "Review changes",
                    "source": "skill",
                    "argumentHint": "<path>"
                }
            ]
        }));
        assert_eq!(commands.len(), 1);
        assert_eq!(commands[0].name, "review");
        assert_eq!(commands[0].argument_hint.as_deref(), Some("<path>"));
    }

    #[test]
    fn claude_context_snapshot_uses_last_assistant_request_not_turn_sum() {
        let mut adapter = ClaudeAdapter::new();
        let _ = adapter.parse_line(
            r#"{"type":"system","subtype":"init","session_id":"ext-ctx","model":"claude-sonnet-4-5"}"#,
        );
        // 模拟单轮内 2 次 assistant 请求，每次上下文约 40k
        let _ = adapter.parse_line(
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls"}}],"usage":{"input_tokens":1000,"cache_read_input_tokens":36000,"cache_creation_input_tokens":2000}}}"#,
        );
        let _ = adapter.parse_line(
            r#"{"type":"assistant","message":{"content":[{"type":"text","text":"done"}],"usage":{"input_tokens":1000,"cache_read_input_tokens":38000,"cache_creation_input_tokens":1000}}}"#,
        );
        // result.usage 为整轮累计和（400k）
        let evs = adapter.parse_line(
            r#"{"type":"result","usage":{"input_tokens":10000,"output_tokens":500,"cache_read_input_tokens":380000,"cache_creation_input_tokens":10000},"modelUsage":{"claude-sonnet-4-5":{"contextWindow":200000,"inputTokens":10000}}}"#,
        );
        assert!(matches!(
            evs.as_slice(),
            [AgentEvent::TurnCompleted {
                usage: Some(TurnUsage {
                    input_tokens: Some(10000),
                    output_tokens: Some(500),
                    cache_read_tokens: Some(380000),
                    cache_creation_tokens: Some(10000),
                    context_window: Some(200000),
                    context_snapshot: Some(ctx),
                    ..
                })
            }] if ctx.input_tokens == 1000
                && ctx.cache_read_tokens == 38000
                && ctx.cache_creation_tokens == 1000
                && ctx.total_input() == 40000
        ));
    }
}
