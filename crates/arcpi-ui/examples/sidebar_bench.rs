//! 左侧栏性能基准（无第三方依赖，可重复运行）。
//!
//! 复刻 `shell/sidebar.rs` 每帧渲染前的数据准备路径（视图模型层）：
//! 「常用」区块、`此电脑` / `WSL` / 远端主机的 `visible_*_host_projects` →
//! `project_visible` → `project_status_summary` → `visible_sessions_for` →
//! `session_chat_key` / `session_status`，以及键盘导航开启时的 `navigation_items`。
//! 另测搜索弹窗每次按键的 `search_results`。
//!
//! 用法（建议以优化后的 arcpi-ui 构建，见 scripts/bench-sidebar.ps1）：
//!   cargo build -p arcpi-ui --example sidebar_bench --offline
//!   target/debug/examples/sidebar_bench.exe
//!
//! 输出 `DATASET ...` 与每个场景一行 `RESULT scenario=... median_us=...`，
//! 由 `scripts/bench-sidebar.ps1` 多次启动本程序并汇总中位数与分布。

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use arcpi_contract::SessionId;
use arcpi_host::{RemotePeerRecord, RemotePeerStatus, RemotePeerView};
use arcpi_ui::fm_state::{
    ChatThread, FmState, HostKind, HostProject, PendingApproval, ProjectSession, SessionSortMode,
    SidebarSectionConfig, SidebarSectionId,
};
use arcpi_ui::host_registry::{
    host_section_visible, project_matches_host_filter, remote_peer_section_visible,
};
use arcpi_ui::pinned_favorites::PinnedFavoriteSession;
use arcpi_ui::sidebar_model::{
    navigation_item_at, project_status_summary, project_visible, search_results,
    session_key_matches, session_matches, session_status_for, SidebarFilter, SidebarNavItem,
};

// ---------------------------------------------------------------------------
// 分配计数（仅统计被测调用期间的分配次数与字节数）
// ---------------------------------------------------------------------------

struct CountingAlloc;

static ALLOC_CALLS: AtomicUsize = AtomicUsize::new(0);
static ALLOC_BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(layout.size(), Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOC_CALLS.fetch_add(1, Ordering::Relaxed);
        ALLOC_BYTES.fetch_add(new_size, Ordering::Relaxed);
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL_ALLOC: CountingAlloc = CountingAlloc;

fn measure_allocs<F: FnMut() -> usize>(mut f: F) -> (usize, usize) {
    // 预热一次，再测第二次（分配次数本身是确定性的）。
    black_box(f());
    ALLOC_CALLS.store(0, Ordering::Relaxed);
    ALLOC_BYTES.store(0, Ordering::Relaxed);
    let result = f();
    let calls = ALLOC_CALLS.load(Ordering::Relaxed);
    let bytes = ALLOC_BYTES.load(Ordering::Relaxed);
    black_box(result);
    (calls, bytes)
}

// ---------------------------------------------------------------------------
// 测试数据集：20 个项目 / 500 个可见会话（+24 个归档会话）
// ---------------------------------------------------------------------------

const PC_PROJECTS: usize = 12;
const WSL_PROJECTS: usize = 4;
const REMOTE_PROJECTS: usize = 4;
const PC_SESSIONS_PER_PROJECT: usize = 30; // 360
const WSL_SESSIONS_PER_PROJECT: usize = 20; // 80
const REMOTE_SESSIONS_PER_PROJECT: usize = 15; // 60
const ARCHIVED_PER_PC_PROJECT: usize = 2; // 24（默认隐藏）
const REMOTE_HOST_ID: &str = "peer-linux-01";
const AGENTS: [&str; 3] = ["Claude Code", "Codex", "Pi"];

fn approval_fixture(idx: usize) -> PendingApproval {
    PendingApproval {
        external_request_id: format!("req-{idx}"),
        kind_label: "命令执行".to_owned(),
        summary: "运行 cargo test".to_owned(),
        details: "{}".to_owned(),
        raw_details_json: "{}".to_owned(),
        safety_warning: None,
        expanded: false,
    }
}

struct ProjectSpec<'a> {
    pid: u64,
    host: HostKind,
    remote_host_id: Option<&'a str>,
    name: String,
    path: String,
    per_project: usize,
    archived_extra: usize,
}

