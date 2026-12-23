use std::collections::HashMap;

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    ApprovalKind, ApprovalOption, StreamingBehavior,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

/// 当前等待用户回答的 Pi 扩展 UI 请求类型。
#[derive(Debug, Clone)]
enum PiPendingDialog {
    Select { choices: Vec<String> },
    Confirm,
    Input,
}

/// Pi 编码 Agent `--mode rpc` JSONL 协议编解码器。
#[derive(Default)]
pub struct PiAdapter {
    next_id: u64,
    pending_dialogs: HashMap<String, PiPendingDialog>,
}

impl PiAdapter {
    pub fn new() -> Self {
        Self {
            next_id: 1,
            pending_dialogs: HashMap::new(),
        }
    }

    fn alloc_id(&mut self) -> String {
        let id = format!("arcpi-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn parse_extension_ui_request(&mut self, val: &Value) -> Vec<AgentEvent> {
        let method = val.get("method").and_then(Value::as_str).unwrap_or("");
        if !matches!(method, "select" | "confirm" | "input" | "editor") {
            return Vec::new();
        }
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
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let message = val
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let summary = if !title.is_empty() {
            title.to_owned()
        } else if !message.is_empty() {
            message.to_owned()
        } else {
            "Pi 请求确认".to_owned()
        };
        let (kind, details_json, pending) = match method {
            "select" => {
                let choices: Vec<String> = val
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|opts| {
                        opts.iter()
                            .map(|opt| match opt {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let question = if !title.is_empty() {
                    title.to_owned()
                } else if !message.is_empty() {
                    message.to_owned()
                } else {
                    "请选择".to_owned()
                };
                let mut detail = val.clone();
                detail["questions"] = json!([{
                    "header": if title.is_empty() { "Pi 选择" } else { title },
                    "question": question,
                    "options": choices.iter().map(|choice| json!({ "label": choice })).collect::<Vec<_>>(),
                }]);
                (
                    ApprovalKind::UserInput,
                    detail.to_string(),
                    PiPendingDialog::Select { choices },
                )
            }
            "confirm" => (
                ApprovalKind::Permission,
                val.to_string(),
                PiPendingDialog::Confirm,
            ),
            _ => (
                ApprovalKind::UserInput,
                val.to_string(),
                PiPendingDialog::Input,
            ),
        };
        self.pending_dialogs.insert(req_id.clone(), pending);
        vec![AgentEvent::ApprovalRequested {
            external_request_id: req_id,
            kind,
            summary,
            details_json,
            options: vec![
                ApprovalOption {
                    decision: ApprovalDecision::AllowOnce,
                    label: "允许".to_owned(),
                },
                ApprovalOption {
                    decision: ApprovalDecision::Deny,
                    label: "拒绝".to_owned(),
                },
            ],
        }]
    }
}

impl ProtocolCodec for PiAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Pi
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            executable,
            model,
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
        if let Some(m) = model.as_deref().filter(|s| !s.trim().is_empty()) {
            args.push("--model".to_owned());
            args.push(m.to_owned());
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
            AgentCommand::SendUserMessage {
                text,
                streaming_behavior,
                ..
            } => {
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
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::InterruptTurn { .. } => {
                let frame = json!({ "id": self.alloc_id(), "type": "abort" });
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
                let frame = json!({
                    "id": self.alloc_id(),
                    "type": "set_model",
                    "provider": provider,
                    "modelId": model_id,
                });
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::SetPermissionMode { .. }
            | AgentCommand::SetEffort { .. }
            | AgentCommand::SetFastMode { .. }
            | AgentCommand::SetUltracode { .. } => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Pi 暂不支持该会话配置项",
            )),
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
                    vec![AgentEvent::SessionStarted {
                        external_session_id: session_id,
                        model: val.get("model").and_then(Value::as_str).map(str::to_owned),
                    }]
                }
            }
            "message_update" => {
                let delta = val
                    .pointer("/assistantMessageEvent/delta")
                    .or_else(|| val.get("delta"))
                    .and_then(Value::as_str);
                delta
                    .map(|t| vec![AgentEvent::MessageDelta { text: t.to_owned() }])
                    .unwrap_or_default()
            }
            "thinking_delta" | "thinking" => val
                .get("delta")
                .or_else(|| val.get("text"))
                .and_then(Value::as_str)
                .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                .unwrap_or_default(),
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
                    kind: arcpi_contract::ApprovalKind::Permission,
                    summary,
                    details_json: val.to_string(),
                    options: Vec::new(),
                }]
            }
            "error" => {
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
            "agent_settled" | "agent_end" | "turn_end" => {
                vec![AgentEvent::TurnCompleted { usage: None }]
            }
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;

    #[test]
    fn pi_rejects_dangerous_skip_permission_args() {
        let adapter = PiAdapter::new();
        let err = adapter
            .build_spawn_args(&AgentCommand::StartSession {
                session_id: SessionId::from_raw("s1"),
                cwd: std::path::PathBuf::from("."),
                executable: "pi".to_owned(),
                model: None,
                permission_mode: Default::default(),
                extra_args: vec!["--dangerously-skip-permissions".to_owned()],
                resume_external_id: None,
                effort: None,
                fast_mode: None,
                ultracode: None,
            })
            .expect_err("dangerous args must be rejected");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }

    #[test]
    fn pi_parses_tool_events_and_errors() {
        let mut adapter = PiAdapter::new();
        let started = adapter.parse_line(
            r#"{"type":"tool_execution_start","toolCallId":"t1","toolName":"bash","args":{"command":"ls"}}"#,
        );
        assert!(matches!(
            &started[0],
            AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "t1" && name == "bash"
        ));
        let ended = adapter.parse_line(
            r#"{"type":"tool_execution_end","toolCallId":"t1","result":"ok","isError":false}"#,
        );
        assert!(matches!(
            &ended[0],
            AgentEvent::ToolCallFinished { call_id, output_text, is_error, .. }
                if call_id == "t1" && output_text == "ok" && !is_error
        ));
        let warning = adapter.parse_line(r#"{"type":"error","message":"boom"}"#);
        assert!(matches!(
            &warning[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason == "boom"
        ));
    }

    #[test]
    fn pi_rpc_fixture_parses_prompt_update_and_settled() {
        let mut adapter = PiAdapter::new();
        let encoded = adapter
            .encode_command(&AgentCommand::SendUserMessage {
                session_id: SessionId::from_raw("s1"),
                client_msg_id: "c1".to_owned(),
                text: "refactor".to_owned(),
                streaming_behavior: Some(StreamingBehavior::Steer),
            })
            .expect("encode prompt");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("prompt"));
        assert_eq!(parsed["streamingBehavior"], json!("steer"));

        let delta = adapter
            .parse_line(r#"{"type":"message_update","assistantMessageEvent":{"delta":"ok"}}"#);
        assert!(matches!(&delta[0], AgentEvent::MessageDelta { text } if text == "ok"));

        let settled = adapter.parse_line(r#"{"type":"agent_settled"}"#);
        assert!(matches!(&settled[0], AgentEvent::TurnCompleted { .. }));
    }

    #[test]
    fn pi_extension_select_answers_with_chosen_option_value() {
        let mut adapter = PiAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-1","method":"select","title":"部署到哪？","options":["预发","生产"]}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, kind, summary, details_json, .. }
                if external_request_id == "ui-1"
                    && *kind == ApprovalKind::UserInput
                    && summary == "部署到哪？"
                    && details_json.contains("\"questions\"")
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-1".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some("生产".to_owned()),
            })
            .expect("encode select response");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("extension_ui_response"));
        assert_eq!(parsed["id"], json!("ui-1"));
        assert_eq!(parsed["value"], json!("生产"));
    }

    #[test]
    fn pi_extension_confirm_and_cancel_map_to_confirmed_or_cancelled() {
        let mut adapter = PiAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-2","method":"confirm","title":"清空会话？","message":"All messages will be lost."}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, kind, .. }
                if external_request_id == "ui-2" && *kind == ApprovalKind::Permission
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-2".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: None,
            })
            .expect("encode confirm allow");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["confirmed"], json!(true));

        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-3","method":"confirm","title":"继续？"}"#,
        );
        assert_eq!(events.len(), 1);
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-3".to_owned(),
                decision: ApprovalDecision::Deny,
                feedback: None,
            })
            .expect("encode confirm deny");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["confirmed"], json!(false));
    }

    #[test]
    fn pi_set_model_requires_provider_and_model_id() {
        let mut adapter = PiAdapter::new();
        let encoded = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("openai/gpt-5".to_owned()),
            })
            .expect("encode set_model");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("set_model"));
        assert_eq!(parsed["provider"], json!("openai"));
        assert_eq!(parsed["modelId"], json!("gpt-5"));

        let err = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("pi-coder".to_owned()),
            })
            .expect_err("bare model must be rejected");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }
}
