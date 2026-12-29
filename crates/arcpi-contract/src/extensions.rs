use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 受管拓展同步目标 Agent（Phase 1：本机三大 CLI）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtensionAgentTarget {
    Claude,
    Codex,
    Pi,
}

impl ExtensionAgentTarget {
    pub const ALL: [Self; 3] = [Self::Claude, Self::Codex, Self::Pi];

    pub const fn as_key(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Pi => "pi",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Pi => "Pi",
        }
    }
}

/// 托管 MCP / Skill 的可用范围。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "mode", content = "agents", rename_all = "snake_case")]
pub enum McpTargetScope {
    #[default]
    All,
    Agents(Vec<ExtensionAgentTarget>),
}

impl McpTargetScope {
    pub fn includes(&self, agent: ExtensionAgentTarget) -> bool {
        match self {
            Self::All => true,
            Self::Agents(list) => list.contains(&agent),
        }
    }

    pub fn summary_label(&self) -> String {
        match self {
            Self::All => "全部 Agent".to_owned(),
            Self::Agents(list) if list.is_empty() => "未分配".to_owned(),
            Self::Agents(list) => list
                .iter()
                .map(|a| a.label())
                .collect::<Vec<_>>()
                .join(" / "),
        }
    }
}

/// MCP 服务传输协议定义。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpTransport {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Http {
        url: String,
        #[serde(default)]
        headers: BTreeMap<String, String>,
    },
}

impl McpTransport {
    pub const fn kind_label(&self) -> &'static str {
        match self {
            Self::Stdio { .. } => "stdio",
            Self::Http { .. } => "http",
        }
    }

    pub fn target_summary(&self) -> String {
        match self {
            Self::Stdio { command, args, .. } => {
                if args.is_empty() {
                    command.clone()
                } else {
                    format!("{command} {}", args.join(" "))
                }
            }
            Self::Http { url, .. } => redact_url_userinfo_and_query(url),
        }
    }

    /// 返回敏感值已脱敏的传输定义（用于远程 RPC 返回与日志展示，满足 P9）。
    pub fn redacted(&self) -> Self {
        match self {
            Self::Stdio { command, args, env } => Self::Stdio {
                command: command.clone(),
                args: args.clone(),
                env: env
                    .iter()
                    .map(|(k, v)| (k.clone(), redact_secret_value(k, v)))
                    .collect(),
            },
            Self::Http { url, headers } => Self::Http {
                url: redact_url_userinfo_and_query(url),
                headers: headers
                    .iter()
                    .map(|(k, v)| (k.clone(), redact_secret_value(k, v)))
                    .collect(),
            },
        }
    }
}

/// ArcPi 托管库中的 MCP 服务记录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedMcpServer {
    pub id: String,
    pub name: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    pub transport: McpTransport,
    #[serde(default)]
    pub scope: McpTargetScope,
    #[serde(default)]
    pub source_label: Option<String>,
    #[serde(default)]
    pub updated_at_ms: i64,
}

impl ManagedMcpServer {
    pub fn redacted(&self) -> Self {
        Self {
            transport: self.transport.redacted(),
            ..self.clone()
        }
    }
}

/// MCP 实时探活返回的单个工具元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// MCP 实时连接探活与 `tools/list` 结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpProbeResult {
    pub server_id: String,
    pub ok: bool,
    #[serde(default)]
    pub server_name: Option<String>,
    #[serde(default)]
    pub server_version: Option<String>,
    #[serde(default)]
    pub tools: Vec<McpToolInfo>,
    #[serde(default)]
    pub latency_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

/// 项目级 `.mcp.json` 单条服务审批状态（按内容摘要绑定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectMcpDecision {
    Pending,
    Allowed,
    Skipped,
}

/// 项目级 `.mcp.json` 单条 MCP 审批记录视图。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMcpItem {
    pub name: String,
    pub digest: String,
    pub transport: McpTransport,
    pub decision: ProjectMcpDecision,
}

/// 当前打开项目的 `.mcp.json` 审批报告。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMcpReport {
    pub project_cwd: String,
    pub config_path: String,
    #[serde(default)]
    pub items: Vec<ProjectMcpItem>,
}

/// 从外部配置文件只读发现的 MCP 服务。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredMcpServer {
    pub name: String,
    pub transport: McpTransport,
    pub source_app: String,
    pub config_path: String,
    #[serde(default)]
    pub already_managed: bool,
}

/// 单个 Agent CLI 的 MCP 受管同步状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentMcpSyncStatus {
    pub agent: ExtensionAgentTarget,
    pub enabled: bool,
    pub config_path: String,
    #[serde(default)]
    pub synced_names: Vec<String>,
    #[serde(default)]
    pub skipped_conflicts: Vec<String>,
    #[serde(default)]
    pub last_synced_at_ms: Option<i64>,
    #[serde(default)]
    pub last_error: Option<String>,
}

/// MCP 管理页面聚合视图。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct McpOverview {
    #[serde(default)]
    pub servers: Vec<ManagedMcpServer>,
    #[serde(default)]
    pub discovered: Vec<DiscoveredMcpServer>,
    #[serde(default)]
    pub sync_statuses: Vec<AgentMcpSyncStatus>,
    #[serde(default)]
    pub discovery_warnings: Vec<String>,
}

