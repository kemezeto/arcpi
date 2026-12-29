use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::command::PermissionMode;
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

/// 会话实时可选的模型信息（来自 Claude Code `initialize` / `list_models` 的 `models`）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentModelInfo {
    pub value: String,
    pub resolved_model: Option<String>,
    pub display_name: String,
    pub description: String,
    pub supports_effort: bool,
    pub supported_effort_levels: Vec<String>,
    pub supports_fast_mode: bool,
    pub supports_auto_mode: bool,
}

/// Agent 实时暴露的斜杠命令 / 模板 / 技能条目（来自 Claude `initialize.commands` 或 Pi `get_commands`）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentCommandInfo {
    pub name: String,
    pub description: String,
    pub source: Option<String>,
    #[serde(default)]
    pub argument_hint: Option<String>,
}

/// 单个模型的累计用量快照（对应 Claude Code `modelUsage[model]` / `cost-state`）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelUsageSnapshot {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub context_window: Option<u64>,
    pub cost_microusd: Option<u64>,
}

/// 单次 API 请求的计量明细（供「每次请求」面板展示，对齐 Kettu `model-requests`）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestMetric {
    pub request_id: String,
    pub model: Option<String>,
    pub timestamp: Option<String>,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_creation_tokens: u64,
    pub duration_ms: Option<u64>,
    pub first_token_ms: Option<u64>,
}

/// 从本地 Agent 会话日志（如 Claude `.jsonl`）恢复的真实累计计量与请求历史。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TranscriptTelemetry {
    pub last_model: Option<String>,
    pub context_window: Option<u64>,
    pub total_cost_microusd: Option<u64>,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub total_cache_read_tokens: u64,
    pub total_cache_creation_tokens: u64,
    pub last_input_tokens: u64,
    pub last_output_tokens: u64,
    pub last_cache_read_tokens: u64,
    pub last_cache_creation_tokens: u64,
    /// 基线 `modelUsage`（来源 `cost-state` 或累加结果），供 `--resume` 差值去重。
    pub model_usage: BTreeMap<String, ModelUsageSnapshot>,
    /// 最近请求明细（倒序：最新在前，最多 50 条）。
    pub recent_requests: Vec<RequestMetric>,
}

/// 单次 API 请求的真实上下文占用快照（区别于整轮工具调用累加后的计费 Token）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ContextUsageSnapshot {
    pub input_tokens: u64,
    #[serde(default)]
    pub cache_read_tokens: u64,
    #[serde(default)]
    pub cache_creation_tokens: u64,
}

impl ContextUsageSnapshot {
    pub fn total_input(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_creation_tokens)
    }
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
    #[serde(default)]
    pub total_cost_microusd: Option<u64>,
    #[serde(default)]
    pub model_usage: Option<BTreeMap<String, ModelUsageSnapshot>>,
    /// 本轮最后一次单请求上下文占用（多工具调用回合中用于准确显示上下文进度条）。
    #[serde(default)]
    pub context_snapshot: Option<ContextUsageSnapshot>,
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
    /// 宿主或外部 Hook 取消/抢先解决待审批请求（如 Claude `control_cancel_request`）。
    ApprovalCancelled {
        external_request_id: String,
    },
    /// Claude/Codex/Pi 启动子 Agent 任务（如 Claude `system/task_started`）。
    SubagentStarted {
        task_id: String,
        description: String,
        subagent_type: Option<String>,
        background: bool,
    },
    /// 子 Agent 过程动态摘要（如 Claude `task_progress` 或转发文本/工具调用）。
    SubagentActivity {
        task_id: String,
        summary: String,
    },
    /// 子 Agent 任务结束（如 Claude `system/task_notification`）。
    SubagentFinished {
        task_id: String,
        status: String,
        summary: Option<String>,
    },
    /// 上下文压缩生命周期（Claude compact_boundary / Pi compaction_start|end / Codex contextCompaction）。
    ContextCompaction {
        phase: String,
        detail: Option<String>,
    },
    TurnCompleted {
        usage: Option<TurnUsage>,
    },
    /// 回合异常结束（Agent 返回失败/错误结果）；进程可能仍存活，后续回合可继续。
    TurnFailed {
        reason: String,
    },
    ProtocolWarning {
        raw_snippet: String,
        reason: String,
    },
    ProcessExited {
        exit_code: Option<i32>,
        stderr_summary: Option<String>,
    },
    /// 会话实时配置（模型目录、当前模型、权限模式、Fast 状态、CLI 版本）。
    SessionConfig {
        models: Vec<AgentModelInfo>,
        current_model: Option<String>,
        permission_mode: Option<PermissionMode>,
        fast_mode_state: Option<String>,
        claude_code_version: Option<String>,
        /// Agent 实时暴露的斜杠命令 / 模板 / 技能（可为空）。
        #[serde(default)]
        commands: Vec<AgentCommandInfo>,
    },
    /// 回合结束空闲后 Agent 推送的下一条对话提示语（如 Claude Code `prompt_suggestion`）。
    PromptSuggestion {
        text: String,
    },
}
