use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! define_id {
    ($name:ident) => {
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn new_v7() -> Self {
                Self(Uuid::now_v7().to_string())
            }

            pub fn from_raw(raw: impl Into<String>) -> Self {
                Self(raw.into())
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

define_id!(SpaceId);
define_id!(ProfileId);
define_id!(SessionId);
define_id!(MessageId);
define_id!(ToolCallId);
define_id!(ApprovalId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    Claude,
    Codex,
    Pi,
    Gemini,
    #[serde(rename = "opencode")]
    OpenCode,
    Copilot,
    Qwen,
    Kimi,
    Cursor,
    Codebuddy,
    Trae,
    Acp,
}

impl AgentKind {
    /// 核心原生协议 Agent（默认常驻模型选择器侧轨）。
    pub const CORE_KINDS: [AgentKind; 3] = [Self::Claude, Self::Codex, Self::Pi];

    /// 内置 ACP 协议预设 Agent。
    pub const ACP_PRESET_KINDS: [AgentKind; 8] = [
        Self::Gemini,
        Self::OpenCode,
        Self::Copilot,
        Self::Qwen,
        Self::Kimi,
        Self::Cursor,
        Self::Codebuddy,
        Self::Trae,
    ];

    /// 全部内置 `AgentKind`（含自定义 ACP）。
    pub const ALL: [AgentKind; 12] = [
        Self::Claude,
        Self::Codex,
        Self::Pi,
        Self::Gemini,
        Self::OpenCode,
        Self::Copilot,
        Self::Qwen,
        Self::Kimi,
        Self::Cursor,
        Self::Codebuddy,
        Self::Trae,
        Self::Acp,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Pi => "pi",
            Self::Gemini => "gemini",
            Self::OpenCode => "opencode",
            Self::Copilot => "copilot",
            Self::Qwen => "qwen",
            Self::Kimi => "kimi",
            Self::Cursor => "cursor",
            Self::Codebuddy => "codebuddy",
            Self::Trae => "trae",
            Self::Acp => "acp",
        }
    }

    /// UI 内部稳定短键（兼容既有 `"Claude"` / `"Codex"` / `"Pi"`）。
    pub fn ui_key(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Pi => "Pi",
            Self::Gemini => "Gemini",
            Self::OpenCode => "OpenCode",
            Self::Copilot => "Copilot",
            Self::Qwen => "Qwen",
            Self::Kimi => "Kimi",
            Self::Cursor => "Cursor",
            Self::Codebuddy => "Codebuddy",
            Self::Trae => "Trae",
            Self::Acp => "ACP",
        }
    }

    /// 大小写不敏感解析存储键、UI 键、显示名及常见 CLI 别名。
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().to_ascii_lowercase();
        match trimmed.as_str() {
            "claude" | "claude code" | "claude-code" => Some(Self::Claude),
            "codex" | "codex cli" | "codex-cli" => Some(Self::Codex),
            "pi" | "pi agent" | "pi-agent" => Some(Self::Pi),
            "gemini" | "gemini cli" | "gemini-cli" => Some(Self::Gemini),
            "opencode" | "open_code" | "open code" | "open-code" => Some(Self::OpenCode),
            "copilot" | "github copilot" | "github-copilot" | "github-copilot-cli" => {
                Some(Self::Copilot)
            }
            "qwen" | "qwen code" | "qwen-code" => Some(Self::Qwen),
            "kimi" | "kimi code" | "kimi-code" => Some(Self::Kimi),
            "cursor" | "cursor-agent" | "cursor agent" => Some(Self::Cursor),
            "codebuddy" | "codebuddy code" | "codebuddy-code" => Some(Self::Codebuddy),
            "trae" | "trae cli" | "trae-cli" | "traecli" => Some(Self::Trae),
            "acp" | "custom acp" | "custom-acp" | "自定义 acp" => Some(Self::Acp),
            _ => None,
        }
    }

    /// 是否经由通用 ACP 协议适配器驱动。
    pub const fn is_acp(self) -> bool {
        !matches!(self, Self::Claude | Self::Codex | Self::Pi)
    }

    /// 默认 CLI 可执行文件名。
    pub const fn default_executable(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Pi => "pi",
            Self::Gemini => "gemini",
            Self::OpenCode => "opencode",
            Self::Copilot => "copilot",
            Self::Qwen => "qwen",
            Self::Kimi => "kimi",
            Self::Cursor => "cursor-agent",
            Self::Codebuddy => "codebuddy",
            Self::Trae => "traecli",
            Self::Acp => "acp-agent",
        }
    }

    /// 内置 ACP Agent 的默认启动子命令/参数；原生协议与自定义 ACP 返回空切片。
    pub const fn default_acp_args(self) -> &'static [&'static str] {
        match self {
            Self::Gemini => &["--acp"],
            Self::OpenCode => &["acp"],
            Self::Copilot => &["--acp"],
            Self::Qwen => &["--acp"],
            Self::Kimi => &["acp"],
            Self::Cursor => &["acp"],
            Self::Codebuddy => &["--acp"],
            Self::Trae => &["acp", "serve"],
            Self::Claude | Self::Codex | Self::Pi | Self::Acp => &[],
        }
    }

    /// 设置页展示的协议短标签。
    pub const fn protocol_badge(self) -> &'static str {
        match self {
            Self::Claude => "stream-json",
            Self::Codex => "app-server",
            Self::Pi => "rpc",
            Self::Gemini
            | Self::OpenCode
            | Self::Copilot
            | Self::Qwen
            | Self::Kimi
            | Self::Cursor
            | Self::Codebuddy
            | Self::Trae
            | Self::Acp => "ACP",
        }
    }
}
