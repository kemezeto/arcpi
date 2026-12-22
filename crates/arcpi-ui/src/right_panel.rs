use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::{icon, icon_button, keycap, IconButtonSize};
use crate::file_icons::render_file_icon_for_name;
use crate::fm_state::{format_file_size, FmState, RightPanelMode};
use crate::fm_views::render_folder_icon;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_12, R_8, R_PAPER, S_12, S_16,
    S_2, S_20, S_4, S_6, S_8,
};

pub const MAIN_MIN_WIDTH: f32 = 360.0;
pub const RIGHT_PANEL_MIN_WIDTH: f32 = 280.0;
pub const RIGHT_PANEL_WIDTH: f32 = 344.0;
pub const RIGHT_PANEL_WIDTH_WIDE: f32 = 468.0;
pub const RIGHT_PANEL_MAX_HARD: f32 = 900.0;
pub const SPLITTER_W: f32 = 8.0;

/// 按容器可用宽度钳制右侧拓展栏宽度，同时保证主内容区与拓展栏满足最小宽度限制。
pub fn clamp_right_panel_width(desired: f32, container_w: f32) -> f32 {
    let max_w = (container_w - MAIN_MIN_WIDTH - SPLITTER_W)
        .clamp(RIGHT_PANEL_MIN_WIDTH, RIGHT_PANEL_MAX_HARD);
    desired.clamp(RIGHT_PANEL_MIN_WIDTH, max_w)
}

/// 新建对话页与进行中对话页共用的右上角拓展按钮（网格预留 / 项目文件目录 / 未展开时显示侧边面板启动器）。
pub fn render_chat_corner_actions(
    fm: &FmState,
    id_prefix: &'static str,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let apps_active = fm.right_panel.open && fm.right_panel.mode == RightPanelMode::Apps;
    let files_active = fm.right_panel.open && fm.right_panel.mode == RightPanelMode::Files;

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .child(
            icon_button(
                format!("{id_prefix}-top-apps"),
                LucideIcon::LayoutGrid,
                IconButtonSize::Medium,
                apps_active,
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.toggle_right_panel_mode(RightPanelMode::Apps);
                cx.notify();
            })),
        )
        .child(
            icon_button(
                format!("{id_prefix}-top-folder"),
                LucideIcon::Folder,
                IconButtonSize::Medium,
                files_active,
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.toggle_right_panel_mode(RightPanelMode::Files);
                cx.notify();
            })),
        )
        .when(!fm.right_panel.open, |el| {
            el.child(
                icon_button(
                    format!("{id_prefix}-top-panel"),
                    LucideIcon::PanelRight,
                    IconButtonSize::Medium,
                    false,
                    true,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.toggle_right_panel_mode(RightPanelMode::Launcher);
                    cx.notify();
                })),
            )
        })
}

enum LauncherHint {
    Shortcut(&'static str),
    Disabled(&'static str),
}

fn launcher_row(
    id: &'static str,
    glyph: LucideIcon,
    label: &'static str,
    hint: LauncherHint,
    target: Option<RightPanelMode>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let disabled = matches!(hint, LauncherHint::Disabled(_));
    let fg = if disabled {
        palette.text_disabled()
    } else {
        palette.text()
    };
    let icon_fg = if disabled {
        palette.text_disabled()
    } else {
        palette.text_muted()
    };

    let mut row = div()
        .id(id)
        .w_full()
        .h(px(36.0))
        .px(px(S_12))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .text_size(px(FS_14))
        .text_color(fg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_12))
                .child(icon(glyph, 15.0, icon_fg))
                .child(label),
        )
        .child(match hint {
            LauncherHint::Shortcut(k) => keycap(k, palette).into_any_element(),
            LauncherHint::Disabled(note) => div()
                .text_size(px(FS_12))
                .text_color(palette.text_disabled())
                .child(note)
                .into_any_element(),
        });

    if let Some(mode) = target {
        row = row
            .cursor_pointer()
            .hover(|s| s.bg(palette.wash()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.set_right_panel_mode(mode);
                cx.notify();
            }));
    }

    row.into_any_element()
}

