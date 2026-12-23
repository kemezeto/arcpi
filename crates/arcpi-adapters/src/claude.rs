use std::collections::{BTreeMap, HashMap};

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    ApprovalKind, ApprovalOption, ModelUsageSnapshot, PermissionMode, TurnUsage,
};
use serde_json::{json, Value};

use crate::claude_transcript::{parse_model_usage_map, spent_since_model_usage, usd_to_microusd};
use crate::common::{extract_inline_diff, parse_json_line, protocol_warning};
use crate::ProtocolCodec;

/// Claude Code `stream-json` 双向协议编解码器。
#[derive(Debug, Clone, Default)]
pub struct ClaudeAdapter {
    tool_diffs: HashMap<String, Option<String>>,
    saw_stream_text_delta: bool,
    session_model: Option<String>,
    /// 等待宿主审批的工具名与原始 input（用于 `AskUserQuestion` 回传 `updatedInput.answers`）。
    pending_permission_inputs: HashMap<String, (String, Value)>,
    /// 上一次 `result.modelUsage` 累计快照，用于计算单轮增量。
    session_totals: Option<BTreeMap<String, ModelUsageSnapshot>>,
    /// `--resume` 前从本地 `.jsonl` `cost-state` 读取的基线快照（防止重开后 Token 双倍计数）。
    inherited_totals: Option<BTreeMap<String, ModelUsageSnapshot>>,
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

    fn permission_mode_arg(mode: PermissionMode) -> &'static str {
        match mode {
            PermissionMode::Manual => "manual",
            PermissionMode::AcceptEdits => "acceptEdits",
            PermissionMode::ReadOnly => "plan",
            PermissionMode::Auto => "auto",
            PermissionMode::FullAccess => "bypassPermissions",
        }
    }
}

impl ProtocolCodec for ClaudeAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Claude
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            executable,
            model,
            permission_mode,
            extra_args,
            resume_external_id,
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
            "--permission-mode".to_owned(),
            Self::permission_mode_arg(*permission_mode).to_owned(),
            "--permission-prompts".to_owned(),
            "host".to_owned(),
            "--permission-prompt-tool".to_owned(),
            "stdio".to_owned(),
        ];
        if let Some(m) = model.as_deref().filter(|s| !s.trim().is_empty()) {
            args.push("--model".to_owned());
            args.push(m.to_owned());
        }
        if let Some(resume_id) = resume_external_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            args.push("--resume".to_owned());
            args.push(resume_id.to_owned());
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
            AgentCommand::SendUserMessage { text, .. } => {
                let frame = json!({
                    "type": "user",
                    "message": {
                        "role": "user",
                        "content": [{ "type": "text", "text": text }]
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
                    if let (Some((tool_name, input)), Some(feedback)) = (
                        pending.as_ref(),
                        feedback.as_deref().filter(|s| !s.trim().is_empty()),
                    ) {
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
                let frame = json!({
                    "type": "control_request",
                    "request_id": "arcpi-interrupt",
                    "request": { "subtype": "interrupt" }
                });
                let encoded = serde_json::to_string(&frame).map_err(|err| {
                    AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("序列化 Claude 中断指令失败: {err}"),
                    )
                })?;
                Ok(vec![encoded])
            }
            AgentCommand::SetModel { model, .. } => {
                let model_val = model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.to_owned()))
                    .unwrap_or(Value::Null);
                let frame = json!({
                    "type": "control_request",
                    "request_id": "arcpi-set-model",
                    "request": {
                        "subtype": "set_model",
                        "model": model_val
                    }
                });
                let encoded = serde_json::to_string(&frame).map_err(|err| {
                    AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("序列化 Claude 切换模型指令失败: {err}"),
                    )
                })?;
                Ok(vec![encoded])
            }
            AgentCommand::StartSession { .. } | AgentCommand::StopSession { .. } => Ok(Vec::new()),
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
            "system" => {
                // 仅 Init 帧代表会话启动；hook/status 等后续 system 帧不能重置 UI 状态
                if val.get("subtype").and_then(Value::as_str) != Some("init") {
                    return Vec::new();
                }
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
                }
                vec![AgentEvent::SessionStarted {
                    external_session_id: session_id,
                    model,
                }]
            }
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
            "result" => {
                let mut out = Vec::new();
                if val.get("is_error").and_then(Value::as_bool) == Some(true) {
                    if let Some(err_text) = val
                        .get("result")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                    {
                        out.push(AgentEvent::ProtocolWarning {
                            reason: err_text.to_owned(),
                            raw_snippet: trimmed.chars().take(256).collect(),
                        });
                    }
                }
                self.saw_stream_text_delta = false;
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

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;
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
        };
        let (exec, args) = adapter.build_spawn_args(&start).expect("build args");
        assert_eq!(exec, "claude");
        assert!(args.contains(&"--permission-mode".to_owned()));
        assert!(args.contains(&"manual".to_owned()));
        assert!(args.contains(&"--permission-prompts".to_owned()));
        assert!(args.contains(&"host".to_owned()));
        assert!(args.contains(&"--permission-prompt-tool".to_owned()));
        assert!(args.contains(&"stdio".to_owned()));
        assert!(!args.iter().any(|a| a.contains("skip-permissions")));

        let bad = AgentCommand::StartSession {
            session_id: SessionId::from_raw("s1"),
            cwd: PathBuf::from("E:\\repo"),
            executable: "claude".to_owned(),
            model: None,
            permission_mode: PermissionMode::Manual,
            extra_args: vec!["--dangerously-skip-permissions".to_owned()],
            resume_external_id: None,
        };
        let err = adapter
            .build_spawn_args(&bad)
            .expect_err("must reject skip permissions");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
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

        // result.is_error 保留可读错误信息并结束回合
        let err_evs =
            adapter.parse_line(r#"{"type":"result","is_error":true,"result":"Not logged in"}"#);
        assert_eq!(err_evs.len(), 2);
        assert!(matches!(
            &err_evs[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason == "Not logged in"
        ));
        assert!(matches!(&err_evs[1], AgentEvent::TurnCompleted { .. }));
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
}
