//! 工作区虚拟位置（主页 / 此电脑 / WSL / bot）的只读视图渲染。

use arcpi_core::AgentProfileRecord;
use gpui::{div, prelude::*, px, AnyElement, SharedString, Window};

use crate::components::{button, card, icon, ButtonSize, ButtonVariant};
use crate::fm_state::permission_mode_label;
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, FS_12, FS_13, FS_14, FS_15, FS_24, FW_STRONG, R_8, S_12, S_16, S_2, S_20, S_24, S_4,
    S_6, S_8,
};

/// 主页项目卡片数据（含 WSL 与置顶标记）。
#[derive(Debug, Clone)]
pub struct HomeProject {
    pub name: String,
    pub path: String,
    pub is_wsl: bool,
    pub pinned: bool,
}

/// 主页最近会话入口。
#[derive(Debug, Clone)]
pub struct HomeRecentSession {
    pub project_id: u64,
    pub session_id: u64,
    pub title: String,
    pub project_name: String,
    pub agent: String,
}

pub fn local_drives() -> Vec<String> {
    (b'C'..=b'Z')
        .filter_map(|letter| {
            let root = format!("{}:\\", letter as char);
            std::path::Path::new(&root).exists().then_some(root)
        })
        .collect()
}

fn place_heading(title: &'static str, desc: &'static str, palette: &FmPalette) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(S_4))
        .child(
            div()
                .text_size(px(FS_24))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child(title),
        )
        .child(
            div()
                .text_size(px(FS_14))
                .text_color(palette.text_subtle())
                .child(desc),
        )
}

fn section_title(title: &'static str, palette: &FmPalette) -> impl IntoElement {
    div()
        .text_size(px(FS_15))
        .font_weight(FW_STRONG)
        .text_color(palette.text())
        .child(title)
}

fn agent_kind_label(kind: arcpi_contract::AgentKind) -> &'static str {
    match kind {
        arcpi_contract::AgentKind::Claude => "Claude Code",
        arcpi_contract::AgentKind::Codex => "Codex",
        arcpi_contract::AgentKind::Pi => "Pi",
    }
}

