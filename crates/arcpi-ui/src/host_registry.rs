//! 统一多端主机注册视图（Plan A Stage 1）：
//! 把本机 Windows、WSL 各发行版与未来远程主机收敛为同构 `HostNode`，
//! 为侧边栏顶部主机切换器、各端独立 Agent 摘要与非本机微标提供纯函数数据源。

use std::collections::HashSet;

use arcpi_contract::AgentKind;
use arcpi_kit::OsBrandIcon;

use crate::fm_state::{FmState, HostKind, HostProject, PaneTab};

/// 侧边栏当前选中的主机过滤条件。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum HostFilter {
    #[default]
    All,
    Local,
    WslAll,
    WslDistro(String),
    Remote(String),
}

/// 主机当前连接/探测状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostConnectionStatus {
    Online,
    Connecting,
    Offline,
}

/// 单台主机上的单个 Agent 可用性摘要（各端完全独立）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostAgentSummary {
    pub kind: &'static str,
    pub label: &'static str,
    pub available: bool,
    pub version: Option<String>,
}

/// 统一主机节点视图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostNode {
    pub id: String,
    pub filter: HostFilter,
    pub host_kind: HostKind,
    pub wsl_distro: Option<String>,
    pub label: String,
    pub subtitle: String,
    pub brand: Option<OsBrandIcon>,
    pub status: HostConnectionStatus,
    pub running_sessions: usize,
    pub session_count: usize,
    pub project_count: usize,
    pub agents: Vec<HostAgentSummary>,
    pub probed: bool,
}

#[cfg(test)]
fn short_version(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.len() <= 14 {
        trimmed.to_owned()
    } else {
        trimmed.chars().take(12).collect::<String>() + "…"
    }
}

fn count_running_for_projects(fm: &FmState, projects: &[&HostProject]) -> usize {
    let mut running = 0usize;
    for proj in projects {
        for sess in &proj.sessions {
            let key = match sess.db_session_id.as_ref() {
                Some(db_id) => db_id.as_str().to_owned(),
                None => format!("{}/{}", proj.name, sess.title),
            };
            if fm
                .chat_threads
                .get(&key)
                .is_some_and(|thread| thread.is_streaming)
            {
                running += 1;
            }
        }
    }
    running
}

fn local_agent_summaries(fm: &FmState) -> Vec<HostAgentSummary> {
    [
        (AgentKind::Claude, "claude", "Claude"),
        (AgentKind::Codex, "codex", "Codex"),
        (AgentKind::Pi, "pi", "Pi"),
    ]
    .into_iter()
    .map(|(agent_kind, kind, label)| {
        let version = fm
            .profiles
            .iter()
            .filter(|p| p.kind == agent_kind)
            .find_map(|p| {
                p.detected_version
                    .as_deref()
                    .map(str::trim)
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
            });
        let available = version.is_some();
        HostAgentSummary {
            kind,
            label,
            available,
            version,
        }
    })
    .collect()
}

fn wsl_agent_summaries(fm: &FmState, distro: &str) -> (Vec<HostAgentSummary>, bool) {
    let Some(map) = fm.wsl_agent_versions.get(distro) else {
        return (Vec::new(), false);
    };
    let agents = [("claude", "Claude"), ("codex", "Codex"), ("pi", "Pi")]
        .into_iter()
        .map(|(kind, label)| {
            let raw = map.get(kind).map(String::as_str).map(str::trim);
            let version = raw
                .filter(|v| !v.is_empty() && *v != "未安装" && *v != "检测失败")
                .map(str::to_owned);
            let available = version.is_some();
            HostAgentSummary {
                kind,
                label,
                available,
                version,
            }
        })
        .collect();
    (agents, true)
}

