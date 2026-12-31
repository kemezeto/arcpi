//! 标题栏渲染准备基线基准（无 GPUI 窗口依赖）。
//!
//! 复刻 `ArcPiShell::render_tab_strip`（`crates/arcpi-ui/src/shell/titlebar.rs`）在每次
//! 标题栏渲染时对每个标签执行的纯数据/元素构建工作：标题解析、主机微标查询、拖拽载荷
//! 解析（`pinned_session_for_tab`）、图标/关闭按钮元素构建与标签 DOM id 分配。
//! 不包含 GPUI 布局/绘制与固定窗口按钮，用于衡量标题栏随标签/会话数增长的热路径。
//!
//! 运行：
//!   cargo test --release -p arcpi-ui --test titlebar_render_bench -- --nocapture
//!
//! 环境变量（可选）：
//!   TITLEBAR_BENCH_SAMPLES  采样轮数（默认 15）
//!   TITLEBAR_BENCH_RENDERS  每轮渲染次数（默认 1000）

use std::hint::black_box;
use std::time::Instant;

use arcpi_contract::SessionId;
use arcpi_host::{RemotePeerRecord, RemotePeerStatus, RemotePeerView};
use arcpi_ui::components::{agent_icon, icon, icon_button_labeled, os_icon, IconButtonSize};
use arcpi_ui::fm_state::{
    ChatThread, FmState, HostKind, HostProject, PaneTab, ProjectSession, SessionSortMode, TabKind,
    TabStripPlace,
};
use arcpi_ui::host_registry::tab_host_micro_badge;
use arcpi_ui::theme::{ArkeTheme, FmPalette};
use arcpi_ui::LucideIcon;
use gpui::prelude::*;
use gpui::SharedString;

const PROJECT_COUNT: usize = 5;
const SESSIONS_PER_PROJECT: usize = 100;
const THIS_PC_TABS: usize = 6;
const REMOTE_HOST_ID: &str = "host-1";

fn env_usize(name: &str, default: usize) -> usize {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(default)
}

fn make_project(id: u64, host: HostKind, name: &str, path: &str, remote: bool) -> HostProject {
    let sessions = (0..SESSIONS_PER_PROJECT)
        .map(|s| {
            let sid = SessionId::from_raw(format!("sess-{id}-{s:03}"));
            ProjectSession {
                id: id * 1000 + s as u64,
                title: format!("会话 {id}-{s:03}"),
                agent: match s % 4 {
                    0 => "Claude Code".to_owned(),
                    1 => "Codex".to_owned(),
                    2 => "Pi".to_owned(),
                    _ => "Gemini CLI".to_owned(),
                },
                created_rank: s as u64,
                active_rank: s as u64,
                pinned: s < 2,
                archived: false,
                db_session_id: Some(sid),
            }
        })
        .collect();
    HostProject {
        id,
        host,
        name: name.to_owned(),
        path: path.to_owned(),
        updated_rank: id,
        pinned_local: false,
        pinned_global: false,
        archived: false,
        expanded: true,
        session_sort: SessionSortMode::RecentActive,
        show_archived_sessions: false,
        db_space_id: None,
        remote_host_id: remote.then(|| REMOTE_HOST_ID.to_owned()),
        sessions,
    }
}