/// 主页：真实项目（本机 + WSL）、真实 WSL 状态与 Agent 模板概览。
#[allow(clippy::too_many_arguments)]
pub fn render_home_view(
    id_prefix: &str,
    projects: &[HomeProject],
    recent_sessions: &[HomeRecentSession],
    profiles: &[AgentProfileRecord],
    wsl_distros: &[arcpi_contract::WslDistroInfo],
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_open_session: impl Fn(u64, u64, &mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let fav_colors = [
        palette.fav_desktop,
        palette.fav_downloads,
        palette.fav_docs,
        palette.fav_pictures,
        palette.fav_music,
        palette.fav_videos,
    ];
    let hover_bg = palette.wash_strong();
    let mut ordered: Vec<HomeProject> = projects.to_vec();
    ordered.sort_by_key(|p| !p.pinned);

    let project_cards: Vec<AnyElement> = ordered
        .iter()
        .enumerate()
        .take(12)
        .map(|(i, project)| {
            let nav = on_navigate.clone();
            let target = project.path.clone();
            let color = fav_colors[i % fav_colors.len()];
            let body = card(palette)
                .id(SharedString::from(format!("{id_prefix}-home-proj-{i}")))
                .w(px(240.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, w, cx| nav(target.clone(), w, cx))
                .child(
                    div()
                        .size(px(36.0))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .child(icon(LucideIcon::FolderCode, 18.0, color)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .overflow_hidden()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(project.name.clone()),
                                )
                                .when(project.pinned, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .px(px(S_4))
                                            .rounded(px(R_8))
                                            .bg(palette.signal_wash())
                                            .text_size(px(FS_12))
                                            .text_color(palette.signal())
                                            .child("置顶"),
                                    )
                                })
                                .when(project.is_wsl, |el| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .px(px(S_4))
                                            .rounded(px(R_8))
                                            .bg(palette.wash())
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child("WSL"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(project.path.clone()),
                        ),
                );
            body.into_any_element()
        })
        .collect();

    let recent_cards: Vec<AnyElement> = recent_sessions
        .iter()
        .enumerate()
        .take(6)
        .map(|(i, session)| {
            let open = on_open_session.clone();
            let pid = session.project_id;
            let sid = session.session_id;
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-home-recent-{i}")))
                .w(px(260.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, w, cx| open(pid, sid, w, cx))
                .child(icon(LucideIcon::MessageSquare, 18.0, palette.signal()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(session.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(format!("{} · {}", session.project_name, session.agent)),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let default_wsl = wsl_distros
        .iter()
        .find(|d| d.is_default)
        .or_else(|| wsl_distros.first());
    let wsl_subtitle = match default_wsl {
        Some(d) if wsl_distros.len() > 1 => {
            format!("{} 个发行版 · 默认 {}", wsl_distros.len(), d.name)
        }
        Some(d) => format!("默认发行版 {}", d.name),
        None => "尚未探测发行版，点击查看".to_owned(),
    };

    let profile_cards: Vec<AnyElement> = profiles
        .iter()
        .enumerate()
        .take(6)
        .map(|(i, profile)| {
            let version = profile
                .detected_version
                .clone()
                .unwrap_or_else(|| "未检测".to_owned());
            let sub = format!(
                "{} · {} · {}",
                agent_kind_label(profile.kind),
                permission_mode_label(profile.permission_mode),
                version
            );
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-home-bot-{i}")))
                .w(px(220.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(icon(
                    LucideIcon::Bot,
                    18.0,
                    match profile.kind {
                        arcpi_contract::AgentKind::Claude => palette.signal(),
                        arcpi_contract::AgentKind::Codex => palette.diff_unique(),
                        arcpi_contract::AgentKind::Pi => palette.success,
                    },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(profile.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(sub),
                        ),
                )
                .into_any_element()
        })
        .collect();

    let nav_this_pc = on_navigate.clone();
    let nav_wsl = on_navigate.clone();
    let nav_bot = on_navigate;

    div()
        .id("workspace-home-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_20))
        .overflow_y_scroll()
        .child(place_heading(
            "主页",
            "ArcPi 工作台首页 · 快速进入真实项目、WSL 与 Agent 模板",
            palette,
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title("项目", palette))
                .when(project_cards.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child("还没有项目：在左侧“此电脑”或“WSL”中添加项目目录后会显示在这里。"),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(S_8))
                        .children(project_cards),
                ),
        )
        .when(!recent_cards.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_8))
                    .child(section_title("最近会话", palette))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(S_8))
                            .children(recent_cards),
                    ),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_title("此电脑与 WSL", palette))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(S_8))
                        .child(
                            card(palette)
                                .id(SharedString::from(format!("{id_prefix}-home-this-pc")))
                                .w(px(240.0))
                                .p(px(S_12))
                                .flex()
                                .items_center()
                                .gap(px(S_12))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_, w, cx| {
                                    nav_this_pc("此电脑".to_owned(), w, cx)
                                })
                                .child(icon(LucideIcon::HardDrive, 20.0, palette.text_muted()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .text_color(palette.text())
                                                .child("此电脑"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .child("浏览本机磁盘与本地目录"),
                                        ),
                                ),
                        )
                        .child(
                            card(palette)
                                .id(SharedString::from(format!("{id_prefix}-home-wsl")))
                                .w(px(260.0))
                                .p(px(S_12))
                                .flex()
                                .items_center()
                                .gap(px(S_12))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_, w, cx| nav_wsl("WSL".to_owned(), w, cx))
                                .child(icon(LucideIcon::Terminal, 20.0, palette.text_muted()))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .text_color(palette.text())
                                                .child("WSL"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .child(wsl_subtitle),
                                        ),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(section_title("Agent 模板", palette))
                        .child(
                            div()
                                .id(SharedString::from(format!("{id_prefix}-home-bot-open")))
                                .px(px(S_6))
                                .py(px(S_2))
                                .rounded(px(R_8))
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash_strong()))
                                .on_click(move |_, w, cx| nav_bot("bot".to_owned(), w, cx))
                                .child("查看全部"),
                        ),
                )
                .when(profile_cards.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child("尚未配置 Agent 模板；可在设置 → Agent 中新增 Claude Code / Codex / Pi 模板。"),
                    )
                })
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(S_8))
                        .children(profile_cards),
                ),
        )
        .into_any_element()
}

/// 此电脑：真实本地驱动器入口。
pub fn render_this_pc_view(
    id_prefix: &str,
    drives: &[String],
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let hover_bg = palette.wash_strong();
    let cards: Vec<AnyElement> = drives
        .iter()
        .enumerate()
        .map(|(i, root)| {
            let nav = on_navigate.clone();
            let target = root.clone();
            let label = root.trim_end_matches('\\').to_owned();
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-drive-{i}")))
                .w(px(220.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, w, cx| nav(target.clone(), w, cx))
                .child(icon(LucideIcon::HardDrive, 20.0, palette.text_muted()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child("本地磁盘"),
                        ),
                )
                .into_any_element()
        })
        .collect();
    div()
        .id("workspace-this-pc-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_16))
        .overflow_y_scroll()
        .child(place_heading(
            "此电脑",
            "本机可用磁盘与本地目录入口",
            palette,
        ))
        .when(cards.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("未检测到可用本地磁盘"),
            )
        })
        .child(div().flex().flex_wrap().gap(px(S_8)).children(cards))
        .into_any_element()
}

