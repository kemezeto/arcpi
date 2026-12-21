use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppError, AppErrorCode, AppResult, StreamingBehavior,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

/// Pi 编码 Agent `--mode rpc` JSONL 协议编解码器。
#[derive(Default)]
pub struct PiAdapter {
    next_id: u64,
}

impl PiAdapter {
    pub fn new() -> Self {
        Self { next_id: 1 }
    }

    fn alloc_id(&mut self) -> String {
        let id = format!("arcpi-{}", self.next_id);
        self.next_id += 1;
        id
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
            AgentCommand::StartSession { .. }
            | AgentCommand::RespondApproval { .. }
            | AgentCommand::StopSession { .. } => Ok(Vec::new()),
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
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "message_update" => {
                let delta = val
                    .pointer("/assistantMessageEvent/delta")
                    .or_else(|| val.get("delta"))
                    .and_then(Value::as_str);
                delta
                    .map(|t| vec![AgentEvent::MessageDelta { text: t.to_owned() }])
                    .unwrap_or_default()
            }
            "agent_settled" => vec![AgentEvent::TurnCompleted { usage: None }],
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;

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
}
