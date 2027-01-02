//! 通用 ACP（Agent Client Protocol，NDJSON JSON-RPC 2.0 over stdio）适配器。
//!
//! 参照 ADR-030，为 `Gemini`、`OpenCode`、`Copilot`、`Qwen`、`Kimi`、`Cursor`、
//! `Codebuddy`、`Trae` 以及用户自定义 `AgentKind::Acp` 提供统一零新增依赖协议驱动。

mod codec;

use std::collections::{HashMap, VecDeque};

use arcpi_contract::{
    AgentAttachment, AgentCommandInfo, AgentKind, AgentModelInfo, ApprovalDecision, ApprovalOption,
    PermissionMode,
};
use serde_json::Value;

/// 待发用户消息（握手完成后通过 `take_pending_frames` 自动冲刷）。
#[derive(Debug, Clone)]
pub(crate) struct PendingPrompt {
    pub(crate) text: String,
    pub(crate) attachments: Vec<AgentAttachment>,
}

/// 单个待决 `session/request_permission` 请求中服务端提供的选项。
#[derive(Debug, Clone)]
pub(crate) struct AcpPermissionOption {
    pub(crate) option_id: String,
    pub(crate) kind: String,
    pub(crate) name: String,
}

#[derive(Debug, Clone)]
pub(crate) struct PendingPermission {
    pub(crate) rpc_id: Value,
    pub(crate) options: Vec<AcpPermissionOption>,
}

/// 通用 ACP 协议适配器（实现 `ProtocolCodec`）。
pub struct AcpAdapter {
    pub(crate) kind: AgentKind,
    pub(crate) next_rpc_id: u64,
    pub(crate) initialized: bool,
    pub(crate) handshake_done: bool,
    pub(crate) active_session_id: Option<String>,
    pub(crate) pending_init_id: Option<u64>,
    pub(crate) pending_session_id: Option<u64>,
    pub(crate) pending_prompt_id: Option<u64>,
    pub(crate) pending_config_ids: HashMap<u64, String>,
    pub(crate) pending_prompts: VecDeque<PendingPrompt>,
    pub(crate) outgoing_frames: VecDeque<String>,
    pub(crate) pending_approvals: HashMap<String, PendingPermission>,
    pub(crate) tool_names: HashMap<String, String>,
    pub(crate) tool_inputs: HashMap<String, Value>,
    pub(crate) models: Vec<AgentModelInfo>,
    pub(crate) commands: Vec<AgentCommandInfo>,
    pub(crate) current_model: Option<String>,
    pub(crate) permission_mode: PermissionMode,
    pub(crate) effort: Option<String>,
    pub(crate) start_cwd: Option<String>,
    pub(crate) start_resume_id: Option<String>,
    pub(crate) start_model: Option<String>,
    pub(crate) model_option_id: Option<String>,
    pub(crate) mode_option_id: Option<String>,
    pub(crate) effort_option_id: Option<String>,
    pub(crate) mode_values: HashMap<String, String>,
}

impl AcpAdapter {
    pub fn new(kind: AgentKind) -> Self {
        Self {
            kind,
            next_rpc_id: 1,
            initialized: false,
            handshake_done: false,
            active_session_id: None,
            pending_init_id: None,
            pending_session_id: None,
            pending_prompt_id: None,
            pending_config_ids: HashMap::new(),
            pending_prompts: VecDeque::new(),
            outgoing_frames: VecDeque::new(),
            pending_approvals: HashMap::new(),
            tool_names: HashMap::new(),
            tool_inputs: HashMap::new(),
            models: Vec::new(),
            commands: Vec::new(),
            current_model: None,
            permission_mode: PermissionMode::Manual,
            effort: None,
            start_cwd: None,
            start_resume_id: None,
            start_model: None,
            model_option_id: None,
            mode_option_id: None,
            effort_option_id: None,
            mode_values: HashMap::new(),
        }
    }

    pub(crate) fn alloc_id(&mut self) -> u64 {
        let id = self.next_rpc_id;
        self.next_rpc_id += 1;
        id
    }

