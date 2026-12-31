//! 设置页「拓展（MCP & Skills）」UI 状态与弹窗状态类型。

use std::collections::BTreeMap;

use arcpi_contract::{
    build_managed_mcp_from_connector, build_managed_mcp_from_registry, ConnectorAuthKind,
    ConnectorCategory, ConnectorFilterKind, ExtensionAgentTarget, ManagedMcpServer,
    McpConnectorPreset, McpOverview, McpTargetScope, McpTransport, RegistryMcpEntry, SkillOverview,
};

use crate::input::TextFieldState;

/// 「拓展」页子标签。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtensionsSubTab {
    #[default]
    Mcp,
    Connectors,
    Skills,
}

impl ExtensionsSubTab {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Mcp => "MCP 服务",
            Self::Connectors => "连接器",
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
    pub mcp_oauth_states: std::collections::HashMap<String, arcpi_contract::McpOAuthState>,
    pub last_error: Option<String>,
    /// MCP / Skill 删除二次确认目标 `(is_mcp, id)`。
    pub confirm_delete: Option<(bool, String)>,
    pub connector_search: TextFieldState,
    pub connector_search_focused: bool,
    pub connector_category: Option<ConnectorCategory>,
    pub connector_filter: ConnectorFilterKind,
    pub registry_loading: bool,
    pub registry_last_query: String,
    pub registry_results: Vec<RegistryMcpEntry>,
    pub registry_from_cache: bool,
    pub registry_error: Option<String>,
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
            mcp_oauth_states: std::collections::HashMap::new(),
            last_error: None,
            confirm_delete: None,
            connector_search: TextFieldState::new("搜索连接器名称、服务商或关键词…"),
            connector_search_focused: false,
            connector_category: None,
            connector_filter: ConnectorFilterKind::All,
            registry_loading: false,
            registry_last_query: String::new(),
            registry_results: Vec::new(),
            registry_from_cache: false,
            registry_error: None,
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

/// 连接器安装向导的数据来源（内置精选或官方 MCP Registry）。
#[derive(Debug, Clone)]
pub enum ConnectorModalSource {
    Curated(&'static McpConnectorPreset),
    Registry(Box<RegistryMcpEntry>),
}

/// 连接器安装向导中单条输入项的展示元数据（Owned）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModalInputMeta {
    pub key: String,
    pub label: String,
    pub placeholder: String,
    pub required: bool,
    pub hint: String,
}

/// 从内置连接器预设或官方 MCP Registry 安装/连接的轻量向导弹窗状态。
#[derive(Debug, Clone)]
pub struct ConnectorInstallModalState {
    pub source: ConnectorModalSource,
    pub name: TextFieldState,
    pub inputs: Vec<(ModalInputMeta, TextFieldState)>,
    pub scope: McpTargetScope,
    pub probe_after_install: bool,
    pub oauth_after_install: bool,
    /// 当前聚焦字段序号（0=name, 1..=inputs.len()=inputs）。
    pub focus: usize,
    pub error: Option<String>,
}

impl ConnectorInstallModalState {
    pub fn from_preset(preset: &'static McpConnectorPreset, existing: &[ManagedMcpServer]) -> Self {
        let mut name = TextFieldState::new("例如：github");
        name.set_value(unique_connector_name(preset.default_name, existing));

        let inputs = preset
            .inputs
            .iter()
            .map(|spec| {
                let meta = ModalInputMeta {
                    key: spec.key.to_owned(),
                    label: spec.label.to_owned(),
                    placeholder: spec.placeholder.to_owned(),
                    required: spec.required,
                    hint: spec.hint.to_owned(),
                };
                (meta, TextFieldState::new(spec.placeholder))
            })
            .collect::<Vec<_>>();

        let has_required_secret = preset
            .inputs
            .iter()
            .any(|spec| spec.required && spec.secret);
        let probe_after_install = matches!(
            preset.auth_kind,
            ConnectorAuthKind::RemoteOpen
                | ConnectorAuthKind::RemoteLocalDesktop
                | ConnectorAuthKind::LocalStdio
        ) && !has_required_secret;
        let oauth_after_install =
            preset.auth_kind == ConnectorAuthKind::RemoteOAuth && preset.default_name != "github";

        Self {
            source: ConnectorModalSource::Curated(preset),
            name,
            inputs,
            scope: McpTargetScope::All,
            probe_after_install,
            oauth_after_install,
            focus: if has_required_secret { 1 } else { 0 },
            error: None,
        }
    }