struct DatasetBuilder {
    fm: FmState,
    projects_expanded: bool,
    next_session_id: u64,
    g: usize,
    favorites: Vec<PinnedFavoriteSession>,
    active_target: Option<(String, String, String, String)>,
}

impl DatasetBuilder {
    fn new(projects_expanded: bool) -> Self {
        let mut fm = FmState::new();
        fm.sidebar_sections = vec![
            SidebarSectionConfig {
                id: SidebarSectionId::Home,
                visible: true,
                expanded: true,
            },
            SidebarSectionConfig {
                id: SidebarSectionId::Favorites,
                visible: true,
                expanded: true,
            },
            SidebarSectionConfig {
                id: SidebarSectionId::Bot,
                visible: true,
                expanded: true,
            },
            SidebarSectionConfig {
                id: SidebarSectionId::ThisPc,
                visible: true,
                expanded: true,
            },
            SidebarSectionConfig {
                id: SidebarSectionId::Wsl,
                visible: true,
                expanded: true,
            },
        ];
        fm.sidebar_host_filter = Default::default();
        fm.sidebar_filter = SidebarFilter::All;
        fm.sidebar_keyboard_active = false;
        fm.sidebar_nav_index = 42;
        Self {
            fm,
            projects_expanded,
            next_session_id: 10_000,
            g: 0,
            favorites: Vec::new(),
            active_target: None,
        }
    }

    fn push_project(&mut self, spec: ProjectSpec<'_>) {
        let ProjectSpec {
            pid,
            host,
            remote_host_id,
            name,
            path,
            per_project,
            archived_extra,
        } = spec;
        let mut sessions = Vec::with_capacity(per_project + archived_extra);
        for si in 0..per_project {
            let sid = self.next_session_id;
            self.next_session_id += 1;
            let title = format!("会话 {pid:04}-{si:02}");
            let agent = AGENTS[(self.g + si) % AGENTS.len()].to_owned();
            let db_session_id = if !self.g.is_multiple_of(5) {
                Some(SessionId::new_v7())
            } else {
                None
            };
            let key = FmState::session_chat_key(&name, &title, db_session_id.as_ref());
            if self.g < 100 {
                let mut thread = ChatThread::live_for("");
                thread.agent_label = agent.clone();
                if self.g < 8 {
                    thread.pending_approvals.push(approval_fixture(self.g));
                    thread.is_streaming = true;
                } else if self.g < 30 {
                    thread.is_streaming = true;
                } else if self.g < 60 {
                    thread.is_live = true;
                    thread.last_error = Some("模拟错误".to_owned());
                } else {
                    thread.is_live = true;
                }
                self.fm.chat_threads.insert(key.clone(), thread);
            }
            if matches!(self.g, 101..=103) {
                self.favorites.push(PinnedFavoriteSession {
                    chat_key: key.clone(),
                    title: title.clone(),
                    agent: agent.clone(),
                    project_name: name.clone(),
                    db_session_id: db_session_id.as_ref().map(|id| id.as_str().to_owned()),
                });
            }
            if self.g == 121 {
                self.active_target =
                    Some((name.clone(), title.clone(), agent.clone(), key.clone()));
            }
            sessions.push(ProjectSession {
                id: sid,
                title,
                agent,
                created_rank: self.g as u64,
                active_rank: ((self.g * 37) % 5000) as u64,
                pinned: si.is_multiple_of(10),
                archived: false,
                db_session_id,
            });
            self.g += 1;
        }
        for ai in 0..archived_extra {
            let sid = self.next_session_id;
            self.next_session_id += 1;
            sessions.push(ProjectSession {
                id: sid,
                title: format!("归档会话 {pid:04}-{ai:02}"),
                agent: AGENTS[0].to_owned(),
                created_rank: 10_000 + ai as u64,
                active_rank: 0,
                pinned: false,
                archived: true,
                db_session_id: None,
            });
        }
        self.fm.host_projects.push(HostProject {
            id: pid,
            host,
            name,
            path,
            updated_rank: pid,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: self.projects_expanded,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: remote_host_id.map(str::to_owned),
            sessions,
        });
    }