    pub(crate) fn reset_session_state(&mut self) {
        self.initialized = false;
        self.handshake_done = false;
        self.active_session_id = None;
        self.pending_init_id = None;
        self.pending_session_id = None;
        self.pending_prompt_id = None;
        self.pending_config_ids.clear();
        self.pending_prompts.clear();
        self.outgoing_frames.clear();
        self.pending_approvals.clear();
        self.tool_names.clear();
        self.tool_inputs.clear();
        self.models.clear();
        self.commands.clear();
        self.current_model = None;
        self.model_option_id = None;
        self.mode_option_id = None;
        self.effort_option_id = None;
        self.mode_values.clear();
    }

    pub(crate) fn map_permission_options(options: &[AcpPermissionOption]) -> Vec<ApprovalOption> {
        let mut mapped = Vec::new();
        for opt in options {
            let decision = match opt.kind.to_ascii_lowercase().as_str() {
                "allow_once" => Some(ApprovalDecision::AllowOnce),
                "allow_always" => Some(ApprovalDecision::AllowAlways),
                "reject_once" | "reject_always" => Some(ApprovalDecision::Deny),
                _ => None,
            };
            if let Some(decision) = decision {
                if !mapped
                    .iter()
                    .any(|existing: &ApprovalOption| existing.decision == decision)
                {
                    mapped.push(ApprovalOption {
                        decision,
                        label: if opt.name.trim().is_empty() {
                            default_decision_label(decision).to_owned()
                        } else {
                            opt.name.clone()
                        },
                    });
                }
            }
        }
        if mapped.is_empty() {
            mapped.push(ApprovalOption {
                decision: ApprovalDecision::AllowOnce,
                label: "允许一次".to_owned(),
            });
            mapped.push(ApprovalOption {
                decision: ApprovalDecision::Deny,
                label: "拒绝".to_owned(),
            });
        }
        mapped
    }

    pub(crate) fn pick_option_id(
        options: &[AcpPermissionOption],
        decision: ApprovalDecision,
    ) -> Option<String> {
        let preferred_kinds: &[&str] = match decision {
            ApprovalDecision::AllowOnce => &["allow_once", "allow_always"],
            ApprovalDecision::AllowAlways => &["allow_always", "allow_once"],
            ApprovalDecision::Deny => &["reject_once", "reject_always"],
            ApprovalDecision::Cancelled => return None,
        };
        for target in preferred_kinds {
            if let Some(found) = options
                .iter()
                .find(|opt| opt.kind.eq_ignore_ascii_case(target))
            {
                return Some(found.option_id.clone());
            }
        }
        None
    }
}