fn render_launcher(palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    div()
        .id("rp-launcher-scroll")
        .flex_1()
        .min_h_0()
        .w_full()
        .px(px(S_20))
        .py(px(S_20))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(S_20))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(S_8))
                .child(icon(LucideIcon::PanelRight, 24.0, palette.text_subtle()))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("在侧边面板里打开"),
                )
                .child(
                    div()
                        .max_w(px(230.0))
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child("会话旁边打开的东西都排在一排标签里，智能体打开的也在这里。"),
                ),
        )
        .child(
            div()
                .w_full()
                .max_w(px(276.0))
                .p(px(S_6))
                .rounded(px(R_12))
                .bg(palette.overlay())
                .border_1()
                .border_color(palette.line())
                .shadow(palette.elev_float())
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(launcher_row(
                    "rp-open-term",
                    LucideIcon::Terminal,
                    "终端",
                    LauncherHint::Shortcut("T"),
                    Some(RightPanelMode::Terminal),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-web",
                    LucideIcon::Globe,
                    "网页",
                    LauncherHint::Shortcut("P"),
                    Some(RightPanelMode::Web),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-mobile",
                    LucideIcon::Laptop,
                    "移动设备",
                    LauncherHint::Disabled("仅这台电脑的项目"),
                    None,
                    palette,
                    cx,
                ))
                .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
                .child(launcher_row(
                    "rp-open-files",
                    LucideIcon::Folder,
                    "文件",
                    LauncherHint::Shortcut("F"),
                    Some(RightPanelMode::Files),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-git",
                    LucideIcon::ArrowUpDown,
                    "Git",
                    LauncherHint::Shortcut("G"),
                    Some(RightPanelMode::Git),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-board",
                    LucideIcon::LayoutGrid,
                    "看板",
                    LauncherHint::Shortcut("B"),
                    Some(RightPanelMode::Apps),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-artifacts",
                    LucideIcon::Star,
                    "产物",
                    LauncherHint::Shortcut("A"),
                    Some(RightPanelMode::Artifacts),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-sidechat",
                    LucideIcon::MessageSquare,
                    "侧聊",
                    LauncherHint::Shortcut("Ctrl+J"),
                    Some(RightPanelMode::SideChat),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-requests",
                    LucideIcon::ChartColumn,
                    "请求",
                    LauncherHint::Shortcut("R"),
                    Some(RightPanelMode::Requests),
                    palette,
                    cx,
                ))
                .child(launcher_row(
                    "rp-open-desktop",
                    LucideIcon::HardDrive,
                    "电脑",
                    LauncherHint::Disabled("智能体用电脑时"),
                    None,
                    palette,
                    cx,
                )),
        )
        .into_any_element()
}

fn render_files_browser(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let browse_label = fm
        .right_panel
        .browse_path
        .clone()
        .unwrap_or_else(|| "未选择项目目录".to_owned());
    let entries = fm.right_panel.entries.clone();
    let error = fm.right_panel.load_error.clone();

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        // 顶部路径导航栏（返回上级 / 当前路径 / 刷新）
        .child(
            div()
                .w_full()
                .px(px(S_8))
                .py(px(S_6))
                .border_b_1()
                .border_color(palette.line())
                .flex()
                .flex_none()
                .items_center()
                .gap(px(S_4))
                .child(
                    icon_button(
                        "rp-files-up",
                        LucideIcon::ArrowUp,
                        IconButtonSize::Compact,
                        false,
                        true,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.navigate_right_panel_parent();
                        cx.notify();
                    })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(S_6))
                        .py(px(3.0))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .mono_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .truncate()
                        .child(browse_label),
                )
                .child(
                    icon_button(
                        "rp-files-refresh",
                        LucideIcon::RefreshCw,
                        IconButtonSize::Compact,
                        false,
                        true,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.refresh_right_panel_files(None);
                        cx.notify();
                    })),
                ),
        )
        // 真实目录内容列表
        .child(
            div()
                .id("rp-files-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(S_8))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .when_some(error, |el, msg| {
                    el.child(
                        div()
                            .p(px(S_12))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child(msg),
                    )
                })
                .when(
                    entries.is_empty() && fm.right_panel.load_error.is_none(),
                    |el| {
                        el.child(
                            div()
                                .p(px(S_16))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("此目录为空"),
                        )
                    },
                )
                .children(entries.into_iter().enumerate().map(|(idx, item)| {
                    let is_dir = item.is_dir;
                    let next_path = item.path.clone();
                    div()
                        .id(SharedString::from(format!("rp-entry-{idx}")))
                        .w_full()
                        .h(px(32.0))
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash()))
                        .when(is_dir, |el| {
                            el.on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.refresh_right_panel_files(Some(next_path.clone()));
                                cx.notify();
                            }))
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(if is_dir {
                                    render_folder_icon(palette, 15.0, false).into_any_element()
                                } else {
                                    render_file_icon_for_name(&item.name, 16.0)
                                })
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .text_color(if is_dir {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .truncate()
                                        .child(item.name),
                                ),
                        )
                        .when(!is_dir, |el| {
                            el.child(
                                div()
                                    .ui_font()
                                    .flex_none()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(format_file_size(item.size_bytes)),
                            )
                        })
                })),
        )
        .into_any_element()
}

