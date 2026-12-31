//! 左侧导航栏视图模型：会话/项目运行状态聚合、搜索与筛选匹配。

use crate::fm_state::{FmState, HostKind, HostProject, ProjectSession, SidebarSectionId};
use arcpi_contract::SessionId;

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

/// 以借用键查询会话状态：有 `db_session_id` 时零分配，Mock 会话回退到 `项目名/标题`。
pub fn session_status_for(
    fm: &FmState,
    project: &HostProject,
    session: &ProjectSession,
) -> SidebarStatus {
    if let Some(id) = session.db_session_id.as_ref() {
        return session_status(fm, id.as_str());
    }
    let target = FmState::session_chat_key(&project.name, &session.title, None);
    session_status(fm, &target)
}

/// 会话线程键是否等于给定 `chat_key`（有 `db_session_id` 时零分配）。
pub fn session_key_matches(
    project_name: &str,
    session_title: &str,
    db_session_id: Option<&SessionId>,
    chat_key: &str,
) -> bool {
    match db_session_id {
        Some(id) => id.as_str() == chat_key,
        None => format!("{project_name}/{session_title}") == chat_key,
    }
}

pub fn project_status_summary(fm: &FmState, project: &HostProject) -> ProjectStatusSummary {
    let mut summary = ProjectStatusSummary::default();
    for session in &project.sessions {
        let status = session_status_for(fm, project, session);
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

/// 与 `field.to_ascii_lowercase().contains(needle)` 等价的零分配子串匹配。
fn ascii_lowercase_contains(haystack: &str, needle: &str) -> bool {
    let needle = needle.as_bytes();
    if needle.is_empty() {
        return true;
    }
    let haystack = haystack.as_bytes();
    if needle.len() > haystack.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|window| {
        window
            .iter()
            .zip(needle)
            .all(|(hay, needle)| hay.to_ascii_lowercase() == *needle)
    })
}

fn query_matches(needle: &str, fields: &[&str]) -> bool {
    if needle.is_empty() {
        return true;
    }
    fields
        .iter()
        .any(|field| ascii_lowercase_contains(field, needle))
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
    let status = session_status_for(fm, project, session);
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

/// 按导航顺序逐项访问；`visit` 返回 `Break(item)` 时立即停止并返回该项。
fn walk_navigation_items(
    fm: &FmState,
    mut visit: impl FnMut(SidebarNavItem) -> std::ops::ControlFlow<SidebarNavItem>,
) -> Option<SidebarNavItem> {
    macro_rules! emit {
        ($item:expr) => {{
            match visit($item) {
                std::ops::ControlFlow::Continue(()) => {}
                std::ops::ControlFlow::Break(stop) => return Some(stop),
            }
        }};
    }
    let section_visible = |id: SidebarSectionId| {
        fm.sidebar_sections
            .iter()
            .find(|section| section.id == id)
            .is_some_and(|section| section.visible)
    };
    if section_visible(SidebarSectionId::Home) {
        emit!(SidebarNavItem::Home);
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
        emit!(SidebarNavItem::Host(host));
        for project in fm.visible_host_projects(host) {
            if !project_visible(fm, project, &query, filter) {
                continue;
            }
            emit!(SidebarNavItem::Project {
                host,
                project_id: project.id,
            });
            if !project.expanded {
                continue;
            }
            let show_all = (query.is_empty() && filter == SidebarFilter::All)
                || (project_matches_query(project, &query) && filter == SidebarFilter::All);
            for session in FmState::visible_sessions_for(project) {
                if show_all || session_matches(fm, project, session, &query, filter) {
                    emit!(SidebarNavItem::Session {
                        project_id: project.id,
                        session_id: session.id,
                    });
                }
            }
        }
    }
    None
}

/// 按当前侧栏展开/搜索/筛选状态生成键盘可导航的扁平列表。
pub fn navigation_items(fm: &FmState) -> Vec<SidebarNavItem> {
    let mut items = Vec::new();
    walk_navigation_items(fm, |item| {
        items.push(item);
        std::ops::ControlFlow::Continue(())
    });
    items
}

/// 返回键盘导航列表中第 `index` 项，不构建整张列表。
pub fn navigation_item_at(fm: &FmState, index: usize) -> Option<SidebarNavItem> {
    let mut current = 0usize;
    walk_navigation_items(fm, |item| {
        if current == index {
            return std::ops::ControlFlow::Break(item);
        }
        current += 1;
        std::ops::ControlFlow::Continue(())
    })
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
            let project_hit = project_matches_query(project, &needle);
            if needle.is_empty() || project_hit {
                out.push(SidebarSearchResult::Project {
                    host,
                    project_id: project.id,
                });
                if needle.is_empty() {
                    continue;
                }
            }
            for session in FmState::visible_sessions_for(project) {
                if needle.is_empty() {
                    continue;
                }
                if session_matches(fm, project, session, &needle, SidebarFilter::All) {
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
    use crate::fm_state::{
        ChatThread, HostKind, ProjectSession, SessionSortMode, SidebarSectionConfig,
    };

    fn test_session(id: u64, title: &str, db_session_id: Option<SessionId>) -> ProjectSession {
        ProjectSession {
            id,
            title: title.to_owned(),
            agent: "Claude Code".to_owned(),
            created_rank: id,
            active_rank: id,
            pinned: false,
            archived: false,
            db_session_id,
        }
    }

    fn test_project(id: u64, host: HostKind, name: &str) -> HostProject {
        HostProject {
            id,
            host,
            name: name.to_owned(),
            path: format!("C:\\{name}"),
            updated_rank: id,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: Vec::new(),
        }
    }

    fn expanded_sections() -> Vec<SidebarSectionConfig> {
        [
            SidebarSectionId::Home,
            SidebarSectionId::Favorites,
            SidebarSectionId::Bot,
            SidebarSectionId::ThisPc,
            SidebarSectionId::Wsl,
        ]
        .into_iter()
        .map(|id| SidebarSectionConfig {
            id,
            visible: true,
            expanded: true,
        })
        .collect()
    }

    #[test]
    fn query_matching_matches_lowercase_reference_for_ascii_and_non_ascii() {
        let mut fm = FmState::new();
        fm.host_projects.clear();
        let mut project = test_project(1, HostKind::ThisPc, "DemoApp");
        project.path = "C:\\Work\\Login".to_owned();
        let mut session = test_session(10, "修复 Login Bug", None);
        session.agent = "Claude Code".to_owned();

        let project_fields = [project.name.as_str(), project.path.as_str()];
        for query in [
            "",
            "demo",
            "DEMO",
            "app",
            "work",
            "LOGIN",
            "login",
            "C:\\Work",
            "修复",
            "不存在",
            "demoapp/extra",
        ] {
            let expected = query.is_empty()
                || project_fields
                    .iter()
                    .any(|field| field.to_ascii_lowercase().contains(query));
            assert_eq!(
                project_matches_query(&project, query),
                expected,
                "project query {query:?}"
            );
        }

        let session_fields = [
            session.title.as_str(),
            session.agent.as_str(),
            project.name.as_str(),
        ];
        for query in [
            "",
            "登录",
            "login",
            "LOGIN",
            "修复 login",
            "claude",
            "CLAUDE CODE",
            "DemoApp",
            "codex",
        ] {
            let expected = query.is_empty()
                || session_fields
                    .iter()
                    .any(|field| field.to_ascii_lowercase().contains(query));
            assert_eq!(
                session_matches(&fm, &project, &session, query, SidebarFilter::All),
                expected,
                "session query {query:?}"
            );
        }
    }

    #[test]
    fn session_status_for_borrows_real_ids_and_falls_back_for_mock_sessions() {
        let mut fm = FmState::new();
        fm.host_projects.clear();
        let real_id = SessionId::new_v7();
        let mut project = test_project(1, HostKind::ThisPc, "demo");
        let real_sess = test_session(10, "真实会话", Some(real_id.clone()));
        let mock_sess = test_session(11, "模拟会话", None);
        project.sessions = vec![real_sess.clone(), mock_sess.clone()];

        let mut running = ChatThread::live_for("");
        running.is_streaming = true;
        fm.chat_threads.insert(real_id.as_str().to_owned(), running);
        let mock_key = FmState::session_chat_key("demo", "模拟会话", None);
        let mut error_thread = ChatThread::live_for("");
        error_thread.is_streaming = false;
        error_thread.is_live = true;
        error_thread.last_error = Some("模拟错误".to_owned());
        fm.chat_threads.insert(mock_key.clone(), error_thread);

        assert!(session_status_for(&fm, &project, &real_sess).running);
        assert!(session_status_for(&fm, &project, &mock_sess).error);
        let summary = project_status_summary(&fm, &project);
        assert_eq!(summary.running, 1);
        assert_eq!(summary.error, 1);
        assert_eq!(summary.approval, 0);

        let real_key = real_id.as_str();
        assert!(session_key_matches(
            &project.name,
            &real_sess.title,
            real_sess.db_session_id.as_ref(),
            real_key,
        ));
        assert!(!session_key_matches(
            &project.name,
            &real_sess.title,
            real_sess.db_session_id.as_ref(),
            &mock_key,
        ));
        assert!(session_key_matches(
            &project.name,
            &mock_sess.title,
            mock_sess.db_session_id.as_ref(),
            &mock_key,
        ));
        assert!(!session_key_matches(
            &project.name,
            &mock_sess.title,
            mock_sess.db_session_id.as_ref(),
            real_key,
        ));
        assert!(session_matches(
            &fm,
            &project,
            &real_sess,
            "",
            SidebarFilter::Running
        ));
        assert!(session_matches(
            &fm,
            &project,
            &mock_sess,
            "",
            SidebarFilter::Errors
        ));
    }

    #[test]
    fn search_results_keep_order_and_case_insensitive_matching() {
        let mut fm = FmState::new();
        fm.host_projects.clear();
        let mut project = test_project(1, HostKind::ThisPc, "Alpha");
        project.sessions = vec![
            test_session(11, "Fix LOGIN flow", None),
            test_session(12, "other", None),
            test_session(13, "login again", None),
        ];
        let mut project2 = test_project(2, HostKind::ThisPc, "Beta");
        project2.sessions = vec![test_session(21, "login in beta", None)];
        fm.host_projects.push(project2);
        fm.host_projects.push(project);

        let empty = search_results(&fm, "   ");
        assert_eq!(
            empty,
            vec![
                SidebarSearchResult::Project {
                    host: HostKind::ThisPc,
                    project_id: 2,
                },
                SidebarSearchResult::Project {
                    host: HostKind::ThisPc,
                    project_id: 1,
                },
            ]
        );
        let results = search_results(&fm, "  LOGIN ");
        assert_eq!(
            results,
            vec![
                SidebarSearchResult::Session {
                    project_id: 2,
                    session_id: 21,
                },
                SidebarSearchResult::Session {
                    project_id: 1,
                    session_id: 13,
                },
                SidebarSearchResult::Session {
                    project_id: 1,
                    session_id: 11,
                },
            ]
        );
        assert_eq!(
            search_results(&fm, "beta"),
            vec![
                SidebarSearchResult::Project {
                    host: HostKind::ThisPc,
                    project_id: 2,
                },
                SidebarSearchResult::Session {
                    project_id: 2,
                    session_id: 21,
                },
            ]
        );
    }

    #[test]
    fn navigation_item_at_matches_full_navigation_list() {
        let mut fm = FmState::new();
        fm.host_projects.clear();
        fm.sidebar_sections = expanded_sections();
        let mut p1 = test_project(1, HostKind::ThisPc, "p1");
        p1.sessions = vec![test_session(11, "a", None), test_session(12, "b", None)];
        let mut p2 = test_project(2, HostKind::ThisPc, "p2");
        p2.expanded = false;
        fm.host_projects.push(p1);
        fm.host_projects.push(p2);

        let items = navigation_items(&fm);
        assert_eq!(
            items,
            vec![
                SidebarNavItem::Home,
                SidebarNavItem::Host(HostKind::ThisPc),
                SidebarNavItem::Project {
                    host: HostKind::ThisPc,
                    project_id: 1,
                },
                SidebarNavItem::Session {
                    project_id: 1,
                    session_id: 12,
                },
                SidebarNavItem::Session {
                    project_id: 1,
                    session_id: 11,
                },
                SidebarNavItem::Project {
                    host: HostKind::ThisPc,
                    project_id: 2,
                },
            ]
        );
        for (idx, item) in items.iter().enumerate() {
            assert_eq!(navigation_item_at(&fm, idx).as_ref(), Some(item));
        }
        assert_eq!(navigation_item_at(&fm, items.len()), None);
        assert_eq!(navigation_item_at(&fm, items.len() + 10), None);
    }

    #[test]
    fn visible_sessions_for_name_sort_is_case_insensitive_and_skips_archived() {
        let mut project = test_project(1, HostKind::ThisPc, "p");
        project.session_sort = SessionSortMode::Name;
        project.sessions = vec![
            test_session(1, "beta", None),
            test_session(2, "Alpha", None),
            test_session(3, "alpha", None),
            test_session(4, "Archived A", None),
        ];
        project.sessions[3].archived = true;

        let ids = |items: Vec<&ProjectSession>| -> Vec<u64> {
            items.into_iter().map(|session| session.id).collect()
        };
        assert_eq!(ids(FmState::visible_sessions_for(&project)), vec![2, 3, 1]);

        project.sessions[0].pinned = true;
        assert_eq!(ids(FmState::visible_sessions_for(&project)), vec![1, 2, 3]);

        project.show_archived_sessions = true;
        assert_eq!(
            ids(FmState::visible_sessions_for(&project)),
            vec![1, 2, 3, 4]
        );
    }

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