/// 构建贴近真实规模的工作区：5 个项目 × 100 会话 = 500 会话，10 个顶部标签
/// （6 个本机会话标签 + 1 个 WSL 会话标签 + 1 个远端会话标签 + 设置 + 新对话）。
fn build_scenario() -> FmState {
    let mut fm = FmState::new();
    fm.host_projects.clear();
    fm.tabs.clear();
    fm.chat_threads.clear();
    fm.remote_peers.clear();
    fm.settings.tab_strip_place = TabStripPlace::TitleBar;
    fm.settings_open = false;

    fm.host_projects.push(make_project(
        1,
        HostKind::ThisPc,
        "alpha-platform",
        "D:\\work\\alpha-platform",
        false,
    ));
    fm.host_projects.push(make_project(
        2,
        HostKind::ThisPc,
        "beta-service",
        "D:\\work\\beta-service",
        false,
    ));
    fm.host_projects.push(make_project(
        3,
        HostKind::ThisPc,
        "gamma-web",
        "D:\\work\\gamma-web",
        false,
    ));
    fm.host_projects.push(make_project(
        4,
        HostKind::Wsl,
        "wsl-ubuntu-proj",
        "\\\\wsl$\\Ubuntu\\home\\dev\\wsl-ubuntu-proj",
        false,
    ));
    fm.host_projects.push(make_project(
        5,
        HostKind::ThisPc,
        "remote-host-proj",
        "/home/remote/remote-host-proj",
        true,
    ));

    fm.remote_peers.push(RemotePeerView {
        record: RemotePeerRecord {
            host_id: REMOTE_HOST_ID.to_owned(),
            name: "Build Box".to_owned(),
            os: "linux".to_owned(),
            arch: "x86_64".to_owned(),
            public_key: String::new(),
            addresses: vec!["192.168.1.20:4567".to_owned()],
            relay_url: None,
        },
        status: RemotePeerStatus::Online,
        connected_addr: Some("192.168.1.20:4567".to_owned()),
        last_error: None,
        spaces: Vec::new(),
        sessions: Vec::new(),
        running_sessions: 0,
    });

    let agents = [
        "Claude Code",
        "Codex",
        "Pi",
        "Gemini CLI",
        "Qwen Code",
        "opencode",
    ];
    let mut next_tab_id = 10u64;

    // 本机会话标签：每个标签绑定真实 SQLite 会话（thread_key = SessionId），
    // 命中会话列表靠后位置，模拟 `pinned_session_for_tab` 的项目/会话扫描。
    for i in 0..THIS_PC_TABS {
        let project = &fm.host_projects[i % 3];
        let session_idx = 40 + i * 7;
        let session = &project.sessions[session_idx];
        let sid = session
            .db_session_id
            .clone()
            .expect("fixture session has db id");
        let mut thread = ChatThread::sample_for("标题栏性能基线");
        thread.db_session_id = Some(sid.clone());
        fm.chat_threads.insert(sid.as_str().to_owned(), thread);
        let tab = PaneTab::new_session(
            next_tab_id,
            &project.name,
            &session.title,
            agents[i % agents.len()],
        )
        .with_thread_key(sid.as_str());
        next_tab_id += 1;
        fm.tabs.push(tab);
    }

    // WSL 会话标签：触发 `tab_host_micro_badge` 的 WSL 分支。
    {
        let project = &fm.host_projects[3];
        let session = &project.sessions[55];
        let sid = session
            .db_session_id
            .clone()
            .expect("fixture session has db id");
        let mut thread = ChatThread::sample_for("WSL 标题栏基线");
        thread.db_session_id = Some(sid.clone());
        fm.chat_threads.insert(sid.as_str().to_owned(), thread);
        fm.tabs.push(
            PaneTab::new_session(next_tab_id, &project.name, &session.title, "Claude Code")
                .with_thread_key(sid.as_str()),
        );
        next_tab_id += 1;
    }

    // 远端会话标签：触发 `tab_host_micro_badge` 的远端主机分支，且无匹配会话（最坏全量扫描）。
    fm.tabs.push(
        PaneTab::new_session(next_tab_id, "remote-host-proj", "远端会话", "Codex")
            .with_thread_key(format!("remote:{REMOTE_HOST_ID}:sess-remote")),
    );
    next_tab_id += 1;

    fm.tabs.push(PaneTab::new_settings(next_tab_id));
    next_tab_id += 1;
    fm.tabs.push(PaneTab::new_chat(next_tab_id));

    fm.active_tab_idx = 0;
    fm
}