    pub fn from_registry(entry: RegistryMcpEntry, existing: &[ManagedMcpServer]) -> Self {
        let mut name = TextFieldState::new("例如：my-mcp");
        name.set_value(unique_connector_name(&entry.default_name, existing));

        let inputs = entry
            .inputs
            .iter()
            .map(|spec| {
                let meta = ModalInputMeta {
                    key: spec.key.clone(),
                    label: spec.label.clone(),
                    placeholder: spec.placeholder.clone(),
                    required: spec.required,
                    hint: spec.hint.clone(),
                };
                (meta, TextFieldState::new(spec.placeholder.clone()))
            })
            .collect::<Vec<_>>();

        let has_required_secret = entry.inputs.iter().any(|spec| spec.required && spec.secret);
        let probe_after_install =
            entry.auth_kind == ConnectorAuthKind::LocalStdio && !has_required_secret;
        let oauth_after_install = entry.auth_kind == ConnectorAuthKind::RemoteOAuth;

        Self {
            source: ConnectorModalSource::Registry(Box::new(entry)),
            name,
            inputs,
            scope: McpTargetScope::All,
            probe_after_install,
            oauth_after_install,
            focus: if has_required_secret { 1 } else { 0 },
            error: None,
        }
    }

    pub fn curated_preset(&self) -> Option<&'static McpConnectorPreset> {
        match &self.source {
            ConnectorModalSource::Curated(p) => Some(*p),
            ConnectorModalSource::Registry(_) => None,
        }
    }

    pub fn title(&self) -> &str {
        match &self.source {
            ConnectorModalSource::Curated(p) => p.title,
            ConnectorModalSource::Registry(e) => &e.title,
        }
    }

    pub fn publisher(&self) -> &str {
        match &self.source {
            ConnectorModalSource::Curated(p) => p.publisher,
            ConnectorModalSource::Registry(e) => &e.publisher,
        }
    }

    pub fn official(&self) -> bool {
        matches!(
            &self.source,
            ConnectorModalSource::Curated(p) if p.official
        )
    }

    pub fn auth_kind(&self) -> ConnectorAuthKind {
        match &self.source {
            ConnectorModalSource::Curated(p) => p.auth_kind,
            ConnectorModalSource::Registry(e) => e.auth_kind,
        }
    }

    pub fn auth_note(&self) -> &'static str {
        match &self.source {
            ConnectorModalSource::Curated(p) => p.auth_note,
            ConnectorModalSource::Registry(e) => {
                if e.auth_kind.is_remote() {
                    "来自官方 MCP Registry（社区发布，未经 ArcPi 审核）。远程服务如需令牌请优先使用 ${ENV_VAR} 引用。"
                } else {
                    "来自官方 MCP Registry（社区发布，未经 ArcPi 审核）。将通过本机 npx / uvx 启动，添加前请核对包名与权限。"
                }
            }
        }
    }

    pub fn transport_summary(&self) -> String {
        match &self.source {
            ConnectorModalSource::Curated(p) => match p.transport {
                arcpi_contract::ConnectorTransportPreset::Http { url } => url.to_owned(),
                arcpi_contract::ConnectorTransportPreset::Stdio { command, args } => {
                    if args.is_empty() {
                        command.to_owned()
                    } else {
                        format!("{command} {}", args.join(" "))
                    }
                }
            },
            ConnectorModalSource::Registry(e) => e.transport.target_summary(),
        }
    }

    pub fn field_count(&self) -> usize {
        1 + self.inputs.len()
    }

    pub fn active_field(&self) -> &TextFieldState {
        if self.focus == 0 {
            &self.name
        } else {
            self.inputs
                .get(self.focus - 1)
                .map(|(_, field)| field)
                .unwrap_or(&self.name)
        }
    }

    pub fn active_field_mut(&mut self) -> &mut TextFieldState {
        if self.focus == 0 {
            &mut self.name
        } else {
            self.inputs
                .get_mut(self.focus - 1)
                .map(|(_, field)| field)
                .unwrap_or(&mut self.name)
        }
    }

    pub fn build_server(&self) -> Result<ManagedMcpServer, String> {
        let values: Vec<(String, String)> = self
            .inputs
            .iter()
            .map(|(spec, field)| (spec.key.clone(), field.value.clone()))
            .collect();
        match &self.source {
            ConnectorModalSource::Curated(preset) => build_managed_mcp_from_connector(
                preset,
                &self.name.value,
                &values,
                self.scope.clone(),
            ),
            ConnectorModalSource::Registry(entry) => build_managed_mcp_from_registry(
                entry,
                &self.name.value,
                &values,
                self.scope.clone(),
            ),
        }
    }
}

