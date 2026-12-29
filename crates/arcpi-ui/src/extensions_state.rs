//! 设置页「拓展（MCP & Skills）」UI 状态与弹窗状态类型。

use std::collections::BTreeMap;

use arcpi_contract::{
    ExtensionAgentTarget, ManagedMcpServer, McpOverview, McpTargetScope, McpTransport,
    SkillOverview,
};

use crate::input::TextFieldState;

/// 「拓展」页子标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtensionsSubTab {
    #[default]
    Mcp,
    Skills,
}

impl ExtensionsSubTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mcp => "MCP 服务",
            Self::Skills => "Skills",
        }
    }
}

/// 设置页「拓展」聚合瞬态状态（不持久化到 `ui_state`，由 `arcpi-core` 按需加载）。
#[derive(Debug, Clone)]
pub struct ExtensionsUiState {
    pub active_tab: ExtensionsSubTab,
    pub loaded: bool,
    pub mcp: McpOverview,
    pub skills: SkillOverview,
    pub project_mcp: Option<arcpi_contract::ProjectMcpReport>,
    pub probing_mcp_ids: std::collections::HashSet<String>,
    pub mcp_probe_results: std::collections::HashMap<String, arcpi_contract::McpProbeResult>,
    pub last_error: Option<String>,
    /// MCP / Skill 删除二次确认目标 `(is_mcp, id)`。
    pub confirm_delete: Option<(bool, String)>,
}

impl Default for ExtensionsUiState {
    fn default() -> Self {
        Self {
            active_tab: ExtensionsSubTab::Mcp,
            loaded: false,
            mcp: McpOverview::default(),
            skills: SkillOverview::default(),
            project_mcp: None,
            probing_mcp_ids: std::collections::HashSet::new(),
            mcp_probe_results: std::collections::HashMap::new(),
            last_error: None,
            confirm_delete: None,
        }
    }
}

/// 新建 / 编辑 MCP 服务弹窗状态。
#[derive(Debug, Clone)]
pub struct McpEditorModalState {
    /// 为空表示新建，非空表示编辑已有托管条目。
    pub id: String,
    pub is_http: bool,
    pub name: TextFieldState,
    pub command: TextFieldState,
    pub args: TextFieldState,
    pub env_text: TextFieldState,
    pub url: TextFieldState,
    pub headers_text: TextFieldState,
    pub scope: McpTargetScope,
    /// 当前聚焦字段序号（0=name, 1=command/url, 2=args/headers, 3=env）。
    pub focus: usize,
    pub error: Option<String>,
}

impl McpEditorModalState {
    pub fn new_stdio() -> Self {
        Self {
            id: String::new(),
            is_http: false,
            name: TextFieldState::new("例如：filesystem"),
            command: TextFieldState::new("例如：npx"),
            args: TextFieldState::new("空格分隔，例如：-y @modelcontextprotocol/server-filesystem"),
            env_text: TextFieldState::new("KEY=VALUE，多个用分号 ; 分隔（推荐 ${ENV_VAR}）"),
            url: TextFieldState::new("https://example.com/mcp"),
            headers_text: TextFieldState::new(
                "KEY=VALUE，多个用分号 ; 分隔（推荐 Bearer ${TOKEN}）",
            ),
            scope: McpTargetScope::All,
            focus: 0,
            error: None,
        }
    }

    pub fn from_existing(srv: &ManagedMcpServer) -> Self {
        let mut st = Self::new_stdio();
        st.id = srv.id.clone();
        st.name.set_value(srv.name.clone());
        st.scope = srv.scope.clone();
        match &srv.transport {
            McpTransport::Stdio { command, args, env } => {
                st.is_http = false;
                st.command.set_value(command.clone());
                st.args.set_value(args.join(" "));
                st.env_text.set_value(format_kv_pairs(env));
            }
            McpTransport::Http { url, headers } => {
                st.is_http = true;
                st.url.set_value(url.clone());
                st.headers_text.set_value(format_kv_pairs(headers));
            }
        }
        st
    }

    pub fn field_count(&self) -> usize {
        if self.is_http {
            3
        } else {
            4
        }
    }

    pub fn active_field(&self) -> &TextFieldState {
        if self.is_http {
            match self.focus {
                0 => &self.name,
                1 => &self.url,
                _ => &self.headers_text,
            }
        } else {
            match self.focus {
                0 => &self.name,
                1 => &self.command,
                2 => &self.args,
                _ => &self.env_text,
            }
        }
    }

    pub fn active_field_mut(&mut self) -> &mut TextFieldState {
        if self.is_http {
            match self.focus {
                0 => &mut self.name,
                1 => &mut self.url,
                _ => &mut self.headers_text,
            }
        } else {
            match self.focus {
                0 => &mut self.name,
                1 => &mut self.command,
                2 => &mut self.args,
                _ => &mut self.env_text,
            }
        }
    }