    fn finish(mut self) -> FmState {
        // 固定置顶：2 个项目全局置顶（进入「常用」），2 个项目本机置顶。
        if let Some(p) = self.fm.host_projects.iter_mut().find(|p| p.id == 1000) {
            p.pinned_global = true;
        }
        if let Some(p) = self.fm.host_projects.iter_mut().find(|p| p.id == 1100) {
            p.pinned_global = true;
        }
        for pid in [1001, 1002] {
            if let Some(p) = self.fm.host_projects.iter_mut().find(|p| p.id == pid) {
                p.pinned_local = true;
            }
        }
        self.fm.pinned_favorite_sessions = self.favorites;

        self.fm.remote_peers.push(RemotePeerView {
            record: RemotePeerRecord {
                host_id: REMOTE_HOST_ID.to_owned(),
                name: "Studio Linux".to_owned(),
                os: "linux".to_owned(),
                arch: "x86_64".to_owned(),
                public_key: "bench-public-key".to_owned(),
                addresses: vec!["10.0.0.5:7420".to_owned()],
                relay_url: None,
            },
            status: RemotePeerStatus::Online,
            connected_addr: Some("10.0.0.5:7420".to_owned()),
            last_error: None,
            spaces: Vec::new(),
            sessions: Vec::new(),
            running_sessions: 3,
        });

        if let Some((name, title, agent, key)) = self.active_target {
            self.fm.open_live_session_tab(&name, &title, &agent, &key);
        }
        self.fm
    }
}

fn build_dataset(projects_expanded: bool) -> FmState {
    let mut builder = DatasetBuilder::new(projects_expanded);
    for pi in 0..PC_PROJECTS {
        let pid = 1000 + pi as u64;
        builder.push_project(ProjectSpec {
            pid,
            host: HostKind::ThisPc,
            remote_host_id: None,
            name: format!("project-{pi:02}"),
            path: format!("D:\\work\\project-{pi:02}"),
            per_project: PC_SESSIONS_PER_PROJECT,
            archived_extra: ARCHIVED_PER_PC_PROJECT,
        });
    }
    for pi in 0..WSL_PROJECTS {
        let pid = 1100 + pi as u64;
        builder.push_project(ProjectSpec {
            pid,
            host: HostKind::Wsl,
            remote_host_id: None,
            name: format!("wsl-project-{pi:02}"),
            path: format!("\\\\wsl$\\Ubuntu\\home\\dev\\project-{pi:02}"),
            per_project: WSL_SESSIONS_PER_PROJECT,
            archived_extra: 0,
        });
    }
    for pi in 0..REMOTE_PROJECTS {
        let pid = 1200 + pi as u64;
        builder.push_project(ProjectSpec {
            pid,
            host: HostKind::ThisPc,
            remote_host_id: Some(REMOTE_HOST_ID),
            name: format!("remote-project-{pi:02}"),
            path: format!("/home/dev/remote-{pi:02}"),
            per_project: REMOTE_SESSIONS_PER_PROJECT,
            archived_extra: 0,
        });
    }
    builder.finish()
}

// ---------------------------------------------------------------------------
// 被测操作
// ---------------------------------------------------------------------------

