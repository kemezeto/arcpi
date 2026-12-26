use arcpi_contract::{
    AgentKind, ApprovalDecision, ApprovalId, ApprovalKind, ApprovalOption, MessageId,
    PermissionMode, PinState, ProfileId, SessionId, SessionStatus, SpaceId, ToolCallId,
    ToolCallStatus,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
    #[default]
    Dark,
    Gray,
    Light,
    Jade,
    Paper,
    Mist,
}

impl ThemeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dark => "dark",
            Self::Gray => "gray",
            Self::Light => "light",
            Self::Jade => "jade",
            Self::Paper => "paper",
            Self::Mist => "mist",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpaceRecord {
    pub id: SpaceId,
    pub name: String,
    pub root_dir: String,
    pub accent_color: String,
    pub default_profile_id: Option<ProfileId>,
    pub sort_order: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentProfileRecord {
    pub id: ProfileId,
    pub kind: AgentKind,
    pub name: String,
    pub executable: String,
    pub default_model: Option<String>,
    pub permission_mode: PermissionMode,
    pub extra_args: Vec<String>,
    pub detected_version: Option<String>,
    pub last_verified_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionRecord {
    pub id: SessionId,
    pub space_id: SpaceId,
    pub profile_id: ProfileId,
    pub agent_kind: AgentKind,
    pub external_session_id: Option<String>,
    pub title: String,
    pub cwd: String,
    pub pin_state: PinState,
    pub status: SessionStatus,
    pub unread: bool,
    pub last_error: Option<String>,
    pub archived_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageRecord {
    pub id: MessageId,
    pub session_id: SessionId,
    pub seq: i64,
    pub role: String,
    pub content: String,
    pub thinking: String,
    pub status: String,
    pub client_msg_id: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallRecord {
    pub id: ToolCallId,
    pub session_id: SessionId,
    pub message_id: Option<MessageId>,
    pub call_id: String,
    pub name: String,
    pub input_json: String,
    pub output_text: String,
    pub output_bytes: i64,
    pub inline_diff: Option<String>,
    pub status: ToolCallStatus,
    pub is_error: bool,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalRecord {
    pub id: ApprovalId,
    pub session_id: SessionId,
    pub external_request_id: String,
    pub kind: ApprovalKind,
    pub summary: String,
    pub details_json: String,
    pub options: Vec<ApprovalOption>,
    pub decision: Option<ApprovalDecision>,
    pub feedback: Option<String>,
    pub created_at: i64,
    pub resolved_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutStateRecord {
    pub active_space_id: Option<SpaceId>,
    pub sidebar_collapsed: bool,
    pub panes: Vec<SessionId>,
    pub split_ratios: Vec<f32>,
    pub maximized_pane_id: Option<SessionId>,
    pub updated_at: i64,
}

/// 远程访问主机静态身份（ADR-019，单行表；私钥不得写入日志）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteIdentityRecord {
    pub public_key: String,
    pub private_key: String,
    pub created_at: i64,
    pub updated_at: i64,
}

/// 已配对远程设备记录（ADR-019）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedDeviceRecord {
    pub id: String,
    pub name: String,
    pub public_key: String,
    pub added_at: i64,
}
