//! 左侧导航栏视图模型：会话/项目运行状态聚合、搜索与筛选匹配。

use crate::fm_state::{FmState, HostKind, HostProject, ProjectSession, SidebarSectionId};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SidebarFilter {
    #[default]
    All,
    Running,
    Approval,
    Errors,
}

impl SidebarFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Running, Self::Approval, Self::Errors];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Running => "运行中",
            Self::Approval => "待审批",
            Self::Errors => "错误",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SidebarStatus {
    pub running: bool,
    pub approval: bool,
    pub error: bool,
}

impl SidebarStatus {
    pub fn matches(self, filter: SidebarFilter) -> bool {
        match filter {
            SidebarFilter::All => true,
            SidebarFilter::Running => self.running,
            SidebarFilter::Approval => self.approval,
            SidebarFilter::Errors => self.error,
        }
    }

    pub fn any(self) -> bool {
        self.running || self.approval || self.error
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProjectStatusSummary {
    pub running: usize,
    pub approval: usize,
    pub error: usize,
}

impl ProjectStatusSummary {
    pub fn any(self) -> bool {
        self.running + self.approval + self.error > 0
    }
}

/// 当前活跃会话（含历史加载会话）的状态。
pub fn session_status(fm: &FmState, target_key: &str) -> SidebarStatus {
    let Some(thread) = fm.chat_threads.get(target_key) else {
        return SidebarStatus::default();
    };
    if !thread.pending_approvals.is_empty() {
        SidebarStatus {
            approval: true,
            ..Default::default()
        }
    } else if thread.is_streaming {
        SidebarStatus {
            running: true,
            ..Default::default()
        }
    } else if thread.is_live && thread.last_error.is_some() {
        SidebarStatus {
            error: true,
            ..Default::default()
        }
    } else {
        SidebarStatus::default()
    }
}

pub fn project_status_summary(fm: &FmState, project: &HostProject) -> ProjectStatusSummary {
    let mut summary = ProjectStatusSummary::default();
    for session in &project.sessions {
        let target = FmState::session_chat_key(
            &project.name,
            &session.title,
            session.db_session_id.as_ref(),
        );
        let status = session_status(fm, &target);
        if status.approval {
            summary.approval += 1;
        }
        if status.running {
            summary.running += 1;
        }
        if status.error {
            summary.error += 1;
        }
    }
    summary
}

#[derive(Debug, Clone)]
pub struct ActiveWorkItem {
    pub tab_key: String,
    pub title: String,
    pub approval: bool,
    pub running: bool,
}

/// 所有运行中 / 待审批会话的顶部摘要列表。
pub fn active_work_items(fm: &FmState) -> Vec<ActiveWorkItem> {
    let mut out = Vec::new();
    for (tab_key, thread) in &fm.chat_threads {
        let approval = !thread.pending_approvals.is_empty();
        let running = thread.is_streaming;
        if !approval && !running {
            continue;
        }
        let title = title_for_tab_key(fm, tab_key).unwrap_or_else(|| {
            format!(
                "{} · {}",
                thread.agent_label,
                tab_key.chars().take(8).collect::<String>()
            )
        });
        out.push(ActiveWorkItem {
            tab_key: tab_key.clone(),
            title,
            approval,
            running,
        });
    }
    out.sort_by(|a, b| {
        b.approval
            .cmp(&a.approval)
            .then_with(|| a.title.cmp(&b.title))
    });
    out
}

fn title_for_tab_key(fm: &FmState, tab_key: &str) -> Option<String> {
    for project in &fm.host_projects {
        for session in &project.sessions {
            let target = FmState::session_chat_key(
                &project.name,
                &session.title,
                session.db_session_id.as_ref(),
            );
            if target == tab_key {
                return Some(session.title.clone());
            }
        }
    }
    None
}

fn query_matches(needle: &str, fields: &[&str]) -> bool {
    if needle.is_empty() {
        return true;
    }
    fields
        .iter()
        .any(|field| field.to_ascii_lowercase().contains(needle))
}

pub fn project_matches_query(project: &HostProject, query: &str) -> bool {
    query_matches(query, &[&project.name, &project.path])
}

pub fn session_matches(
    fm: &FmState,
    project: &HostProject,
    session: &ProjectSession,
    query: &str,
    filter: SidebarFilter,
) -> bool {
    let target = FmState::session_chat_key(
        &project.name,
        &session.title,
        session.db_session_id.as_ref(),
    );
    let status = session_status(fm, &target);
    if !status.matches(filter) {
        return false;
    }
    query_matches(query, &[&session.title, &session.agent, &project.name])
}

/// 项目是否应在当前搜索/筛选条件下显示。
pub fn project_visible(
    fm: &FmState,
    project: &HostProject,
    query: &str,
    filter: SidebarFilter,
) -> bool {
    if query.is_empty() && filter == SidebarFilter::All {
        return true;
    }
    if project_matches_query(project, query) && filter == SidebarFilter::All {
        return true;
    }
    project.sessions.iter().any(|session| {
        if project.show_archived_sessions || !session.archived {
            session_matches(fm, project, session, query, filter)
        } else {
            false
        }
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarNavItem {
    Home,
    Host(HostKind),
    Project { host: HostKind, project_id: u64 },
    Session { project_id: u64, session_id: u64 },
}

/// 按当前侧栏展开/搜索/筛选状态生成键盘可导航的扁平列表。
pub fn navigation_items(fm: &FmState) -> Vec<SidebarNavItem> {
    let mut items = Vec::new();
    let section_visible = |id: SidebarSectionId| {
        fm.sidebar_sections
            .iter()
            .find(|section| section.id == id)
            .is_some_and(|section| section.visible)
    };
    if section_visible(SidebarSectionId::Home) {
        items.push(SidebarNavItem::Home);
    }
    let query = String::new();
    let filter = SidebarFilter::All;
    for host in [HostKind::ThisPc, HostKind::Wsl] {
        if host == HostKind::Wsl
            && fm.wsl_distros.is_empty()
            && !fm.host_projects.iter().any(|p| p.host == HostKind::Wsl)
        {
            continue;
        }
        let id = match host {
            HostKind::ThisPc => SidebarSectionId::ThisPc,
            HostKind::Wsl => SidebarSectionId::Wsl,
        };
        let Some(section) = fm.sidebar_sections.iter().find(|section| section.id == id) else {
            continue;
        };
        if !section.visible || !section.expanded {
            continue;
        }
        items.push(SidebarNavItem::Host(host));
        for project in fm.visible_host_projects(host) {
            if !project_visible(fm, &project, &query, filter) {
                continue;
            }
            items.push(SidebarNavItem::Project {
                host,
                project_id: project.id,
            });
            if !project.expanded {
                continue;
            }
            let show_all = (query.is_empty() && filter == SidebarFilter::All)
                || (project_matches_query(&project, &query) && filter == SidebarFilter::All);
            for session in FmState::visible_sessions_for(&project) {
                if show_all || session_matches(fm, &project, &session, &query, filter) {
                    items.push(SidebarNavItem::Session {
                        project_id: project.id,
                        session_id: session.id,
                    });
                }
            }
        }
    }
    items
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarSearchResult {
    Project { host: HostKind, project_id: u64 },
    Session { project_id: u64, session_id: u64 },
}

/// 搜索弹窗的结果列表：按项目名/路径/会话标题/Agent 匹配，空查询展示项目概览。
pub fn search_results(fm: &FmState, query: &str) -> Vec<SidebarSearchResult> {
    let needle = query.trim().to_ascii_lowercase();
    let mut out = Vec::new();
    for host in [HostKind::ThisPc, HostKind::Wsl] {
        for project in fm.visible_host_projects(host) {
            let project_hit = project_matches_query(&project, &needle);
            if needle.is_empty() || project_hit {
                out.push(SidebarSearchResult::Project {
                    host,
                    project_id: project.id,
                });
                if needle.is_empty() {
                    continue;
                }
            }
            for session in FmState::visible_sessions_for(&project) {
                if needle.is_empty() {
                    continue;
                }
                if session_matches(fm, &project, &session, &needle, SidebarFilter::All) {
                    out.push(SidebarSearchResult::Session {
                        project_id: project.id,
                        session_id: session.id,
                    });
                }
            }
            if out.len() >= 40 {
                return out;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{ChatThread, HostKind, ProjectSession};

    #[test]
    fn status_and_search_filters_work() {
        let mut fm = FmState::new();
        let mut project = HostProject {
            id: 77,
            host: HostKind::ThisPc,
            name: "demo".to_owned(),
            path: "C:\\demo".to_owned(),
            updated_rank: 0,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: crate::fm_state::SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![ProjectSession {
                id: 1,
                title: "修复登录".to_owned(),
                agent: "Claude Code".to_owned(),
                created_rank: 0,
                active_rank: 0,
                pinned: false,
                archived: false,
                db_session_id: None,
            }],
        };
        let key = FmState::session_chat_key(&project.name, "修复登录", None);
        let mut thread = ChatThread::live_for("");
        thread.is_streaming = true;
        fm.chat_threads.insert(key.clone(), thread);
        assert!(session_status(&fm, &key).running);
        assert!(session_matches(
            &fm,
            &project,
            &project.sessions[0],
            "登录",
            SidebarFilter::Running
        ));
        assert!(!session_matches(
            &fm,
            &project,
            &project.sessions[0],
            "登录",
            SidebarFilter::Errors
        ));
        assert!(project_visible(&fm, &project, "demo", SidebarFilter::All));
        project.show_archived_sessions = true;
        assert_eq!(project_status_summary(&fm, &project).running, 1);
    }
}