/// 从当前 `FmState` 构造统一的主机节点列表（本机固定首位，随后为去重后的 WSL 发行版）。
pub fn build_host_nodes(fm: &FmState) -> Vec<HostNode> {
    let mut nodes = Vec::new();

    let local_projects: Vec<&HostProject> = fm
        .host_projects
        .iter()
        .filter(|p| !p.archived && p.remote_host_id.is_none() && p.host == HostKind::ThisPc)
        .collect();
    let local_agents = local_agent_summaries(fm);
    let local_probed = local_agents.iter().any(|a| a.available);
    nodes.push(HostNode {
        id: "local".to_owned(),
        filter: HostFilter::Local,
        host_kind: HostKind::ThisPc,
        wsl_distro: None,
        label: "本机".to_owned(),
        subtitle: "Windows".to_owned(),
        brand: Some(OsBrandIcon::Windows),
        status: HostConnectionStatus::Online,
        running_sessions: count_running_for_projects(fm, &local_projects),
        session_count: local_projects
            .iter()
            .map(|p| p.sessions.iter().filter(|s| !s.archived).count())
            .sum(),
        project_count: local_projects.len(),
        agents: local_agents,
        probed: local_probed,
    });

    // 始终保留原生 WSL 发行版节点，保持完整交互逻辑；本地 `arcpi-hostd` 在线时仅标注加速状态。
    let has_online_wsl_hostd = online_local_wsl_hostd_id(fm).is_some();
    let mut seen: HashSet<String> = HashSet::new();
    let mut distros: Vec<(String, bool)> = Vec::new();
    for info in &fm.wsl_distros {
        let name = info.name.trim();
        if !name.is_empty() && seen.insert(name.to_ascii_lowercase()) {
            distros.push((name.to_owned(), info.is_default));
        }
    }
    for proj in &fm.host_projects {
        if proj.host == HostKind::Wsl {
            if let Some(parsed) = arcpi_contract::parse_wsl_unc_path(&proj.path) {
                let name = parsed.distro.trim();
                if !name.is_empty() && seen.insert(name.to_ascii_lowercase()) {
                    distros.push((name.to_owned(), false));
                }
            }
        }
    }

    for (distro, is_default) in distros {
        let distro_projects: Vec<&HostProject> = fm
            .host_projects
            .iter()
            .filter(|p| {
                !p.archived
                    && p.remote_host_id.is_none()
                    && p.host == HostKind::Wsl
                    && arcpi_contract::parse_wsl_unc_path(&p.path)
                        .is_some_and(|parsed| parsed.distro.eq_ignore_ascii_case(&distro))
            })
            .collect();
        let (agents, probed) = wsl_agent_summaries(fm, &distro);
        let probing = fm.wsl_probing_distros.contains(&distro);
        let status = if probing {
            HostConnectionStatus::Connecting
        } else {
            HostConnectionStatus::Online
        };
        let subtitle = if has_online_wsl_hostd && !probing {
            "WSL 2 · 守护进程已加速".to_owned()
        } else if is_default {
            "默认发行版".to_owned()
        } else {
            "WSL 2".to_owned()
        };
        nodes.push(HostNode {
            id: format!("wsl:{distro}"),
            filter: HostFilter::WslDistro(distro.clone()),
            host_kind: HostKind::Wsl,
            wsl_distro: Some(distro.clone()),
            label: format!("WSL · {distro}"),
            subtitle,
            brand: Some(OsBrandIcon::Linux),
            status,
            running_sessions: count_running_for_projects(fm, &distro_projects),
            session_count: distro_projects
                .iter()
                .map(|p| p.sessions.iter().filter(|s| !s.archived).count())
                .sum(),
            project_count: distro_projects.len(),
            agents,
            probed,
        });
    }

    for peer in &fm.remote_peers {
        // 本机 WSL `arcpi-hostd` 仅作为底层加速通道，不额外生成重复主机项。
        if is_local_wsl_hostd_peer(peer) {
            continue;
        }
        let brand = match peer.record.os.trim().to_ascii_lowercase().as_str() {
            "windows" => Some(OsBrandIcon::Windows),
            "linux" => Some(OsBrandIcon::Linux),
            _ => None,
        };
        let status = match peer.status {
            arcpi_host::RemotePeerStatus::Online => HostConnectionStatus::Online,
            arcpi_host::RemotePeerStatus::Connecting => HostConnectionStatus::Connecting,
            arcpi_host::RemotePeerStatus::Offline => HostConnectionStatus::Offline,
        };
        let subtitle = match peer.record.os.trim() {
            "macos" => "macOS".to_owned(),
            "windows" => "Windows".to_owned(),
            "linux" => "Linux".to_owned(),
            other if !other.is_empty() => other.to_owned(),
            _ => "远程主机".to_owned(),
        };
        nodes.push(HostNode {
            id: format!("remote:{}", peer.record.host_id),
            filter: HostFilter::Remote(peer.record.host_id.clone()),
            host_kind: HostKind::ThisPc,
            wsl_distro: None,
            label: peer.record.name.clone(),
            subtitle,
            brand,
            status,
            running_sessions: peer.running_sessions,
            session_count: peer.sessions.len(),
            project_count: peer.spaces.len(),
            agents: Vec::new(),
            probed: peer.status == arcpi_host::RemotePeerStatus::Online,
        });
    }

    nodes
}

