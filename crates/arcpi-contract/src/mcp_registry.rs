//! 官方 MCP Registry 纯数据类型与托管转换函数（零 IO，无 `serde_json` 依赖，ADR-027 Phase 2b）。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::connectors::{normalize_url, ConnectorAuthKind};
use crate::extensions::{ManagedMcpServer, McpTargetScope, McpTransport};

/// 官方 MCP Registry 解析后的输入参数规格（Owned，可序列化缓存）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryInputSpec {
    pub key: String,
    pub label: String,
    pub placeholder: String,
    pub prefix: String,
    pub required: bool,
    pub secret: bool,
    pub hint: String,
}

/// 官方 MCP Registry `/v0.1/servers` 单条可运行服务条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryMcpEntry {
    pub id: String,
    pub default_name: String,
    pub title: String,
    pub publisher: String,
    pub description: String,
    pub version: String,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub repository: Option<String>,
    #[serde(default)]
    pub website: Option<String>,
    pub auth_kind: ConnectorAuthKind,
    pub transport: McpTransport,
    #[serde(default)]
    pub inputs: Vec<RegistryInputSpec>,
}

/// 官方 MCP Registry 搜索响应聚合（含本地缓存来源与降级错误信息）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistrySearchResult {
    pub query: String,
    #[serde(default)]
    pub items: Vec<RegistryMcpEntry>,
    #[serde(default)]
    pub from_cache: bool,
    #[serde(default)]
    pub fetched_at_ms: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
}

/// 在当前已托管 MCP 列表中查找与官方 Registry 条目匹配的服务。
pub fn find_matching_managed_for_registry<'a>(
    entry: &RegistryMcpEntry,
    managed: &'a [ManagedMcpServer],
) -> Option<&'a ManagedMcpServer> {
    managed.iter().find(|srv| {
        if srv.name.eq_ignore_ascii_case(&entry.default_name) {
            return true;
        }
        match (&entry.transport, &srv.transport) {
            (McpTransport::Http { url: p_url, .. }, McpTransport::Http { url: s_url, .. }) => {
                normalize_url(p_url).eq_ignore_ascii_case(normalize_url(s_url))
            }
            (
                McpTransport::Stdio {
                    command: p_cmd,
                    args: p_args,
                    ..
                },
                McpTransport::Stdio {
                    command: s_cmd,
                    args: s_args,
                    ..
                },
            ) => {
                p_cmd.eq_ignore_ascii_case(s_cmd.trim())
                    && p_args.len() == s_args.len()
                    && p_args
                        .iter()
                        .zip(s_args.iter())
                        .all(|(a, b)| a.trim() == b.trim())
            }
            _ => false,
        }
    })
}

/// 将官方 MCP Registry 条目与用户输入组装为可保存的 `ManagedMcpServer`。
pub fn build_managed_mcp_from_registry(
    entry: &RegistryMcpEntry,
    custom_name: &str,
    input_values: &[(String, String)],
    scope: McpTargetScope,
) -> Result<ManagedMcpServer, String> {
    let name = custom_name.trim();
    if name.is_empty() {
        return Err("请输入 MCP 服务名称".to_owned());
    }
    if name
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '\\')
    {
        return Err("服务名称不能包含空白、控制字符或路径分隔符".to_owned());
    }

    let mut extras = BTreeMap::new();
    for spec in &entry.inputs {
        let raw_val = input_values
            .iter()
            .find(|(k, _)| k == &spec.key)
            .map(|(_, v)| v.trim())
            .unwrap_or("");
        if raw_val.is_empty() {
            if spec.required {
                return Err(format!("请填写「{}」", spec.label));
            }
            continue;
        }
        let final_val = if !spec.prefix.is_empty()
            && !raw_val
                .to_ascii_lowercase()
                .starts_with(&spec.prefix.to_ascii_lowercase())
        {
            format!("{}{}", spec.prefix, raw_val)
        } else {
            raw_val.to_owned()
        };
        extras.insert(spec.key.clone(), final_val);
    }

    let transport = match &entry.transport {
        McpTransport::Http { url, headers } => {
            let mut merged = headers.clone();
            merged.extend(extras);
            McpTransport::Http {
                url: url.clone(),
                headers: merged,
            }
        }
        McpTransport::Stdio { command, args, env } => {
            let mut merged = env.clone();
            merged.extend(extras);
            McpTransport::Stdio {
                command: command.clone(),
                args: args.clone(),
                env: merged,
            }
        }
    };

    Ok(ManagedMcpServer {
        id: String::new(),
        name: name.to_owned(),
        enabled: true,
        transport,
        scope,
        source_label: Some("MCP Registry".to_owned()),
        updated_at_ms: 0,
    })
}
