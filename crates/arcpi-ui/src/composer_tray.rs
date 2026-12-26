use gpui::{div, prelude::*, px, rgb, AnyElement, ClipboardItem, Context, SharedString};

use crate::components::{circular_progress_ring, icon};
use crate::fm_state::{FmOverlay, HostKind, ToastNotice};
use crate::fm_views::render_folder_icon;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_12, R_8, S_12, S_4, S_6, S_8};

/// 格式化托盘中的宿主标签；WSL 项目若可解析 UNC 路径则附带具体发行版名称。
pub(crate) fn format_host_tray_label(host: HostKind, project_path: Option<&str>) -> String {
    match host {
        HostKind::ThisPc => "本机".to_owned(),
        HostKind::Wsl => project_path
            .and_then(arcpi_contract::parse_wsl_unc_path)
            .map(|parsed| format!("WSL · {}", parsed.distro))
            .unwrap_or_else(|| "WSL".to_owned()),
    }
}

/// 输出速度徽章是否应直接展示在输入托盘栏右侧。
pub(crate) fn should_show_speed_pill(
    enabled: bool,
    tok_per_sec: u32,
    turn_requests: u32,
    session_requests: u32,
) -> bool {
    enabled && (tok_per_sec > 0 || turn_requests > 0 || session_requests > 0)
}

/// 上下文用量徽章是否应直接展示在输入托盘栏右侧。
pub(crate) fn should_show_context_pill(
    enabled: bool,
    has_context_window: bool,
    is_live: bool,
    context_pct: u8,
) -> bool {
    enabled && (has_context_window || (!is_live && context_pct > 0))
}

pub(crate) struct ActiveChatTrayProps {
    pub host_brand: arcpi_kit::OsBrandIcon,
    pub host_label: SharedString,
    pub project_label: SharedString,
    pub project_path: Option<String>,
    pub git_branch: Option<String>,
    pub git_ahead: usize,
    pub show_speed_btn: bool,
    pub tok_per_sec: u32,
    pub show_context_btn: bool,
    pub context_pct: u8,
    pub git_open: bool,
    pub speed_open: bool,
    pub context_open: bool,
    pub more_open: bool,
}