/// 复刻 `render_sidebar` / `render_host_section_inner` 的视图模型准备路径；
/// 返回本次准备产生的行数（防止编译器消除计算）。
fn sidebar_render_prep(fm: &FmState, keyboard_active: bool) -> usize {
    let mut rows = 0usize;
    let search_query = std::hint::black_box("");
    let filter = SidebarFilter::All;
    let keyboard_selected = if keyboard_active {
        navigation_item_at(fm, fm.sidebar_nav_index)
    } else {
        None
    };

    // 「常用」区块
    let fav_expanded = fm
        .sidebar_sections
        .iter()
        .find(|s| s.id == SidebarSectionId::Favorites)
        .is_some_and(|s| s.visible && s.expanded);
    if fav_expanded {
        let pinned_projects = fm.global_pinned_projects();
        let mut pinned_sessions = fm.pinned_favorite_sessions.clone();
        for sess in &mut pinned_sessions {
            sess.title = fm.resolved_favorite_session_title(sess);
        }
        rows += pinned_projects.len() + pinned_sessions.len();
    }

    // 本机 / WSL 主机区块
    for host in [HostKind::ThisPc, HostKind::Wsl] {
        let Some(section) = fm
            .sidebar_sections
            .iter()
            .find(|s| s.id == host.section_id())
        else {
            continue;
        };
        if !section.visible || !section.expanded {
            continue;
        }
        if host == HostKind::Wsl
            && fm.wsl_distros.is_empty()
            && !fm.host_projects.iter().any(|p| p.host == HostKind::Wsl)
        {
            continue;
        }
        if !host_section_visible(&fm.sidebar_host_filter, host) {
            continue;
        }
        let projects: Vec<&HostProject> = fm
            .visible_host_projects(host)
            .into_iter()
            .filter(|project| {
                project_matches_host_filter(&fm.sidebar_host_filter, project)
                    && project_visible(fm, project, search_query, filter)
            })
            .collect();
        rows += 1; // 主机行
        let active_key = fm.active_tab().chat_key();
        for proj in &projects {
            rows += 1; // 项目行
            let summary = project_status_summary(fm, proj);
            let _ = summary.any();
            let _ = keyboard_selected.as_ref()
                == Some(&SidebarNavItem::Project {
                    host,
                    project_id: proj.id,
                });
            if !proj.expanded {
                continue;
            }
            let show_all = search_query.is_empty() && filter == SidebarFilter::All;
            let sessions: Vec<&ProjectSession> = FmState::visible_sessions_for(proj)
                .into_iter()
                .filter(|session| {
                    show_all || session_matches(fm, proj, session, search_query, filter)
                })
                .collect();
            if sessions.is_empty() {
                rows += 1; // 空态行
            }
            for sess in &sessions {
                let _is_active = session_key_matches(
                    &proj.name,
                    &sess.title,
                    sess.db_session_id.as_ref(),
                    active_key,
                );
                let status = session_status_for(fm, proj, sess);
                let _ = status.any();
                let _ = keyboard_selected.as_ref()
                    == Some(&SidebarNavItem::Session {
                        project_id: proj.id,
                        session_id: sess.id,
                    });
                rows += 1; // 会话行
            }
        }
    }

    // 远端主机区块（ADR-028）
    for peer in fm
        .remote_peers
        .iter()
        .filter(|peer| remote_peer_section_visible(&fm.sidebar_host_filter, peer))
    {
        let expanded = !fm.collapsed_remote_peers.contains(&peer.record.host_id);
        rows += 1; // 远端主机行
        if !expanded {
            continue;
        }
        let projects: Vec<&HostProject> = fm
            .visible_remote_host_projects(&peer.record.host_id)
            .into_iter()
            .filter(|project| project_visible(fm, project, search_query, filter))
            .collect();
        let active_key = fm.active_tab().chat_key();
        for proj in &projects {
            rows += 1;
            let summary = project_status_summary(fm, proj);
            let _ = summary.any();
            if !proj.expanded {
                continue;
            }
            let sessions = FmState::visible_sessions_for(proj);
            for sess in &sessions {
                let _is_active = session_key_matches(
                    &proj.name,
                    &sess.title,
                    sess.db_session_id.as_ref(),
                    active_key,
                );
                let status = session_status_for(fm, proj, sess);
                let _ = status.any();
                rows += 1;
            }
        }
    }

    rows
}

// ---------------------------------------------------------------------------
// 计时与输出
// ---------------------------------------------------------------------------