/// 生成主机下拉菜单第二行的精简摘要（仅显示连接方式与会话数量）。
pub fn format_host_connection_summary(node: &HostNode) -> String {
    let conn = match (&node.filter, node.host_kind) {
        (HostFilter::Remote(_), _) => "远程连接",
        (_, HostKind::ThisPc) => "本地直连",
        (_, HostKind::Wsl) => "WSL 2",
    };
    if node.running_sessions > 0 {
        format!(
            "{conn} · {} 个会话 · {} 运行中",
            node.session_count, node.running_sessions
        )
    } else {
        format!("{conn} · {} 个会话", node.session_count)
    }
}

/// 生成主机切换器菜单/Tooltip 的 Agent 摘要文案。
#[cfg(test)]
pub fn format_host_agents_line(node: &HostNode) -> String {
    if node.status == HostConnectionStatus::Connecting {
        return "正在探测可用 Agent…".to_owned();
    }
    if !node.probed {
        return "未探测 · 点击切换或刷新检测 Agent".to_owned();
    }
    let parts: Vec<String> = node
        .agents
        .iter()
        .filter(|a| a.available)
        .map(|a| match a.version.as_deref() {
            Some(ver) => format!("{} {}", a.label, short_version(ver)),
            None => a.label.to_owned(),
        })
        .collect();
    if parts.is_empty() {
        "未检测到可用 Agent".to_owned()
    } else {
        parts.join(" · ")
    }
}

/// 计算侧边栏顶部主机切换器胶囊当前显示的 `(品牌图标, 标题, 运行中任务数)`。
#[cfg(test)]
pub fn active_host_pill(
    filter: &HostFilter,
    nodes: &[HostNode],
) -> (Option<OsBrandIcon>, String, usize) {
    match filter {
        HostFilter::All => {
            let running = nodes.iter().map(|n| n.running_sessions).sum();
            (None, "全部主机".to_owned(), running)
        }
        HostFilter::WslAll => {
            let running = nodes
                .iter()
                .filter(|n| n.host_kind == HostKind::Wsl)
                .map(|n| n.running_sessions)
                .sum();
            (Some(OsBrandIcon::Linux), "全部 WSL".to_owned(), running)
        }
        HostFilter::Local | HostFilter::WslDistro(_) | HostFilter::Remote(_) => {
            if let Some(node) = nodes.iter().find(|n| &n.filter == filter) {
                (node.brand, node.label.clone(), node.running_sessions)
            } else {
                match filter {
                    HostFilter::Local => (Some(OsBrandIcon::Windows), "本机".to_owned(), 0),
                    HostFilter::WslDistro(d) => (Some(OsBrandIcon::Linux), format!("WSL · {d}"), 0),
                    HostFilter::Remote(id) => (None, format!("远程 · {id}"), 0),
                    _ => (None, "全部主机".to_owned(), 0),
                }
            }
        }
    }
}

/// 判断侧边栏中的某个 `HostKind` 分组在当前过滤条件下是否可见。
pub fn host_section_visible(filter: &HostFilter, host: HostKind) -> bool {
    match filter {
        HostFilter::All => true,
        HostFilter::Local => host == HostKind::ThisPc,
        HostFilter::WslAll | HostFilter::WslDistro(_) => host == HostKind::Wsl,
        HostFilter::Remote(_) => false,
    }
}

/// 判断单个项目是否匹配当前主机过滤条件。
pub fn project_matches_host_filter(filter: &HostFilter, project: &HostProject) -> bool {
    match filter {
        HostFilter::All => true,
        HostFilter::Local => project.remote_host_id.is_none() && project.host == HostKind::ThisPc,
        HostFilter::WslAll => project.remote_host_id.is_none() && project.host == HostKind::Wsl,
        HostFilter::WslDistro(distro) => {
            project.remote_host_id.is_none()
                && project.host == HostKind::Wsl
                && arcpi_contract::parse_wsl_unc_path(&project.path)
                    .is_some_and(|parsed| parsed.distro.eq_ignore_ascii_case(distro))
        }
        HostFilter::Remote(id) => project.remote_host_id.as_deref() == Some(id.as_str()),
    }
}