fn unique_connector_name(base: &str, existing: &[ManagedMcpServer]) -> String {
    if !existing
        .iter()
        .any(|srv| srv.name.eq_ignore_ascii_case(base))
    {
        return base.to_owned();
    }
    for idx in 2..1000 {
        let candidate = format!("{base}-{idx}");
        if !existing
            .iter()
            .any(|srv| srv.name.eq_ignore_ascii_case(&candidate))
        {
            return candidate;
        }
    }
    format!("{base}-copy")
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
    use crate::fm_state::SettingsCategory;

    #[test]
    fn extensions_category_matches_mcp_and_skill_keywords() {
        assert!(SettingsCategory::Extensions.is_placeholder());
        assert!(!SettingsCategory::GROUPS
            .into_iter()
            .flatten()
            .any(|c| *c == SettingsCategory::Extensions));
        assert!(SettingsCategory::Extensions.keywords().contains("mcp"));
        assert!(SettingsCategory::Extensions.keywords().contains("skill"));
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

    #[test]
    fn connector_install_modal_dedupes_name_validates_and_builds() {
        let github =
            arcpi_contract::curated_connector_by_id("io.github.github/github-mcp-server").unwrap();
        let existing = vec![ManagedMcpServer {
            id: "1".to_owned(),
            name: "github".to_owned(),
            enabled: true,
            transport: McpTransport::Http {
                url: "https://api.githubcopilot.com/mcp/".to_owned(),
                headers: BTreeMap::new(),
            },
            scope: McpTargetScope::All,
            source_label: None,
            updated_at_ms: 0,
        }];
        let modal = ConnectorInstallModalState::from_preset(github, &existing);
        assert_eq!(modal.name.value, "github-2");
        assert!(!modal.probe_after_install);
        assert_eq!(modal.field_count(), 2);

        let firecrawl =
            arcpi_contract::curated_connector_by_id("io.github.firecrawl/firecrawl-mcp-server")
                .unwrap();
        let mut fc_modal = ConnectorInstallModalState::from_preset(firecrawl, &[]);
        assert_eq!(fc_modal.focus, 1);
        assert!(!fc_modal.probe_after_install);
        assert!(fc_modal.build_server().is_err());

        fc_modal.inputs[0].1.set_value("${FIRECRAWL_API_KEY}");
        let srv = fc_modal.build_server().unwrap();
        match srv.transport {
            McpTransport::Http { headers, .. } => {
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some("Bearer ${FIRECRAWL_API_KEY}")
                );
            }
            _ => panic!("expected http"),
        }
    }

    #[test]
    fn connector_install_modal_supports_registry_entry() {
        let entry = RegistryMcpEntry {
            id: "io.github.acme/sample-mcp".to_owned(),
            default_name: "sample".to_owned(),
            title: "Sample".to_owned(),
            publisher: "acme".to_owned(),
            description: "desc".to_owned(),
            version: "1.0.0".to_owned(),
            updated_at: None,
            repository: None,
            website: None,
            auth_kind: ConnectorAuthKind::LocalStdio,
            transport: McpTransport::Stdio {
                command: "npx".to_owned(),
                args: vec!["-y".to_owned(), "@acme/sample@1.0.0".to_owned()],
                env: BTreeMap::new(),
            },
            inputs: Vec::new(),
        };
        let modal = ConnectorInstallModalState::from_registry(entry, &[]);
        assert_eq!(modal.title(), "Sample");
        assert_eq!(modal.publisher(), "acme");
        assert!(!modal.official());
        assert!(modal.probe_after_install);
        assert!(modal.curated_preset().is_none());
        let built = modal.build_server().unwrap();
        assert_eq!(built.source_label.as_deref(), Some("MCP Registry"));
    }
}