struct Stats {
    median_us: f64,
    min_us: f64,
    p95_us: f64,
    max_us: f64,
}

fn measure<F: FnMut() -> usize>(mut f: F, batches: usize, iters: usize) -> (Stats, usize) {
    let mut sink = 0usize;
    let mut last = 0usize;
    for _ in 0..2 {
        for _ in 0..iters {
            last = black_box(f());
            sink ^= last;
        }
    }
    let mut samples = Vec::with_capacity(batches);
    for _ in 0..batches {
        let started = Instant::now();
        for _ in 0..iters {
            last = black_box(f());
            sink ^= last;
        }
        let elapsed = started.elapsed().as_secs_f64();
        samples.push(elapsed * 1_000_000.0 / iters as f64);
    }
    let _ = black_box(sink);
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = samples.len() / 2;
    let p95_idx = ((samples.len() * 95) / 100).min(samples.len() - 1);
    (
        Stats {
            median_us: samples[mid],
            min_us: samples[0],
            p95_us: samples[p95_idx],
            max_us: *samples.last().unwrap_or(&samples[mid]),
        },
        last,
    )
}

fn print_result(scenario: &str, stats: &Stats, allocs: Option<(usize, usize)>, rows: usize) {
    let (allocs, alloc_bytes) = allocs.unwrap_or((0, 0));
    println!(
        "RESULT scenario={scenario} median_us={:.2} min_us={:.2} p95_us={:.2} max_us={:.2} allocs={allocs} alloc_bytes={alloc_bytes} rows={rows}",
        stats.median_us, stats.min_us, stats.p95_us, stats.max_us
    );
}

fn main() {
    let batches = 21usize;
    let iters = 20usize;

    let expanded = build_dataset(true);
    let collapsed = build_dataset(false);

    let expected_expanded = sidebar_render_prep(&expanded, false);
    let expected_collapsed = sidebar_render_prep(&collapsed, false);
    println!(
        "DATASET projects={} sessions_visible={} sessions_archived={} loaded_threads={} favorites={} remote_peers={} batches={} iters_per_batch={} expanded_rows={} collapsed_rows={}",
        expanded.host_projects.len(),
        PC_PROJECTS * PC_SESSIONS_PER_PROJECT
            + WSL_PROJECTS * WSL_SESSIONS_PER_PROJECT
            + REMOTE_PROJECTS * REMOTE_SESSIONS_PER_PROJECT,
        PC_PROJECTS * ARCHIVED_PER_PC_PROJECT,
        expanded.chat_threads.len(),
        expanded.pinned_favorite_sessions.len() + 2,
        expanded.remote_peers.len(),
        batches,
        iters,
        expected_expanded,
        expected_collapsed,
    );

    let (stats, rows) = measure(|| sidebar_render_prep(&expanded, false), batches, iters);
    let allocs = measure_allocs(|| sidebar_render_prep(&expanded, false));
    print_result("render_prep_expanded", &stats, Some(allocs), rows);

    let (stats, rows) = measure(|| sidebar_render_prep(&collapsed, false), batches, iters);
    let allocs = measure_allocs(|| sidebar_render_prep(&collapsed, false));
    print_result("render_prep_collapsed", &stats, Some(allocs), rows);

    let (stats, rows) = measure(|| sidebar_render_prep(&expanded, true), batches, iters);
    let allocs = measure_allocs(|| sidebar_render_prep(&expanded, true));
    print_result("render_prep_keyboard", &stats, Some(allocs), rows);

    let query = "会话 1003";
    let (stats, rows) = measure(|| search_results(&expanded, query).len(), batches, iters);
    let allocs = measure_allocs(|| search_results(&expanded, query).len());
    print_result("search_keystroke", &stats, Some(allocs), rows);

    let (stats, rows) = measure(|| search_results(&expanded, "").len(), batches, iters);
    let allocs = measure_allocs(|| search_results(&expanded, "").len());
    print_result("search_empty", &stats, Some(allocs), rows);
}