/// 分段胶囊上显示的极短主机名（保持在 248px 侧边栏内一行排下）。
#[cfg(test)]
pub fn short_host_segment_label(node: &HostNode) -> String {
    match node.host_kind {
        HostKind::ThisPc => "本机".to_owned(),
        HostKind::Wsl => node.wsl_distro.clone().unwrap_or_else(|| "WSL".to_owned()),
    }
}

/// 返回某个主机分组标题行右侧要展示的独立可用 Agent 名称列表与悬停 Tooltip 文案。
#[cfg(test)]
pub fn host_header_agent_summary(fm: &FmState, host: HostKind) -> (Vec<&'static str>, String) {
    let nodes = build_host_nodes(fm);
    let node = match host {
        HostKind::ThisPc => nodes.iter().find(|n| n.host_kind == HostKind::ThisPc),
        HostKind::Wsl => {
            let preferred = match &fm.sidebar_host_filter {
                HostFilter::WslDistro(d) => Some(d.as_str()),
                _ => fm.wsl_selected_distro.as_deref(),
            };
            preferred
                .and_then(|d| {
                    nodes.iter().find(|n| {
                        n.host_kind == HostKind::Wsl
                            && n.wsl_distro
                                .as_deref()
                                .is_some_and(|nd| nd.eq_ignore_ascii_case(d))
                    })
                })
                .or_else(|| nodes.iter().find(|n| n.host_kind == HostKind::Wsl))
        }
    };
    let Some(node) = node else {
        return (Vec::new(), String::new());
    };
    let labels = node
        .agents
        .iter()
        .filter(|a| a.available)
        .map(|a| match a.kind {
            "claude" => "Claude Code",
            "codex" => "Codex",
            "pi" => "Pi",
            other => other,
        })
        .collect();
    let tip = format!("{} · {}", node.label, format_host_agents_line(node));
    (labels, tip)
}

/// 构造远端主机代理会话的全局唯一线程键（与本机、WSL2 命名空间彻底隔离）。
pub fn remote_chat_key(host_id: &str, session_id: &str) -> String {
    format!("remote:{host_id}:{session_id}")
}

/// 解析远端代理会话线程键，返回 `(host_id, session_id)`。
pub fn parse_remote_chat_key(key: &str) -> Option<(&str, &str)> {
    let rest = key.strip_prefix("remote:")?;
    let (host_id, session_id) = rest.split_once(':')?;
    if host_id.is_empty() || session_id.is_empty() {
        return None;
    }
    Some((host_id, session_id))
}

/// 判断远端节点是否为本机 WSL `arcpi-hostd` 守护进程。
pub fn is_local_wsl_hostd_peer(peer: &arcpi_host::RemotePeerView) -> bool {
    if peer.record.host_id.starts_with("wsl-hostd-pending:") {
        return true;
    }
    peer.record.os.eq_ignore_ascii_case("linux")
        && (peer
            .record
            .addresses
            .iter()
            .any(|a| a.starts_with("127.0.0.1:"))
            || peer.record.name.starts_with("WSL"))
}

/// 返回首个在线的本机 WSL `arcpi-hostd` 主机 ID（用于无缝接管旧 WSL 区块并去重）。
pub fn online_local_wsl_hostd_id(fm: &FmState) -> Option<String> {
    fm.remote_peers
        .iter()
        .find(|p| p.status == arcpi_host::RemotePeerStatus::Online && is_local_wsl_hostd_peer(p))
        .map(|p| p.record.host_id.clone())
}

/// 判断某个远端主机分组在当前侧栏筛选条件下是否可见（本机 WSL 始终归口在原生 `WSL` 区块）。
pub fn remote_peer_section_visible(filter: &HostFilter, peer: &arcpi_host::RemotePeerView) -> bool {
    if is_local_wsl_hostd_peer(peer) {
        return false;
    }
    match filter {
        HostFilter::All => true,
        HostFilter::Remote(id) => id == &peer.record.host_id,
        HostFilter::Local | HostFilter::WslAll | HostFilter::WslDistro(_) => false,
    }
}