/// 渲染正式对话页输入卡片下方的元信息托盘栏（左：宿主 / 项目 / Git 分支；右：输出速度 / 上下文 / 更多）。
pub(crate) fn render_active_chat_tray(
    props: ActiveChatTrayProps,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let project_path_for_tip = props.project_path.clone();
    let project_path_for_click = props.project_path.clone();
    let project_palette = *palette;

    let project_pill = div()
        .id("ac-project-pill")
        .h(px(24.0))
        .px(px(S_6))
        .rounded(px(R_8))
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(S_6))
        .text_size(px(FS_12))
        .text_color(palette.text_muted())
        .child(render_folder_icon(palette, 12.0, false))
        .child(div().min_w_0().truncate().child(props.project_label))
        .when_some(project_path_for_tip, |el, path| {
            let tip = format!("{path}\n点击复制路径");
            el.cursor_pointer()
                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                .tooltip(move |_window, cx| {
                    crate::components::tooltip_view(cx, tip.clone(), project_palette)
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(copy_path) = project_path_for_click.as_ref() {
                        cx.write_to_clipboard(ClipboardItem::new_string(copy_path.clone()));
                        this.fm.toast = Some(ToastNotice {
                            message: "已复制项目路径".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    }
                }))
        });

    let more_palette = *palette;
    let ring_fill = if props.context_pct >= 90 {
        palette.danger
    } else if props.context_pct >= 70 {
        if palette.is_dark {
            rgb(0xf59e0b)
        } else {
            rgb(0xd97706)
        }
    } else {
        palette.text_muted()
    };
    let ctx_bg = if props.context_open {
        palette.wash_strong()
    } else if props.context_pct >= 70 {
        palette.wash()
    } else {
        palette.clear().into()
    };
    let ctx_text_color = if props.context_pct >= 70 {
        ring_fill
    } else {
        palette.text_muted()
    };

    div()
        .w_full()
        .px(px(S_12))
        .py(px(6.0))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .flex_none()
                        .h(px(24.0))
                        .px(px(S_4))
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(arcpi_kit::components::os_icon(props.host_brand, 12.0))
                        .child(props.host_label),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("·"),
                )
                .child(project_pill)
                .when_some(props.git_branch, |el, branch| {
                    el.child(crate::right_panel::with_tooltip(
                        div()
                            .id("ac-git-btn")
                            .flex_none()
                            .h(px(24.0))
                            .px(px(S_6))
                            .rounded(px(R_8))
                            .bg(if props.git_open {
                                palette.wash_strong()
                            } else {
                                palette.clear().into()
                            })
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let pos = ev.position();
                                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::ChatGitMenu) => None,
                                    _ => Some(FmOverlay::ChatGitMenu),
                                };
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::GitFork, 12.0, palette.text_subtle()))
                            .child(branch)
                            .when(props.git_ahead > 0, |d| {
                                d.child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!("↑{}", props.git_ahead)),
                                )
                            }),
                        "Git 分支与快捷操作",
                        palette,
                    ))
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .flex_none()
                .when(props.show_speed_btn, |el| {
                    el.child(crate::right_panel::with_tooltip(
                        div()
                            .id("ac-speed-btn")
                            .h(px(24.0))
                            .px(px(S_6))
                            .rounded(px(R_8))
                            .bg(if props.speed_open {
                                palette.wash_strong()
                            } else {
                                palette.clear().into()
                            })
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let pos = ev.position();
                                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::ChatSpeedMenu) => None,
                                    _ => Some(FmOverlay::ChatSpeedMenu),
                                };
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::Radio, 12.0, palette.text_subtle()))
                            .child(
                                div()
                                    .ui_font()
                                    .child(format!("{} tok/s", props.tok_per_sec)),
                            ),
                        "生成速度统计",
                        palette,
                    ))
                })
                .when(props.show_context_btn, |el| {
                    el.child(crate::right_panel::with_tooltip(
                        div()
                            .id("ac-context-btn")
                            .h(px(24.0))
                            .px(px(S_6))
                            .rounded(px(R_8))
                            .bg(ctx_bg)
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .text_size(px(FS_12))
                            .text_color(ctx_text_color)
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                let pos = ev.position();
                                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::ChatContextMenu) => None,
                                    _ => Some(FmOverlay::ChatContextMenu),
                                };
                                cx.notify();
                            }))
                            .child(circular_progress_ring(
                                props.context_pct,
                                13.0,
                                1.6,
                                palette.line_strong(),
                                ring_fill,
                            ))
                            .child(div().ui_font().child(format!("{}%", props.context_pct))),
                        "上下文用量详情",
                        palette,
                    ))
                })
                .child(
                    div()
                        .id("ac-more-btn")
                        .h(px(24.0))
                        .w(px(24.0))
                        .rounded(px(R_8))
                        .bg(if props.more_open {
                            palette.wash_strong()
                        } else {
                            palette.clear().into()
                        })
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(palette.text_muted())
                        .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                        .tooltip(move |_window, cx| {
                            crate::components::tooltip_view(
                                cx,
                                "更多：导出 / 速度 / 上下文",
                                more_palette,
                            )
                        })
                        .on_click(cx.listener(|this, ev: &gpui::ClickEvent, _, cx| {
                            cx.stop_propagation();
                            let pos = ev.position();
                            this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::ChatMoreMenu) => None,
                                _ => Some(FmOverlay::ChatMoreMenu),
                            };
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::Ellipsis, 13.0, palette.text_muted())),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_host_tray_label_includes_wsl_distro_when_available() {
        assert_eq!(
            format_host_tray_label(HostKind::ThisPc, Some(r"E:\bio_inf\arcpi")),
            "本机"
        );
        assert_eq!(
            format_host_tray_label(HostKind::Wsl, Some(r"\\wsl.localhost\Ubuntu\home\dev\app")),
            "WSL · Ubuntu"
        );
        assert_eq!(
            format_host_tray_label(HostKind::Wsl, Some(r"\\wsl$\Debian\srv\repo")),
            "WSL · Debian"
        );
        assert_eq!(format_host_tray_label(HostKind::Wsl, None), "WSL");
        assert_eq!(
            format_host_tray_label(HostKind::Wsl, Some("/home/dev/app")),
            "WSL"
        );
    }

    #[test]
    fn tray_indicator_visibility_respects_settings_and_data() {
        assert!(!should_show_speed_pill(false, 42, 3, 5));
        assert!(!should_show_speed_pill(true, 0, 0, 0));
        assert!(should_show_speed_pill(true, 23, 0, 0));
        assert!(should_show_speed_pill(true, 0, 1, 0));
        assert!(should_show_speed_pill(true, 0, 0, 2));

        assert!(!should_show_context_pill(false, true, true, 85));
        assert!(!should_show_context_pill(true, false, true, 50));
        assert!(should_show_context_pill(true, true, true, 12));
        assert!(should_show_context_pill(true, false, false, 20));
        assert!(!should_show_context_pill(true, false, false, 0));
    }
}
