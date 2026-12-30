use crate::fm_state::{HostKind, HostProject, ProjectSession, SessionSortMode};

pub(crate) fn same_host_path(a: &str, b: &str) -> bool {
    if let (Some(pa), Some(pb)) = (
        arcpi_contract::wsl_target_for_path(a),
        arcpi_contract::wsl_target_for_path(b),
    ) {
        return pa.0.eq_ignore_ascii_case(&pb.0) && pa.1 == pb.1;
    }
    let na = a.trim().replace('/', "\\");
    let nb = b.trim().replace('/', "\\");
    na.trim_end_matches('\\')
        .eq_ignore_ascii_case(nb.trim_end_matches('\\'))
}

pub(crate) fn default_host_projects() -> Vec<HostProject> {
    vec![
        HostProject {
            id: 101,
            host: HostKind::ThisPc,
            name: "arcpi".to_owned(),
            path: "E:\\bio_inf\\arcpi".to_owned(),
            updated_rank: 300,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![
                ProjectSession {
                    id: 5001,
                    title: "复刻 Arke 工作台布局".to_owned(),
                    agent: "Claude Code".to_owned(),
                    created_rank: 10,
                    active_rank: 30,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                },
                ProjectSession {
                    id: 5002,
                    title: "优化 Lucide 按需图标".to_owned(),
                    agent: "Codex".to_owned(),
                    created_rank: 20,
                    active_rank: 20,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                },
            ],
        },
        HostProject {
            id: 102,
            host: HostKind::ThisPc,
            name: "demo-web".to_owned(),
            path: "D:\\projects\\demo-web".to_owned(),
            updated_rank: 200,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![
                ProjectSession {
                    id: 5003,
                    title: "修复响应式侧栏折叠".to_owned(),
                    agent: "Codex".to_owned(),
                    created_rank: 15,
                    active_rank: 25,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                },
                ProjectSession {
                    id: 5004,
                    title: "补齐登录页表单校验".to_owned(),
                    agent: "Pi".to_owned(),
                    created_rank: 18,
                    active_rank: 12,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                },
            ],
        },
        HostProject {
            id: 103,
            host: HostKind::ThisPc,
            name: "bio-pipeline".to_owned(),
            path: "D:\\projects\\bio-pipeline".to_owned(),
            updated_rank: 100,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![ProjectSession {
                id: 5005,
                title: "排查质控脚本内存峰值".to_owned(),
                agent: "Claude Code".to_owned(),
                created_rank: 5,
                active_rank: 19,
                pinned: false,
                archived: false,
                db_session_id: None,
            }],
        },
        HostProject {
            id: 201,
            host: HostKind::Wsl,
            name: "ubuntu-workspace".to_owned(),
            path: "/home/dev/workspace".to_owned(),
            updated_rank: 250,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![ProjectSession {
                id: 5006,
                title: "构建 Linux 批处理容器".to_owned(),
                agent: "Codex".to_owned(),
                created_rank: 8,
                active_rank: 22,
                pinned: false,
                archived: false,
                db_session_id: None,
            }],
        },
    ]
}