    pub fn build_server(&self) -> Result<ManagedMcpServer, String> {
        let name = self.name.value.trim().to_owned();
        if name.is_empty() {
            return Err("请输入 MCP 服务名称".to_owned());
        }
        let transport = if self.is_http {
            let url = self.url.value.trim().to_owned();
            if !(url.starts_with("http://") || url.starts_with("https://")) {
                return Err("URL 必须以 http:// 或 https:// 开头".to_owned());
            }
            let headers = parse_kv_pairs(&self.headers_text.value);
            McpTransport::Http { url, headers }
        } else {
            let command = self.command.value.trim().to_owned();
            if command.is_empty() {
                return Err("请输入 stdio 启动命令（command）".to_owned());
            }
            let args = self
                .args
                .value
                .split_whitespace()
                .map(str::to_owned)
                .collect();
            let env = parse_kv_pairs(&self.env_text.value);
            McpTransport::Stdio { command, args, env }
        };
        Ok(ManagedMcpServer {
            id: self.id.clone(),
            name,
            enabled: true,
            transport,
            scope: self.scope.clone(),
            source_label: if self.id.is_empty() {
                Some("手动添加".to_owned())
            } else {
                None
            },
            updated_at_ms: 0,
        })
    }
}

/// 粘贴 JSON 片段导入 MCP 弹窗状态。
#[derive(Debug, Clone)]
pub struct McpImportJsonModalState {
    pub json_input: TextFieldState,
    pub error: Option<String>,
}

impl Default for McpImportJsonModalState {
    fn default() -> Self {
        Self {
            json_input: TextFieldState::new(
                r#"粘贴 {"mcpServers": {...}} 或 {"servers": {...}} 片段"#,
            ),
            error: None,
        }
    }
}

/// 新建空白 Skill 弹窗状态。
#[derive(Debug, Clone)]
pub struct NewSkillModalState {
    pub name: TextFieldState,
    pub description: TextFieldState,
    pub focus: usize,
    pub error: Option<String>,
}

impl Default for NewSkillModalState {
    fn default() -> Self {
        Self {
            name: TextFieldState::new("例如：code-review"),
            description: TextFieldState::new("一句话描述该 Skill 的用途"),
            focus: 0,
            error: None,
        }
    }
}

impl NewSkillModalState {
    pub fn active_field(&self) -> &TextFieldState {
        if self.focus == 0 {
            &self.name
        } else {
            &self.description
        }
    }

    pub fn active_field_mut(&mut self) -> &mut TextFieldState {
        if self.focus == 0 {
            &mut self.name
        } else {
            &mut self.description
        }
    }
}

/// 循环切换目标 Agent 范围：`全部` -> `Claude` -> `Codex` -> `Pi` -> `全部`。
pub fn cycle_target_scope(current: &McpTargetScope) -> McpTargetScope {
    match current {
        McpTargetScope::All => McpTargetScope::Agents(vec![ExtensionAgentTarget::Claude]),
        McpTargetScope::Agents(list) if list.as_slice() == [ExtensionAgentTarget::Claude] => {
            McpTargetScope::Agents(vec![ExtensionAgentTarget::Codex])
        }
        McpTargetScope::Agents(list) if list.as_slice() == [ExtensionAgentTarget::Codex] => {
            McpTargetScope::Agents(vec![ExtensionAgentTarget::Pi])
        }
        _ => McpTargetScope::All,
    }
}

fn format_kv_pairs(map: &BTreeMap<String, String>) -> String {
    map.iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

fn parse_kv_pairs(raw: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for segment in raw.split([';', '\n']) {
        let trimmed = segment.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            if !key.is_empty() {
                out.insert(key.to_owned(), v.trim().to_owned());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{FmState, SettingsCategory};

    #[test]
    fn extensions_category_matches_mcp_and_skill_keywords() {
        let mut state = FmState::new();
        assert!(!SettingsCategory::Extensions.is_placeholder());
        state.settings.search.value = "mcp".to_owned();
        assert_eq!(
            state.settings.filtered_groups(),
            vec![vec![SettingsCategory::Extensions]]
        );
        state.settings.search.value = "skill".to_owned();
        assert_eq!(
            state.settings.filtered_groups(),
            vec![vec![SettingsCategory::Extensions]]
        );
    }

    #[test]
    fn cycle_target_scope_walks_all_agents() {
        let s1 = cycle_target_scope(&McpTargetScope::All);
        assert_eq!(
            s1,
            McpTargetScope::Agents(vec![ExtensionAgentTarget::Claude])
        );
        let s2 = cycle_target_scope(&s1);
        assert_eq!(
            s2,
            McpTargetScope::Agents(vec![ExtensionAgentTarget::Codex])
        );
        let s3 = cycle_target_scope(&s2);
        assert_eq!(s3, McpTargetScope::Agents(vec![ExtensionAgentTarget::Pi]));
        assert_eq!(cycle_target_scope(&s3), McpTargetScope::All);
    }
}
