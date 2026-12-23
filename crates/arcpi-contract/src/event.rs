use serde::{Deserialize, Serialize};

use crate::ids::SessionId;
use crate::status::ApprovalDecision;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentEventEnvelope {
    pub session_id: SessionId,
    pub received_at_ms: i64,
    pub event: AgentEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    CommandExec,
    FileChange,
    Permission,
    UserInput,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalOption {
    pub decision: ApprovalDecision,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TurnUsage {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    #[serde(default)]
    pub cache_read_tokens: Option<u64>,
    #[serde(default)]
    pub cache_creation_tokens: Option<u64>,
    #[serde(default)]
    pub context_window: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentEvent {
    SessionStarted {
        external_session_id: String,
        model: Option<String>,
    },
    MessageDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    ToolCallStarted {
        call_id: String,
        name: String,
        input_json: String,
    },
    ToolCallFinished {
        call_id: String,
        output_text: String,
        is_error: bool,
        inline_diff: Option<String>,
    },
    ApprovalRequested {
        external_request_id: String,
        kind: ApprovalKind,
        summary: String,
        details_json: String,
        options: Vec<ApprovalOption>,
    },
    TurnCompleted {
        usage: Option<TurnUsage>,
    },
    ProtocolWarning {
        raw_snippet: String,
        reason: String,
    },
    ProcessExited {
        exit_code: Option<i32>,
        stderr_summary: Option<String>,
    },
}