/// ArcPi 托管库中的 Skill 元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManagedSkill {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub scope: McpTargetScope,
    #[serde(default)]
    pub allowed_tools: Vec<String>,
    #[serde(default)]
    pub license: Option<String>,
    pub skill_dir: String,
    pub skill_md_path: String,
    #[serde(default)]
    pub file_count: usize,
    #[serde(default)]
    pub source_label: Option<String>,
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// 从各 Agent 自有目录只读发现的 Skill。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredSkill {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub source_app: String,
    pub skill_dir: String,
    pub skill_md_path: String,
    #[serde(default)]
    pub already_managed: bool,
}

/// 单个 Agent CLI 的 Skill 受管同步状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSkillSyncStatus {
    pub agent: ExtensionAgentTarget,
    pub enabled: bool,
    pub target_dir: String,
    #[serde(default)]
    pub synced_names: Vec<String>,
    #[serde(default)]
    pub skipped_conflicts: Vec<String>,
    #[serde(default)]
    pub last_synced_at_ms: Option<i64>,
    #[serde(default)]
    pub last_error: Option<String>,
}

/// Skill 管理页面聚合视图。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkillOverview {
    #[serde(default)]
    pub skills: Vec<ManagedSkill>,
    #[serde(default)]
    pub discovered: Vec<DiscoveredSkill>,
    #[serde(default)]
    pub sync_statuses: Vec<AgentSkillSyncStatus>,
    #[serde(default)]
    pub discovery_warnings: Vec<String>,
}

fn default_true() -> bool {
    true
}

/// 判断字符串是否是 `${ENV_VAR}` 或 `Bearer ${ENV_VAR}` / `Basic ${ENV_VAR}` 环境变量引用。
pub fn is_env_var_reference(val: &str) -> bool {
    let trimmed = val.trim();
    let candidate = trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("Basic "))
        .unwrap_or(trimmed);
    let Some(inner) = candidate
        .strip_prefix("${")
        .and_then(|rest| rest.strip_suffix('}'))
    else {
        return false;
    };
    let mut chars = inner.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
}

/// 对 MCP env/header 值进行 UI 与日志安全脱敏（P9）：
/// `${ENV_VAR}` 引用原样保留，其他非空值脱敏为 `••••`。
pub fn redact_secret_value(_key: &str, val: &str) -> String {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if is_env_var_reference(trimmed) {
        trimmed.to_owned()
    } else {
        "••••".to_owned()
    }
}

/// 脱敏 HTTP URL 中可能携带的 userinfo 或 query 参数值，防止凭据泄漏到 UI 摘要或日志。
pub fn redact_url_userinfo_and_query(url: &str) -> String {
    let trimmed = url.trim();
    let Some(scheme_pos) = trimmed.find("://") else {
        return trimmed.to_owned();
    };
    let scheme = &trimmed[..scheme_pos + 3];
    let rest = &trimmed[scheme_pos + 3..];
    let (authority_and_path, query) = match rest.split_once('?') {
        Some((before, q)) => (before, Some(q)),
        None => (rest, None),
    };
    let sanitized_authority_path = match authority_and_path.split_once('@') {
        Some((_userinfo, after_at)) => format!("••••@{after_at}"),
        None => authority_and_path.to_owned(),
    };
    match query {
        Some(_) => format!("{scheme}{sanitized_authority_path}?••••"),
        None => format!("{scheme}{sanitized_authority_path}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_preserves_env_references_and_masks_literals() {
        assert_eq!(
            redact_secret_value("API_KEY", "${OPENAI_API_KEY}"),
            "${OPENAI_API_KEY}"
        );
        assert_eq!(
            redact_secret_value("Authorization", "Bearer ${MY_TOKEN}"),
            "Bearer ${MY_TOKEN}"
        );
        assert_eq!(redact_secret_value("API_KEY", "sk-secret-12345"), "••••");
        assert_eq!(redact_secret_value("EMPTY", "   "), "");
        assert_eq!(
            redact_url_userinfo_and_query("https://user:pass@mcp.example.com/v1?token=abc"),
            "https://••••@mcp.example.com/v1?••••"
        );
        assert_eq!(
            redact_url_userinfo_and_query("https://mcp.example.com/sse"),
            "https://mcp.example.com/sse"
        );
    }

    #[test]
    fn target_scope_includes_matching_agents() {
        assert!(McpTargetScope::All.includes(ExtensionAgentTarget::Claude));
        assert!(McpTargetScope::All.includes(ExtensionAgentTarget::Codex));
        assert!(McpTargetScope::All.includes(ExtensionAgentTarget::Pi));
        let only_claude = McpTargetScope::Agents(vec![ExtensionAgentTarget::Claude]);
        assert!(only_claude.includes(ExtensionAgentTarget::Claude));
        assert!(!only_claude.includes(ExtensionAgentTarget::Codex));
        assert_eq!(only_claude.summary_label(), "Claude Code");
    }

    #[test]
    fn redacted_transport_masks_secrets_and_preserves_env_refs() {
        let stdio = McpTransport::Stdio {
            command: "npx".to_owned(),
            args: vec!["-y".to_owned(), "srv".to_owned()],
            env: BTreeMap::from([
                ("TOKEN".to_owned(), "secret-raw".to_owned()),
                ("REF".to_owned(), "${MY_REF}".to_owned()),
            ]),
        };
        let redacted_stdio = stdio.redacted();
        match redacted_stdio {
            McpTransport::Stdio { env, .. } => {
                assert_eq!(env.get("TOKEN").map(String::as_str), Some("••••"));
                assert_eq!(env.get("REF").map(String::as_str), Some("${MY_REF}"));
            }
            _ => panic!("expected stdio"),
        }
    }
}