/// 单次标题栏渲染准备：与 `render_tab_strip` 的每标签循环体保持同序同调用。
fn titlebar_render_once(fm: &FmState, palette: &FmPalette) -> (usize, usize, usize) {
    let tab_count = fm.tabs.len();
    let active_idx = fm.active_tab_idx;
    let mut checksum = 0usize;
    let mut badge_count = 0usize;
    let mut drag_payloads = 0usize;

    for (idx, tab) in fm.tabs.iter().enumerate() {
        let is_active = idx == active_idx;
        let title = tab.display_title();
        let _show_close = tab_count > 1 || is_active;
        let icon_color = if is_active {
            palette.text()
        } else {
            palette.text_subtle()
        };

        let tab_icon = if tab.kind == TabKind::Settings {
            icon(LucideIcon::Settings, 14.0, icon_color).into_any_element()
        } else if tab.kind == TabKind::NewChat {
            icon(LucideIcon::MessageSquare, 14.0, icon_color).into_any_element()
        } else if let Some(agent) = tab.agent.as_deref() {
            agent_icon(agent, 13.0, palette).into_any_element()
        } else {
            icon(LucideIcon::HardDrive, 14.0, icon_color).into_any_element()
        };

        let host_micro_badge = tab_host_micro_badge(fm, tab);
        if let Some((os_brand, label)) = &host_micro_badge {
            badge_count += 1;
            checksum = checksum.wrapping_add(label.len());
            let badge_icon = match os_brand {
                Some(brand) => os_icon(*brand, 10.0).into_any_element(),
                None => icon(LucideIcon::Globe, 10.0, palette.text_subtle()).into_any_element(),
            };
            black_box(badge_icon);
        }

        let fav_drag = fm.pinned_session_for_tab(idx);
        if let Some(fav) = fav_drag.as_ref() {
            drag_payloads += 1;
            checksum = checksum
                .wrapping_add(fav.chat_key.len())
                .wrapping_add(fav.title.len())
                .wrapping_add(fav.agent.len())
                .wrapping_add(fav.project_name.len());
        }

        let tab_id = SharedString::from(format!("tab-{}", tab.id));
        let close_btn = icon_button_labeled(
            format!("tab-close-{}", tab.id),
            LucideIcon::X,
            "关闭标签页",
            IconButtonSize::Small,
            false,
            true,
            palette,
        );

        checksum = checksum.wrapping_add(title.len());
        black_box(tab_id);
        black_box(tab_icon);
        black_box(close_btn);
    }

    (checksum, badge_count, drag_payloads)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).ceil() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn median(sorted: &[f64]) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let mid = sorted.len() / 2;
    if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

fn time_component<F: FnMut()>(renders: usize, mut f: F) -> f64 {
    let start = Instant::now();
    for _ in 0..renders {
        f();
    }
    start.elapsed().as_secs_f64() * 1e6 / renders as f64
}