fn render_placeholder(fm: &FmState, mode: RightPanelMode, palette: &FmPalette) -> AnyElement {
    let (glyph, title, desc) = match mode {
        RightPanelMode::Apps => (
            LucideIcon::LayoutGrid,
            "看板（预留）",
            "首个按钮拓展区已就绪，后续功能按需接入。",
        ),
        RightPanelMode::Terminal => (
            LucideIcon::Terminal,
            "侧边终端",
            "将在接入真实 PTY / 子进程通道后启用。",
        ),
        RightPanelMode::Web => (
            LucideIcon::Globe,
            "网页预览",
            "用于并排查看本地开发服务或文档。",
        ),
        RightPanelMode::Git => {
            let tab_key = fm.active_tab().path.clone();
            let branch = fm
                .chat_threads
                .get(&tab_key)
                .and_then(|t| t.git_branch.clone())
                .unwrap_or_else(|| "未检测到 Git 分支".to_owned());
            return div()
                .flex_1()
                .min_h_0()
                .w_full()
                .p(px(S_16))
                .flex()
                .flex_col()
                .gap(px(S_12))
                .child(
                    div()
                        .p(px(S_12))
                        .rounded(px(R_12))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_col()
                        .gap(px(S_6))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child("当前分支"),
                        )
                        .child(
                            div()
                                .mono_font()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(branch),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child("变更列表与提交操作将于下一步接入真实 Git 视图。"),
                )
                .into_any_element();
        }
        RightPanelMode::Artifacts => (
            LucideIcon::Star,
            "产物",
            "集中浏览本次会话生成的文档与附件。",
        ),
        RightPanelMode::SideChat => (
            LucideIcon::MessageSquare,
            "侧聊",
            "在不打断主任务的前提下发起轻量追问。",
        ),
        RightPanelMode::Requests => (
            LucideIcon::ChartColumn,
            "请求计量",
            "汇总本会话每次请求的耗时、Token 与缓存命中。",
        ),
        RightPanelMode::Launcher | RightPanelMode::Files => (LucideIcon::PanelRight, "", ""),
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(S_20))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(S_8))
        .child(icon(glyph, 24.0, palette.text_subtle()))
        .child(
            div()
                .text_size(px(FS_15))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child(title),
        )
        .child(
            div()
                .max_w(px(230.0))
                .text_size(px(FS_13))
                .text_color(palette.text_subtle())
                .child(desc),
        )
        .into_any_element()
}

/// 聊天右侧拓展面板（与主内容区并排、弹簧动画宽度裁剪；拖动或静止时自适应铺满以消除边框裁剪）。
pub fn render_right_panel(
    fm: &FmState,
    current_w: f32,
    fixed_inner_w: Option<f32>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let mode = fm.right_panel.mode;
    let body = match mode {
        RightPanelMode::Launcher => render_launcher(palette, cx),
        RightPanelMode::Files => render_files_browser(fm, palette, cx),
        other => render_placeholder(fm, other, palette),
    };

    let inner = div().h_full().flex().flex_col();
    let inner = match fixed_inner_w {
        Some(w) => inner.w(px(w)),
        None => inner.w_full(),
    };

    div()
        .w(px(current_w.max(0.0)))
        .h_full()
        .flex_none()
        .rounded(px(R_PAPER))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            inner
                // 顶栏（左 `+` 与当前标签，右保留收起按钮）
                .child(
                    div()
                        .h(px(44.0))
                        .w_full()
                        .px(px(S_12))
                        .border_b_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    icon_button(
                                        "rp-new-launcher",
                                        LucideIcon::Plus,
                                        IconButtonSize::Medium,
                                        mode == RightPanelMode::Launcher,
                                        true,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.fm.set_right_panel_mode(RightPanelMode::Launcher);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when(mode != RightPanelMode::Launcher, |el| {
                                    el.child(
                                        div()
                                            .px(px(S_8))
                                            .py(px(3.0))
                                            .rounded(px(R_8))
                                            .bg(palette.wash_strong())
                                            .text_size(px(FS_12))
                                            .font_weight(FW_STRONG)
                                            .text_color(palette.text())
                                            .child(mode.label()),
                                    )
                                }),
                        )
                        .child(
                            div().flex().items_center().gap(px(S_4)).child(
                                icon_button(
                                    "rp-close-btn",
                                    LucideIcon::PanelRight,
                                    IconButtonSize::Medium,
                                    true,
                                    true,
                                    palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.right_panel_drag = None;
                                        this.fm.close_right_panel();
                                        cx.notify();
                                    },
                                )),
                            ),
                        ),
                )
                .child(body),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_right_panel_width_respects_both_min_widths() {
        const {
            assert!(RIGHT_PANEL_MIN_WIDTH <= RIGHT_PANEL_WIDTH);
            assert!(RIGHT_PANEL_WIDTH <= RIGHT_PANEL_WIDTH_WIDE);
            assert!(960.0 - 248.0 - 4.0 >= MAIN_MIN_WIDTH + SPLITTER_W + RIGHT_PANEL_MIN_WIDTH);
        }

        // 下限钳制
        assert_eq!(
            clamp_right_panel_width(120.0, 1200.0),
            RIGHT_PANEL_MIN_WIDTH
        );
        // 上限钳制（为主内容区保留 MAIN_MIN_WIDTH）
        assert_eq!(
            clamp_right_panel_width(700.0, 900.0),
            900.0 - MAIN_MIN_WIDTH - SPLITTER_W
        );
        // 正常区间原样保留
        assert_eq!(clamp_right_panel_width(420.0, 1000.0), 420.0);
        // 极窄容器兜底保持拓展栏最小宽度
        assert_eq!(clamp_right_panel_width(400.0, 500.0), RIGHT_PANEL_MIN_WIDTH);
        // 宽屏硬上限
        assert_eq!(
            clamp_right_panel_width(1200.0, 2400.0),
            RIGHT_PANEL_MAX_HARD
        );
    }
}