fn default_decision_label(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::AllowOnce => "允许一次",
        ApprovalDecision::AllowAlways => "始终允许",
        ApprovalDecision::Deny => "拒绝",
        ApprovalDecision::Cancelled => "取消",
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use arcpi_contract::{AgentCommand, AgentEvent, AgentKind, PermissionMode, SessionId};
    use serde_json::Value;

    use super::*;
    use crate::ProtocolCodec;

    fn start_cmd(kind: AgentKind, resume: Option<&str>, extra: Vec<&str>) -> AgentCommand {
        AgentCommand::StartSession {
            session_id: SessionId::from_raw("s-acp-1"),
            cwd: PathBuf::from("e:\\repo"),
            executable: kind.default_executable().to_owned(),
            model: Some("gemini-2.5-pro".to_owned()),
            permission_mode: PermissionMode::Manual,
            extra_args: extra.into_iter().map(str::to_owned).collect(),
            resume_external_id: resume.map(str::to_owned),
            effort: None,
            fast_mode: None,
            ultracode: None,
            fork_session: false,
            prompt_suggestions: false,
        }
    }

    #[test]
    fn build_spawn_args_prepends_defaults_and_rejects_bypass_flags() {
        let gemini = AcpAdapter::new(AgentKind::Gemini);
        let (exe, args) = gemini
            .build_spawn_args(&start_cmd(AgentKind::Gemini, None, vec!["--debug"]))
            .expect("gemini args");
        assert_eq!(exe, "gemini");
        assert_eq!(args, vec!["--acp", "--debug"]);

        // Already includes default args: do not duplicate.
        let (_, args_nodup) = gemini
            .build_spawn_args(&start_cmd(AgentKind::Gemini, None, vec!["--acp"]))
            .expect("no dup");
        assert_eq!(args_nodup, vec!["--acp"]);

        let trae = AcpAdapter::new(AgentKind::Trae);
        let (exe, args) = trae
            .build_spawn_args(&start_cmd(AgentKind::Trae, None, vec![]))
            .expect("trae args");
        assert_eq!(exe, "traecli");
        assert_eq!(args, vec!["acp", "serve"]);

        let custom = AcpAdapter::new(AgentKind::Acp);
        let (_, args) = custom
            .build_spawn_args(&start_cmd(AgentKind::Acp, None, vec!["acp"]))
            .expect("custom args");
        assert_eq!(args, vec!["acp"]);

        for dangerous in [
            "--dangerously-skip-permissions",
            "--dangerously-bypass-approvals-and-sandbox",
            "--yolo",
            "--allow-all",
        ] {
            assert!(gemini
                .build_spawn_args(&start_cmd(AgentKind::Gemini, None, vec![dangerous]))
                .is_err());
        }
    }

    #[test]
    fn full_acp_handshake_streams_updates_permissions_and_cancel() {
        let mut adapter = AcpAdapter::new(AgentKind::Gemini);
        let init_frames = adapter
            .encode_command(&start_cmd(AgentKind::Gemini, None, vec![]))
            .expect("encode start");
        assert_eq!(init_frames.len(), 1);
        let init_json: Value = serde_json::from_str(&init_frames[0]).expect("parse init");
        assert_eq!(init_json["method"], "initialize");
        assert_eq!(init_json["params"]["protocolVersion"], 1);
        assert!(!adapter.handshake_complete());

        // Queue a user message before handshake completes.
        let queued = adapter
            .encode_command(&AgentCommand::SendUserMessage {
                session_id: SessionId::from_raw("s-acp-1"),
                client_msg_id: "m-1".to_owned(),
                text: "你好 ACP".to_owned(),
                streaming_behavior: None,
                attachments: vec![],
            })
            .expect("queue prompt");
        assert!(queued.is_empty());

        // Server responds to initialize -> adapter queues session/new.
        let evs = adapter.parse_line(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
        assert!(evs.is_empty());
        let pending = adapter.take_pending_frames();
        assert_eq!(pending.len(), 1);
        let new_json: Value = serde_json::from_str(&pending[0]).expect("parse session/new");
        assert_eq!(new_json["method"], "session/new");
        assert_eq!(new_json["params"]["cwd"], "e:\\repo");

        // Server responds to session/new with models -> emits SessionStarted + SessionConfig and flushes prompt.
        let evs = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"ext-1","models":{"currentModelId":"gemini-2.5-pro","availableModels":[{"modelId":"gemini-2.5-pro","name":"Gemini 2.5 Pro","description":"Flagship"}]}}}"#,
        );
        assert!(adapter.handshake_complete());
        assert!(evs.iter().any(|e| matches!(
            e,
            AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "ext-1"
        )));
        assert!(evs.iter().any(|e| matches!(
            e,
            AgentEvent::SessionConfig { models, current_model, .. }
                if models.len() == 1 && current_model.as_deref() == Some("gemini-2.5-pro")
        )));
        let flushed = adapter.take_pending_frames();
        assert!(flushed
            .iter()
            .any(|frame| frame.contains(r#""method":"session/prompt""#)
                && frame.contains("你好 ACP")));

        // Thought + message chunks.
        let thought = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ext-1","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"思考中..."}}}}"#,
        );
        assert!(matches!(
            thought.as_slice(),
            [AgentEvent::ThinkingDelta { text }] if text == "思考中..."
        ));
        let delta = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ext-1","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"结果"}}}}"#,
        );
        assert!(matches!(
            delta.as_slice(),
            [AgentEvent::MessageDelta { text }] if text == "结果"
        ));

        // Tool call start & finish.
        let started = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ext-1","update":{"sessionUpdate":"tool_call","toolCallId":"tc-1","title":"读取文件","kind":"read","rawInput":{"path":"README.md"}}}}"#,
        );
        assert!(matches!(
            started.as_slice(),
            [AgentEvent::ToolCallStarted { call_id, name, .. }] if call_id == "tc-1" && name == "读取文件"
        ));
        let finished = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ext-1","update":{"sessionUpdate":"tool_call_update","toolCallId":"tc-1","status":"completed","content":[{"type":"content","content":{"type":"text","text":"ok"}}]}}}"#,
        );
        assert!(matches!(
            finished.as_slice(),
            [AgentEvent::ToolCallFinished { call_id, output_text, is_error: false, .. }]
                if call_id == "tc-1" && output_text == "ok"
        ));

        // Available commands update.
        let cmds = adapter.parse_line(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"ext-1","update":{"sessionUpdate":"available_commands_update","availableCommands":[{"name":"help","description":"Show help"}]}}}"#,
        );
        assert!(cmds.iter().any(|e| matches!(
            e,
            AgentEvent::SessionConfig { commands, .. } if commands.len() == 1 && commands[0].name == "help"
        )));

        // Permission request & manual approval response.
        let perm = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":77,"method":"session/request_permission","params":{"sessionId":"ext-1","toolCall":{"title":"执行测试","rawInput":{"cmd":"cargo test"}},"options":[{"optionId":"opt-allow","kind":"allow_once","name":"允许"},{"optionId":"opt-deny","kind":"reject_once","name":"拒绝"}]}}"#,
        );
        assert!(matches!(
            perm.as_slice(),
            [AgentEvent::ApprovalRequested { external_request_id, .. }] if external_request_id == "acp-perm-77"
        ));
        let resp = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s-acp-1"),
                external_request_id: "acp-perm-77".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: None,
            })
            .expect("respond approval");
        assert_eq!(resp.len(), 1);
        let resp_json: Value = serde_json::from_str(&resp[0]).expect("parse resp");
        assert_eq!(resp_json["id"], 77);
        assert_eq!(resp_json["result"]["outcome"]["optionId"], "opt-allow");

        // Cancel turn.
        let cancel = adapter
            .encode_command(&AgentCommand::InterruptTurn {
                session_id: SessionId::from_raw("s-acp-1"),
            })
            .expect("cancel");
        assert!(cancel[0].contains(r#""method":"session/cancel""#));

        // Unknown server request returns -32601.
        let _ = adapter.parse_line(
            r#"{"jsonrpc":"2.0","id":88,"method":"fs/read_text_file","params":{"path":"a.txt"}}"#,
        );
        let method_not_found = adapter.take_pending_frames();
        assert_eq!(method_not_found.len(), 1);
        assert!(method_not_found[0].contains("-32601"));

        // Malformed JSON degrades to truncated ProtocolWarning (<= 256 chars + "...").
        let dirty = "x".repeat(400);
        let warn = adapter.parse_line(&dirty);
        assert!(matches!(
            warn.as_slice(),
            [AgentEvent::ProtocolWarning { raw_snippet, .. }] if raw_snippet.chars().count() <= 259
        ));
    }

    #[test]
    fn resume_uses_session_load_method() {
        let mut adapter = AcpAdapter::new(AgentKind::OpenCode);
        let _ = adapter
            .encode_command(&start_cmd(AgentKind::OpenCode, Some("prev-ext-42"), vec![]))
            .expect("start resume");
        let _ = adapter.parse_line(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
        let pending = adapter.take_pending_frames();
        assert_eq!(pending.len(), 1);
        let req: Value = serde_json::from_str(&pending[0]).expect("parse load");
        assert_eq!(req["method"], "session/load");
        assert_eq!(req["params"]["sessionId"], "prev-ext-42");
    }

    #[test]
    fn rpc_error_during_init_or_session_new_completes_handshake_and_exits() {
        let mut init_fail = AcpAdapter::new(AgentKind::Gemini);
        let _ = init_fail.encode_command(&start_cmd(AgentKind::Gemini, None, Vec::new()));
        let init_id = init_fail.pending_init_id.expect("pending init id");
        let events = init_fail.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{init_id},"error":{{"code":-32000,"message":"auth required"}}}}"#
        ));
        assert!(init_fail.handshake_complete());
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ProcessExited {
                stderr_summary: Some(msg),
                ..
            }] if msg.contains("auth required")
        ));

        let mut sess_fail = AcpAdapter::new(AgentKind::Gemini);
        let _ = sess_fail.encode_command(&start_cmd(AgentKind::Gemini, None, Vec::new()));
        let init_id = sess_fail.pending_init_id.expect("pending init id");
        let _ = sess_fail.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{init_id},"result":{{}}}}"#
        ));
        let sess_id = sess_fail.pending_session_id.expect("pending session id");
        let events = sess_fail.parse_line(&format!(
            r#"{{"jsonrpc":"2.0","id":{sess_id},"error":{{"code":-32602,"message":"bad cwd"}}}}"#
        ));
        assert!(sess_fail.handshake_complete());
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ProcessExited {
                stderr_summary: Some(msg),
                ..
            }] if msg.contains("bad cwd")
        ));
    }
}