#[test]
fn titlebar_render_baseline() {
    let fm = build_scenario();
    let palette = FmPalette::for_arke_theme(ArkeTheme::Dark);
    let samples = env_usize("TITLEBAR_BENCH_SAMPLES", 15);
    let renders = env_usize("TITLEBAR_BENCH_RENDERS", 1000);

    // 场景自检，保证基准跑在预期输入上。
    assert_eq!(fm.host_projects.len(), PROJECT_COUNT);
    assert_eq!(fm.tabs.len(), 10);
    assert_eq!(
        fm.host_projects
            .iter()
            .map(|p| p.sessions.len())
            .sum::<usize>(),
        500
    );
    let (_, badges, drag_payloads) = titlebar_render_once(&fm, &palette);
    assert_eq!(badges, 2, "WSL 与远端标签应各产生 1 个主机微标");
    assert_eq!(drag_payloads, 8, "8 个工作区标签应解析出拖拽载荷");

    // 预热，避免首轮分配器/缓存冷启动。
    for _ in 0..32 {
        black_box(titlebar_render_once(&fm, &palette));
    }

    println!(
        "[titlebar-bench] profile={} tabs={} projects={} sessions={} tab_strip=TitleBar theme=Dark",
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        },
        fm.tabs.len(),
        fm.host_projects.len(),
        fm.host_projects
            .iter()
            .map(|p| p.sessions.len())
            .sum::<usize>(),
    );

    let mut sample_us = Vec::with_capacity(samples);
    for sample in 0..samples {
        let start = Instant::now();
        for _ in 0..renders {
            black_box(titlebar_render_once(&fm, &palette));
        }
        let elapsed = start.elapsed();
        let us = elapsed.as_secs_f64() * 1e6 / renders as f64;
        sample_us.push(us);
        println!(
            "[titlebar-bench] sample {:>2}/{}: {:9.2} us/render ({} renders, {:.2} ms)",
            sample + 1,
            samples,
            us,
            renders,
            elapsed.as_secs_f64() * 1e3
        );
    }

    let mut sorted = sample_us.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let med = median(&sorted);
    let p95 = percentile(&sorted, 0.95);
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let spread_pct = if med > 0.0 {
        (max - min) / med * 100.0
    } else {
        0.0
    };
    println!(
        "[titlebar-bench] summary median={:.2} us/render p95={:.2} min={:.2} max={:.2} spread={:.1}%",
        med, p95, min, max, spread_pct
    );
    // 粗略防回归护栏（极宽松，仅拦截数量级退化；调试构建也适用）。
    assert!(
        med < 50_000.0,
        "titlebar render preparation median {med:.2} us exceeded 50 ms guard"
    );

    // 分项拆解（单独计时，避免逐调用计时开销干扰主指标）。
    let detail_renders = renders.max(100);
    let title_us = time_component(detail_renders, || {
        let mut n = 0usize;
        for tab in &fm.tabs {
            n = n.wrapping_add(tab.display_title().len());
        }
        black_box(n);
    });
    let badge_us = time_component(detail_renders, || {
        let mut n = 0usize;
        for tab in &fm.tabs {
            if let Some((brand, label)) = tab_host_micro_badge(&fm, tab) {
                n = n.wrapping_add(label.len() + brand.is_some() as usize);
            }
        }
        black_box(n);
    });
    let pinned_us = time_component(detail_renders, || {
        let mut n = 0usize;
        for idx in 0..fm.tabs.len() {
            if let Some(fav) = fm.pinned_session_for_tab(idx) {
                n = n.wrapping_add(fav.project_name.len());
            }
        }
        black_box(n);
    });
    let icon_us = time_component(detail_renders, || {
        for tab in &fm.tabs {
            let el = if tab.kind == TabKind::Settings {
                icon(LucideIcon::Settings, 14.0, palette.text()).into_any_element()
            } else if tab.kind == TabKind::NewChat {
                icon(LucideIcon::MessageSquare, 14.0, palette.text()).into_any_element()
            } else if let Some(agent) = tab.agent.as_deref() {
                agent_icon(agent, 13.0, &palette).into_any_element()
            } else {
                icon(LucideIcon::HardDrive, 14.0, palette.text()).into_any_element()
            };
            black_box(el);
        }
    });
    let id_us = time_component(detail_renders, || {
        for tab in &fm.tabs {
            black_box(SharedString::from(format!("tab-{}", tab.id)));
        }
    });
    let close_us = time_component(detail_renders, || {
        for tab in &fm.tabs {
            black_box(icon_button_labeled(
                format!("tab-close-{}", tab.id),
                LucideIcon::X,
                "关闭标签页",
                IconButtonSize::Small,
                false,
                true,
                &palette,
            ));
        }
    });
    println!(
        "[titlebar-bench] breakdown us/render: display_title={:.2} tab_host_micro_badge={:.2} pinned_session_for_tab={:.2} icon_elements={:.2} tab_id={:.2} close_button={:.2}",
        title_us, badge_us, pinned_us, icon_us, id_us, close_us
    );
}
