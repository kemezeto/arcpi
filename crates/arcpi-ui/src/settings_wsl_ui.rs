//! 设置页「远程 / 本机 WSL 子系统」分区渲染。

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::components::{button, icon, switch, ButtonSize, ButtonVariant};
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::{setting_row, settings_group_card};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, FS_13, S_12, S_16};

pub(crate) fn render_wsl_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let status_desc: &'static str = if fm.wsl_distros_loading {
        "正在调用 wsl.exe 探测…"
    } else if fm.wsl_distros_error.is_some() {
        "探测失败，请查看下方详情或点击重试"
    } else if fm.wsl_distros.is_empty() {
        "尚未探测或未检测到用户 WSL 发行版"
    } else {
        "已检测到以下本机 WSL 发行版"
    };
    let mut rows = vec![
        setting_row(
            LucideIcon::Radio,
            "自动探测 WSL2 发行版",
            Some("打开「WSL · 添加项目」时自动调用本机 wsl.exe --list --verbose"),
            true,
            palette,
            switch(
                "st-wsl-auto",
                "自动探测 WSL2 发行版",
                fm.settings.remote_wsl_auto_detect,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.settings.remote_wsl_auto_detect = !this.fm.settings.remote_wsl_auto_detect;
                cx.notify();
            })),
        ),
        setting_row(
            LucideIcon::RefreshCw,
            "探测本机 WSL 发行版",
            Some(status_desc),
            !fm.wsl_distros.is_empty(),
            palette,
            button(
                "st-wsl-probe",
                if fm.wsl_distros_loading {
                    "探测中…"
                } else {
                    "立即探测"
                },
                Some(LucideIcon::RefreshCw),
                ButtonVariant::Standard,
                ButtonSize::Small,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.refresh_wsl_distros(cx);
            })),
        ),
    ];
    if let Some(err) = fm.wsl_distros_error.clone() {
        rows.push(
            div()
                .w_full()
                .px(px(S_16))
                .py(px(10.0))
                .border_t_1()
                .border_color(palette.line())
                .text_size(px(FS_12))
                .text_color(palette.danger)
                .child(err)
                .into_any_element(),
        );
    }
    for d in &fm.wsl_distros {
        let desc = format!(
            "WSL{} · {}{}",
            d.version,
            d.state.label_zh(),
            if d.is_default { " · 默认" } else { "" }
        );
        let dot_color = match d.state {
            arcpi_contract::WslDistroState::Running => palette.success,
            arcpi_contract::WslDistroState::Installing => palette.warning,
            _ => palette.text_disabled(),
        };
        rows.push(
            div()
                .w_full()
                .min_h(px(48.0))
                .px(px(S_16))
                .py(px(10.0))
                .border_t_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .child(icon(LucideIcon::Terminal, 15.0, palette.text_muted()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.0))
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text())
                                        .child(d.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(desc),
                                ),
                        ),
                )
                .child(div().size(px(8.0)).rounded_full().bg(dot_color))
                .into_any_element(),
        );
    }
    settings_group_card(Some("本机 WSL 子系统"), rows, palette).into_any_element()
}