/// WSL：真实发行版探测结果与 WSL 项目入口。
#[allow(clippy::too_many_arguments)]
pub fn render_wsl_place_view(
    id_prefix: &str,
    distros: &[arcpi_contract::WslDistroInfo],
    projects: &[HomeProject],
    loading: bool,
    error: Option<&str>,
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_probe: impl Fn(&mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let hover_bg = palette.wash_strong();
    let probe = on_probe.clone();
    let distro_rows: Vec<AnyElement> = distros
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let dot_color = match d.state {
                arcpi_contract::WslDistroState::Running => palette.success,
                arcpi_contract::WslDistroState::Installing => palette.warning,
                _ => palette.text_disabled(),
            };
            let desc = format!(
                "WSL{} · {}{}",
                d.version,
                d.state.label_zh(),
                if d.is_default { " · 默认" } else { "" }
            );
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-wsl-distro-{i}")))
                .w(px(260.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(div().size(px(8.0)).rounded_full().bg(dot_color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(d.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(desc),
                        ),
                )
                .into_any_element()
        })
        .collect();
    let project_cards: Vec<AnyElement> = projects
        .iter()
        .enumerate()
        .map(|(i, project)| {
            let nav = on_navigate.clone();
            let target = project.path.clone();
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-wsl-proj-{i}")))
                .w(px(280.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .cursor_pointer()
                .hover(move |s| s.bg(hover_bg))
                .on_click(move |_, w, cx| nav(target.clone(), w, cx))
                .child(icon(LucideIcon::FolderCode, 18.0, palette.fav_desktop))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(project.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(project.path.clone()),
                        ),
                )
                .into_any_element()
        })
        .collect();
    div()
        .id("workspace-wsl-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_16))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(place_heading("WSL", "本机 WSL2 发行版与 WSL 项目", palette))
                .child(
                    button(
                        format!("{id_prefix}-wsl-probe"),
                        if loading { "探测中…" } else { "探测发行版" },
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(move |_, w, cx| probe(w, cx)),
                ),
        )
        .when_some(error.map(str::to_owned), |el, msg| {
            el.child(
                div()
                    .px(px(S_12))
                    .py(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .child(section_title("发行版", palette))
        .when(distro_rows.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child(if loading {
                        "正在调用 wsl.exe 探测发行版…"
                    } else {
                        "尚未探测到 WSL 发行版；点击右上角“探测发行版”或在设置 → 远程中开启自动探测。"
                    }),
            )
        })
        .child(div().flex().flex_wrap().gap(px(S_8)).children(distro_rows))
        .child(section_title("WSL 项目", palette))
        .when(project_cards.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("还没有 WSL 项目：可在左侧 WSL 分组中添加项目目录。"),
            )
        })
        .child(div().flex().flex_wrap().gap(px(S_8)).children(project_cards))
        .into_any_element()
}

/// bot：真实 Agent 模板总览。
pub fn render_bot_place_view(
    id_prefix: &str,
    profiles: &[AgentProfileRecord],
    palette: &FmPalette,
    on_open_settings: impl Fn(&mut Window, &mut gpui::App) + 'static + Clone,
) -> AnyElement {
    let open_settings = on_open_settings.clone();
    let cards: Vec<AnyElement> = profiles
        .iter()
        .enumerate()
        .map(|(i, profile)| {
            let version = profile
                .detected_version
                .clone()
                .unwrap_or_else(|| "未检测".to_owned());
            let model = profile
                .default_model
                .clone()
                .unwrap_or_else(|| "默认模型".to_owned());
            card(palette)
                .id(SharedString::from(format!("{id_prefix}-bot-profile-{i}")))
                .w(px(300.0))
                .p(px(S_12))
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(icon(
                    LucideIcon::Bot,
                    20.0,
                    match profile.kind {
                        arcpi_contract::AgentKind::Claude => palette.signal(),
                        arcpi_contract::AgentKind::Codex => palette.diff_unique(),
                        arcpi_contract::AgentKind::Pi => palette.success,
                    },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(profile.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(format!(
                                    "{} · {} · {}",
                                    agent_kind_label(profile.kind),
                                    permission_mode_label(profile.permission_mode),
                                    version
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(format!(
                                    "模型：{model} · 可执行文件：{}",
                                    profile.executable
                                )),
                        ),
                )
                .into_any_element()
        })
        .collect();
    div()
        .id("workspace-bot-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_16))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(place_heading(
                    "bot",
                    "已配置的 Agent 模板与检测状态",
                    palette,
                ))
                .child(
                    button(
                        format!("{id_prefix}-bot-settings"),
                        "管理模板",
                        Some(LucideIcon::Settings),
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(move |_, w, cx| open_settings(w, cx)),
                ),
        )
        .when(cards.is_empty(), |el| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("尚未配置 Agent 模板；可在设置 → Agent 中新增。"),
            )
        })
        .child(div().flex().flex_wrap().gap(px(S_8)).children(cards))
        .into_any_element()
}
