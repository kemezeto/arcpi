use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::ids::SessionId;
use crate::status::ApprovalDecision;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionMode {
    #[default]
    Manual,
    AcceptEdits,
    ReadOnly,
    Auto,
    FullAccess,
}

impl PermissionMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Manual => "manual",
            Self::AcceptEdits => "accept_edits",
            Self::ReadOnly => "read_only",
            Self::Auto => "auto",
            Self::FullAccess => "full_access",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamingBehavior {
    Steer,
    FollowUp,
}

/// 用户消息携带的结构化附件（图片可由协议转为多模态块，其他文件保持路径提示）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentAttachment {
    pub path: String,
    pub is_image: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentCommand {
    StartSession {
        session_id: SessionId,
        cwd: PathBuf,
        executable: String,
        model: Option<String>,
        permission_mode: PermissionMode,
        extra_args: Vec<String>,
        resume_external_id: Option<String>,
        #[serde(default)]
        effort: Option<String>,
        #[serde(default)]
        fast_mode: Option<bool>,
        #[serde(default)]
        ultracode: Option<bool>,
        /// 为 true 时以 resume_external_id 为源创建原生 fork 会话（Claude --fork-session / Codex thread/fork / Pi --fork）。
        #[serde(default)]
        fork_session: bool,
        /// 为 true 时向支持原生预测的 Agent（如 Claude Code）开启下一条消息提示语。
        #[serde(default)]
        prompt_suggestions: bool,
    },
    SendUserMessage {
        session_id: SessionId,
        client_msg_id: String,
        text: String,
        streaming_behavior: Option<StreamingBehavior>,
        #[serde(default)]
        attachments: Vec<AgentAttachment>,
    },
    RespondApproval {
        session_id: SessionId,
        external_request_id: String,
        decision: ApprovalDecision,
        feedback: Option<String>,
    },
    InterruptTurn {
        session_id: SessionId,
    },
    /// 停止运行中的子 Agent 任务（如 Claude `stop_task` 控制请求）。
    StopSubagent {
        session_id: SessionId,
        task_id: String,
    },
    SetModel {
        session_id: SessionId,
        model: Option<String>,
    },
    SetPermissionMode {
        session_id: SessionId,
        mode: PermissionMode,
    },
    SetEffort {
        session_id: SessionId,
        effort: Option<String>,
    },
    SetFastMode {
        session_id: SessionId,
        fast: bool,
    },
    SetUltracode {
        session_id: SessionId,
        enabled: bool,
    },
    StopSession {
        session_id: SessionId,
    },
}
