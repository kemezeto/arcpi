use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    ApprovalKind, ApprovalOption,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

/// Codex `app-server --stdio` JSON-RPC 2.0 编解码器（方法名对齐本机 0.177.4 导出 Schema）。
pub struct CodexAdapter {
    next_rpc_id: u64,
    active_thread_id: Option<String>,
    active_turn_id: Option<String>,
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
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        id
    }
}

impl ProtocolCodec for CodexAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Codex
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
                resume_external_id,
                ..
            } => {
                let init_id = self.alloc_id();
                let init_req = json!({
                    "jsonrpc": "2.0",
                    "id": init_id,
                    "method": "initialize",
                    "params": {
                        "clientInfo": { "name": "arcpi", "version": "0.1.0" }
                    }
                });
                let thread_id = self.alloc_id();
                let thread_req = if let Some(ext_id) = resume_external_id {
                    json!({
                        "jsonrpc": "2.0",
                        "id": thread_id,
                        "method": "thread/resume",
                        "params": { "threadId": ext_id }
                    })
                } else {
                    let mut params = json!({ "cwd": cwd.to_string_lossy() });
                    if let Some(m) = model.as_deref().filter(|s| !s.trim().is_empty()) {
                        params["model"] = Value::String(m.to_owned());
                    }
                    json!({
                        "jsonrpc": "2.0",
                        "id": thread_id,
                        "method": "thread/start",
                        "params": params
                    })
                };
                Ok(vec![
                    serde_json::to_string(&init_req).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                    serde_json::to_string(&thread_req).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                ])
            }
            AgentCommand::SendUserMessage { text, .. } => {
                let id = self.alloc_id();
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "turn/start",
                    "params": {
                        "threadId": self.active_thread_id.clone().unwrap_or_default(),
                        "input": [{ "type": "text", "text": text }]
                    }
                });
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                ..
            } => {
                let decision_str = match decision {
                    ApprovalDecision::AllowOnce => "accept",
                    ApprovalDecision::AllowAlways => "acceptForSession",
                    ApprovalDecision::Deny | ApprovalDecision::Cancelled => "decline",
                };
                let parsed_id: Value = external_request_id
                    .parse::<i64>()
                    .map(Value::from)
                    .unwrap_or_else(|_| Value::String(external_request_id.clone()));
                let frame = json!({
                    "jsonrpc": "2.0",
                    "id": parsed_id,
                    "result": { "decision": decision_str }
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
            Err(warn) => return vec![warn],
        };

        let method = val.get("method").and_then(Value::as_str).unwrap_or("");
        let params = val.get("params").unwrap_or(&Value::Null);

        match method {
            "thread/started" => {
                let thread_id = params
                    .pointer("/thread/id")
                    .or_else(|| params.get("threadId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if thread_id.is_empty() {
                    return Vec::new();
                }
                self.active_thread_id = Some(thread_id.clone());
                vec![AgentEvent::SessionStarted {
                    external_session_id: thread_id,
                    model: None,
                }]
            }
            "turn/started" => {
                if let Some(turn_id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.active_turn_id = Some(turn_id.to_owned());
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
            | "applyPatchApproval"
            | "execCommandApproval" => {
                let req_id = val
                    .get("id")
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let kind = if method.contains("file") || method.contains("Patch") {
                    ApprovalKind::FileChange
                } else if method.contains("permissions") {
                    ApprovalKind::Permission
                } else {
                    ApprovalKind::CommandExec
                };
                let summary = params
                    .get("command")
                    .or_else(|| params.get("reason"))
                    .and_then(Value::as_str)
                    .map(|s| format!("Codex 审批：{s}"))
                    .unwrap_or_else(|| format!("Codex 审批：{method}"));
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
            "turn/completed" => vec![AgentEvent::TurnCompleted { usage: None }],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;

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
        assert!(matches!(&events[1], AgentEvent::ThinkingDelta { text } if text == "thinking..."));
        assert!(matches!(&events[2], AgentEvent::MessageDelta { text } if text == "done!"));
        assert!(matches!(
            &events[3],
            AgentEvent::ApprovalRequested { external_request_id, kind: ApprovalKind::CommandExec, .. } if external_request_id == "7"
        ));
        assert!(matches!(&events[4], AgentEvent::TurnCompleted { .. }));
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
}
