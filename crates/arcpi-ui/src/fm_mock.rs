use crate::fm_state::{HostKind, HostProject, MockEntry, ProjectSession, SessionSortMode};

pub(crate) fn same_host_path(a: &str, b: &str) -> bool {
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

fn dir(parent: &str, name: &str, modified: &str, rank: u32, bytes: u64, size: &str) -> MockEntry {
    MockEntry {
        name: name.to_owned(),
        is_dir: true,
        modified: modified.to_owned(),
        modified_rank: rank,
        kind_label: "文件夹".to_owned(),
        size_bytes: bytes,
        size_label: size.to_owned(),
        hidden: false,
        parent_path: parent.to_owned(),
        summary: format!("示例工作区目录 · {size} · 最近修改 {modified}"),
    }
}

fn hidden_dir(parent: &str, name: &str, modified: &str, rank: u32, size: &str) -> MockEntry {
    MockEntry {
        hidden: true,
        ..dir(parent, name, modified, rank, 1024, size)
    }
}

fn file_item(
    parent: &str,
    name: &str,
    modified: &str,
    rank: u32,
    kind: &str,
    bytes: u64,
    size: &str,
) -> MockEntry {
    MockEntry {
        name: name.to_owned(),
        is_dir: false,
        modified: modified.to_owned(),
        modified_rank: rank,
        kind_label: kind.to_owned(),
        size_bytes: bytes,
        size_label: size.to_owned(),
        hidden: false,
        parent_path: parent.to_owned(),
        summary: format!("{kind} · {size} · 修改于 {modified}"),
    }
}

pub(crate) fn build_mock_entries() -> Vec<MockEntry> {
    let mb = 1024 * 1024u64;
    let gb = 1024 * mb;
    vec![
        // 1:1 参考图 D:\ 目录清单
        dir("D:\\", "_SolidSQUAD_", "3月7日", 307, 51 * mb, "51 MB"),
        dir("D:\\", "ArcMD", "12月18日", 1218, 60 * mb, "60 MB"),
        dir("D:\\", "autohotkey", "12月3日", 1203, 13 * mb, "13 MB"),
        dir("D:\\", "blender", "11月24日", 1124, 961 * mb, "961 MB"),
        dir("D:\\", "ccdesk", "12月17日", 1217, 0, "0 B"),
        dir("D:\\", "DBX", "12月14日", 1214, 93 * mb, "93 MB"),
        dir("D:\\", "EVCapture", "12月8日", 1208, 145 * mb, "145 MB"),
        dir(
            "D:\\",
            "HEU_KMS_Activator_v64.0.0",
            "8月1日",
            801,
            5 * mb,
            "5.1 MB",
        ),
        dir("D:\\", "influxdb3", "3月30日", 330, 50 * mb, "50 MB"),
        dir("D:\\", "jianyin", "12月10日", 1210, 404 * mb, "404 MB"),
        dir("D:\\", "JianyingPro", "12月2日", 1202, 3 * gb, "3.3 GB"),
        dir("D:\\", "JianyingPro Drafts", "12月10日", 1210, mb, "1.2 MB"),
        dir("D:\\", "khealtheye", "11月6日", 1106, 93 * mb, "93 MB"),
        dir("D:\\", "kuttu", "12月18日", 1218, 586 * mb, "586 MB"),
        dir("D:\\", "linux", "12月16日", 1216, 0, "0 B"),
        dir("D:\\", "magpie", "今天 13:25", 1300, 117 * mb, "117 MB"),
        dir("D:\\", "minerU", "12月16日", 1216, 0, "0 B"),
        dir("D:\\", "obs-studio", "12月16日", 1216, 234 * 1024, "234 KB"),
        dir("D:\\", "postgresql", "11月24日", 1124, 313 * mb, "313 MB"),
        dir("D:\\", "Program Files", "7月23日", 723, 923 * mb, "923 MB"),
        dir("D:\\", "ProgramData", "3月17日", 317, 2 * gb, "1.6 GB"),
        dir("D:\\", "Sanpin", "3月7日", 307, gb, "1.2 GB"),
        dir("D:\\", "SOLIDWORKS Corp", "3月7日", 307, 22 * gb, "22 GB"),
        dir("D:\\", "SOLIDWORKS Data", "3月7日", 307, 454 * mb, "454 MB"),
        dir("D:\\", "temp", "11月20日", 1120, 0, "0 B"),
        // 5 个隐藏项（Ctrl+H 显示）
        hidden_dir("D:\\", "$RECYCLE.BIN", "3月7日", 307, "4 KB"),
        hidden_dir("D:\\", "System Volume Information", "3月7日", 307, "0 B"),
        hidden_dir("D:\\", ".git", "今天 15:30", 1350, "2.4 MB"),
        hidden_dir("D:\\", ".cache", "12月19日", 1219, "18 MB"),
        hidden_dir("D:\\", "pagefile.sys", "今天 09:00", 1290, "4.0 GB"),
        // 其他导航节点示例数据
        dir(
            "主页",
            "Claude Code 工作区",
            "今天 16:10",
            1400,
            12 * mb,
            "12 MB",
        ),
        dir("主页", "Codex 审查空间", "今天 15:40", 1380, 4 * mb, "4 MB"),
        dir("主页", "Pi 轻量实验", "昨天", 1200, 2 * mb, "2 MB"),
        // 常用项目1~6 / bot / WSL 示例数据
        dir("项目1", "src", "今天 16:10", 1400, 12 * mb, "12 MB"),
        file_item(
            "项目1",
            "README.md",
            "今天 16:08",
            1395,
            "Markdown 文档",
            4200,
            "4.2 KB",
        ),
        dir("项目2", "crates", "今天 15:40", 1380, 4 * mb, "4 MB"),
        dir("项目3", "docs", "昨天", 1200, 2 * mb, "2 MB"),
        dir("项目4", "scripts", "今天 15:00", 1350, 0, "0 B"),
        dir("项目5", "tests", "今天 15:22", 1360, 14200, "14 KB"),
        dir("项目6", "assets", "今天 15:30", 1370, 12 * mb, "12 MB"),
        dir(
            "此电脑",
            "本地磁盘 (C:)",
            "今天 09:00",
            1290,
            180 * gb,
            "180 GB",
        ),
        dir(
            "此电脑",
            "数据磁盘 (D:)",
            "今天 13:25",
            1300,
            32 * gb,
            "32 GB",
        ),
        dir("bot", "Claude Code", "今天 16:20", 1410, 0, "Agent"),
        dir("bot", "Codex", "今天 16:18", 1408, 0, "Agent"),
        dir("bot", "Pi", "今天 16:15", 1405, 0, "Agent"),
        dir("WSL", "Ubuntu-24.04", "今天 12:10", 1210, 0, "发行版"),
    ]
}