/// 计算顶部会话标签的非本机微标；本机会话与非对话标签返回 `None`（保持本机零噪音）。
/// 品牌图标为 `None` 时表示通用/macOS 远端主机（UI 侧渲染 `Globe` 图标）。
pub fn tab_host_micro_badge(fm: &FmState, tab: &PaneTab) -> Option<(Option<OsBrandIcon>, String)> {
    tab.agent.as_ref()?;
    if let Some((host_id, _)) = parse_remote_chat_key(tab.chat_key()) {
        let peer = fm.remote_peers.iter().find(|p| p.record.host_id == host_id);
        let (brand, label) = match peer {
            Some(p) => {
                let brand = match p.record.os.trim().to_ascii_lowercase().as_str() {
                    "windows" => Some(OsBrandIcon::Windows),
                    "linux" => Some(OsBrandIcon::Linux),
                    _ => None,
                };
                (brand, p.record.name.clone())
            }
            None => (None, "远程".to_owned()),
        };
        return Some((brand, label));
    }
    if let Some(parsed) = arcpi_contract::parse_wsl_unc_path(&tab.path) {
        return Some((Some(OsBrandIcon::Linux), parsed.distro));
    }
    let prefix = tab.path.split_once('/').map(|(p, _)| p);
    let rprefix = tab.path.rsplit_once('/').map(|(p, _)| p);
    let project = fm.host_projects.iter().find(|p| {
        p.name == tab.path
            || p.path == tab.path
            || prefix == Some(p.name.as_str())
            || rprefix == Some(p.name.as_str())
    })?;
    match project.host {
        HostKind::ThisPc => None,
        HostKind::Wsl => {
            let label = arcpi_contract::parse_wsl_unc_path(&project.path)
                .map(|p| p.distro)
                .unwrap_or_else(|| "WSL".to_owned());
            Some((Some(OsBrandIcon::Linux), label))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{ChatThread, ProjectSession, SessionSortMode};
    use arcpi_contract::{PermissionMode, ProfileId, WslDistroInfo, WslDistroState};
    use arcpi_core::AgentProfileRecord;
    use std::collections::BTreeMap;

    fn sample_profile(id: &str, kind: AgentKind, version: Option<&str>) -> AgentProfileRecord {
        let name = match kind {
            AgentKind::Claude => "claude",
            AgentKind::Codex => "codex",
            AgentKind::Pi => "pi",
        };
        AgentProfileRecord {
            id: ProfileId::from_raw(id),
            kind,
            name: name.to_owned(),
            executable: name.to_owned(),
            default_model: None,
            permission_mode: PermissionMode::Manual,
            extra_args: Vec::new(),
            detected_version: version.map(str::to_owned),
            last_verified_at: None,
            created_at: 0,
            updated_at: 0,
        }
    }

    fn sample_project(id: u64, name: &str, path: &str, host: HostKind) -> HostProject {
        HostProject {
            id,
            host,
            name: name.to_owned(),
            path: path.to_owned(),
            updated_rank: 1,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![ProjectSession {
                id: id * 10,
                title: "S1".to_owned(),
                agent: "Claude Code".to_owned(),
                created_rank: 1,
                active_rank: 1,
                pinned: false,
                archived: false,
                db_session_id: None,
            }],
        }
    }

    #[test]
    fn host_nodes_keep_local_and_wsl_agents_isolated() {
        let mut fm = FmState::new();
        fm.profiles = vec![
            sample_profile("p1", AgentKind::Claude, Some("2.1.0")),
            sample_profile("p2", AgentKind::Codex, None),
        ];
        fm.host_projects = vec![
            sample_project(1, "local-app", r"E:\work\local-app", HostKind::ThisPc),
            sample_project(
                2,
                "wsl-app",
                r"\\wsl.localhost\Ubuntu\home\dev\app",
                HostKind::Wsl,
            ),
        ];
        fm.wsl_distros = vec![WslDistroInfo {
            name: "Ubuntu".to_owned(),
            state: WslDistroState::Running,
            version: 2,
            is_default: true,
        }];
        let mut ubuntu_agents = BTreeMap::new();
        ubuntu_agents.insert("claude".to_owned(), "未安装".to_owned());
        ubuntu_agents.insert("pi".to_owned(), "0.9.1".to_owned());
        fm.wsl_agent_versions
            .insert("Ubuntu".to_owned(), ubuntu_agents);

        let mut running_thread = ChatThread::sample_for("");
        running_thread.agent_label = "Pi".to_owned();
        running_thread.is_streaming = true;
        fm.chat_threads
            .insert("wsl-app/S1".to_owned(), running_thread);

        let nodes = build_host_nodes(&fm);
        assert_eq!(nodes.len(), 2);

        let local = &nodes[0];
        assert_eq!(local.filter, HostFilter::Local);
        assert_eq!(local.running_sessions, 0);
        assert_eq!(format_host_agents_line(local), "Claude 2.1.0");

        let ubuntu = &nodes[1];
        assert_eq!(ubuntu.filter, HostFilter::WslDistro("Ubuntu".to_owned()));
        assert_eq!(ubuntu.running_sessions, 1);
        assert_eq!(format_host_agents_line(ubuntu), "Pi 0.9.1");

        assert_eq!(
            active_host_pill(&HostFilter::All, &nodes),
            (None, "全部主机".to_owned(), 1)
        );
        assert_eq!(
            active_host_pill(&HostFilter::WslDistro("Ubuntu".to_owned()), &nodes),
            (Some(OsBrandIcon::Linux), "WSL · Ubuntu".to_owned(), 1)
        );
    }

    #[test]
    fn host_filters_and_tab_badges_keep_local_quiet() {
        let mut fm = FmState::new();
        let local_proj = sample_project(1, "local-app", r"E:\work\local-app", HostKind::ThisPc);
        let ubuntu_proj = sample_project(
            2,
            "ubuntu-app",
            r"\\wsl.localhost\Ubuntu\home\dev\app",
            HostKind::Wsl,
        );
        let debian_proj = sample_project(
            3,
            "debian-app",
            r"\\wsl.localhost\Debian\home\dev\app",
            HostKind::Wsl,
        );
        fm.host_projects = vec![local_proj.clone(), ubuntu_proj.clone(), debian_proj.clone()];

        assert!(host_section_visible(&HostFilter::All, HostKind::ThisPc));
        assert!(host_section_visible(&HostFilter::All, HostKind::Wsl));
        assert!(host_section_visible(&HostFilter::Local, HostKind::ThisPc));
        assert!(!host_section_visible(&HostFilter::Local, HostKind::Wsl));
        assert!(!host_section_visible(
            &HostFilter::WslDistro("Ubuntu".to_owned()),
            HostKind::ThisPc
        ));
        assert!(host_section_visible(
            &HostFilter::WslDistro("Ubuntu".to_owned()),
            HostKind::Wsl
        ));

        let f_ubuntu = HostFilter::WslDistro("Ubuntu".to_owned());
        assert!(!project_matches_host_filter(&f_ubuntu, &local_proj));
        assert!(project_matches_host_filter(&f_ubuntu, &ubuntu_proj));
        assert!(!project_matches_host_filter(&f_ubuntu, &debian_proj));

        let local_tab = PaneTab::new_session(1, "local-app", "HI", "Claude Code");
        let wsl_tab = PaneTab::new_session(2, "ubuntu-app", "HI", "Pi");
        let home_tab = PaneTab::new(3, "主页");
        assert!(tab_host_micro_badge(&fm, &local_tab).is_none());
        assert!(tab_host_micro_badge(&fm, &home_tab).is_none());
        assert_eq!(
            tab_host_micro_badge(&fm, &wsl_tab),
            Some((Some(OsBrandIcon::Linux), "Ubuntu".to_owned()))
        );
    }

    #[test]
    fn segment_labels_and_header_agent_summaries_stay_isolated() {
        let mut fm = FmState::new();
        fm.profiles = vec![sample_profile("p1", AgentKind::Claude, Some("2.1.0"))];
        fm.host_projects = vec![
            sample_project(1, "local-app", r"E:\work\local-app", HostKind::ThisPc),
            sample_project(
                2,
                "ubuntu-app",
                r"\\wsl.localhost\Ubuntu\home\dev\app",
                HostKind::Wsl,
            ),
        ];
        let mut wsl_agents = BTreeMap::new();
        wsl_agents.insert("claude".to_owned(), "未安装".to_owned());
        wsl_agents.insert("codex".to_owned(), "1.2.3".to_owned());
        wsl_agents.insert("pi".to_owned(), "0.9.1".to_owned());
        fm.wsl_agent_versions
            .insert("Ubuntu".to_owned(), wsl_agents);

        let nodes = build_host_nodes(&fm);
        assert_eq!(short_host_segment_label(&nodes[0]), "本机");
        assert_eq!(short_host_segment_label(&nodes[1]), "Ubuntu");

        let (local_agents, local_tip) = host_header_agent_summary(&fm, HostKind::ThisPc);
        assert_eq!(local_agents, vec!["Claude Code"]);
        assert!(local_tip.contains("Claude 2.1.0"));

        let (wsl_header_agents, wsl_tip) = host_header_agent_summary(&fm, HostKind::Wsl);
        assert_eq!(wsl_header_agents, vec!["Codex", "Pi"]);
        assert!(wsl_tip.contains("Ubuntu") && wsl_tip.contains("Codex 1.2.3"));
        assert_eq!(
            format_host_connection_summary(&nodes[0]),
            "本地直连 · 1 个会话"
        );
        assert_eq!(
            format_host_connection_summary(&nodes[1]),
            "WSL 2 · 1 个会话"
        );
    }

    #[test]
    fn remote_peers_appear_in_host_nodes_with_status_and_os_icon() {
        let mut fm = FmState::new();
        fm.remote_peers = vec![
            arcpi_host::RemotePeerView {
                record: arcpi_host::RemotePeerRecord {
                    host_id: "mac-1".to_owned(),
                    name: "MacBook-Pro".to_owned(),
                    os: "macos".to_owned(),
                    arch: "aarch64".to_owned(),
                    public_key: "pk-mac".to_owned(),
                    addresses: vec!["192.168.1.30:4567".to_owned()],
                    relay_url: None,
                },
                status: arcpi_host::RemotePeerStatus::Online,
                connected_addr: Some("192.168.1.30:4567".to_owned()),
                last_error: None,
                spaces: vec![arcpi_host::RemotePeerSpaceView {
                    id: "sp-1".to_owned(),
                    name: "ios".to_owned(),
                    root_path: "/Users/dev/ios".to_owned(),
                }],
                sessions: vec![arcpi_host::RemotePeerSessionView {
                    id: "s-1".to_owned(),
                    space_id: "sp-1".to_owned(),
                    title: "修复编译".to_owned(),
                    agent_kind: "claude".to_owned(),
                    status: "running".to_owned(),
                    updated_at_ms: 1,
                }],
                running_sessions: 1,
            },
            arcpi_host::RemotePeerView {
                record: arcpi_host::RemotePeerRecord {
                    host_id: "win-2".to_owned(),
                    name: "Office-Win".to_owned(),
                    os: "windows".to_owned(),
                    arch: "x86_64".to_owned(),
                    public_key: "pk-win".to_owned(),
                    addresses: vec!["100.64.0.9:4567".to_owned()],
                    relay_url: None,
                },
                status: arcpi_host::RemotePeerStatus::Connecting,
                connected_addr: None,
                last_error: None,
                spaces: Vec::new(),
                sessions: Vec::new(),
                running_sessions: 0,
            },
        ];

        let nodes = build_host_nodes(&fm);
        let mac = nodes
            .iter()
            .find(|n| n.id == "remote:mac-1")
            .expect("mac node");
        assert_eq!(mac.label, "MacBook-Pro");
        assert_eq!(mac.brand, None);
        assert_eq!(mac.status, HostConnectionStatus::Online);
        assert_eq!(mac.session_count, 1);
        assert_eq!(mac.running_sessions, 1);
        assert_eq!(
            format_host_connection_summary(mac),
            "远程连接 · 1 个会话 · 1 运行中"
        );

        let win = nodes
            .iter()
            .find(|n| n.id == "remote:win-2")
            .expect("win node");
        assert_eq!(win.brand, Some(OsBrandIcon::Windows));
        assert_eq!(win.status, HostConnectionStatus::Connecting);
    }

    #[test]
    fn remote_chat_key_roundtrips_and_filters_sections() {
        let key = remote_chat_key("mac-1", "sess-42");
        assert_eq!(key, "remote:mac-1:sess-42");
        assert_eq!(parse_remote_chat_key(&key), Some(("mac-1", "sess-42")));
        assert_eq!(parse_remote_chat_key("arcpi/本地会话"), None);
        assert_eq!(parse_remote_chat_key("remote::sess"), None);
        assert_eq!(parse_remote_chat_key("remote:mac:"), None);

        let mac_peer = arcpi_host::RemotePeerView {
            record: arcpi_host::RemotePeerRecord {
                host_id: "mac-1".to_owned(),
                name: "MacBook".to_owned(),
                os: "macos".to_owned(),
                arch: "aarch64".to_owned(),
                public_key: "pk".to_owned(),
                addresses: vec!["192.168.1.2:4567".to_owned()],
                relay_url: None,
            },
            status: arcpi_host::RemotePeerStatus::Online,
            connected_addr: None,
            last_error: None,
            spaces: Vec::new(),
            sessions: Vec::new(),
            running_sessions: 0,
        };
        assert!(remote_peer_section_visible(&HostFilter::All, &mac_peer));
        assert!(remote_peer_section_visible(
            &HostFilter::Remote("mac-1".to_owned()),
            &mac_peer
        ));
        assert!(!remote_peer_section_visible(
            &HostFilter::Remote("win-2".to_owned()),
            &mac_peer
        ));
        assert!(!remote_peer_section_visible(&HostFilter::Local, &mac_peer));
        assert!(!remote_peer_section_visible(&HostFilter::WslAll, &mac_peer));
    }

    #[test]
    fn online_local_wsl_hostd_replaces_legacy_wsl_node() {
        let mut fm = FmState::new();
        fm.host_projects = vec![sample_project(
            1,
            "ubuntu-app",
            r"\\wsl.localhost\Ubuntu\home\dev\app",
            HostKind::Wsl,
        )];
        let wsl_peer = arcpi_host::RemotePeerView {
            record: arcpi_host::RemotePeerRecord {
                host_id: "wsl-host-1".to_owned(),
                name: "WSL · Ubuntu".to_owned(),
                os: "linux".to_owned(),
                arch: "x86_64".to_owned(),
                public_key: "pk-wsl".to_owned(),
                addresses: vec!["127.0.0.1:4569".to_owned()],
                relay_url: None,
            },
            status: arcpi_host::RemotePeerStatus::Online,
            connected_addr: Some("127.0.0.1:4569".to_owned()),
            last_error: None,
            spaces: Vec::new(),
            sessions: Vec::new(),
            running_sessions: 0,
        };
        let failed_pending = arcpi_host::RemotePeerView {
            record: arcpi_host::RemotePeerRecord {
                host_id: "wsl-hostd-pending:Ubuntu".to_owned(),
                name: "WSL · Ubuntu".to_owned(),
                os: "linux".to_owned(),
                arch: String::new(),
                public_key: String::new(),
                addresses: vec!["127.0.0.1:4569".to_owned()],
                relay_url: None,
            },
            status: arcpi_host::RemotePeerStatus::Offline,
            connected_addr: None,
            last_error: Some("err".to_owned()),
            spaces: Vec::new(),
            sessions: Vec::new(),
            running_sessions: 0,
        };
        assert!(!remote_peer_section_visible(
            &HostFilter::All,
            &failed_pending
        ));

        fm.remote_peers = vec![wsl_peer.clone(), failed_pending];
        assert_eq!(
            online_local_wsl_hostd_id(&fm).as_deref(),
            Some("wsl-host-1")
        );
        // 本机 WSL 始终归口在原生 WSL 区块，不作为重复远端主机渲染
        assert!(!remote_peer_section_visible(&HostFilter::All, &wsl_peer));
        assert!(!remote_peer_section_visible(&HostFilter::WslAll, &wsl_peer));

        let nodes = build_host_nodes(&fm);
        let wsl_node = nodes
            .iter()
            .find(|n| n.id == "wsl:Ubuntu")
            .expect("native wsl node stays");
        assert!(wsl_node.subtitle.contains("守护进程已加速"));
        assert!(nodes.iter().all(|n| n.id != "remote:wsl-host-1"));
        assert!(nodes.iter().all(|n| !n.id.contains("wsl-hostd-pending:")));
    }

    #[test]
    fn remote_projects_filter_separately_from_local_and_wsl() {
        let local = sample_project(1, "local", r"E:\local", HostKind::ThisPc);
        let wsl = sample_project(
            2,
            "wsl",
            r"\\wsl.localhost\Ubuntu\home\u\wsl",
            HostKind::Wsl,
        );
        let mut remote = sample_project(3, "mac-app", "/Users/dev/app", HostKind::ThisPc);
        remote.remote_host_id = Some("mac-1".to_owned());

        assert!(project_matches_host_filter(&HostFilter::All, &remote));
        assert!(project_matches_host_filter(
            &HostFilter::Remote("mac-1".to_owned()),
            &remote
        ));
        assert!(!project_matches_host_filter(
            &HostFilter::Remote("win-2".to_owned()),
            &remote
        ));
        assert!(!project_matches_host_filter(&HostFilter::Local, &remote));
        assert!(!project_matches_host_filter(&HostFilter::WslAll, &remote));
        assert!(!project_matches_host_filter(
            &HostFilter::Remote("mac-1".to_owned()),
            &local
        ));
        assert!(!project_matches_host_filter(
            &HostFilter::Remote("mac-1".to_owned()),
            &wsl
        ));
    }
}
