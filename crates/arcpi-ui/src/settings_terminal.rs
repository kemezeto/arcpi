//! 设置页「开发工具」终端设置行（Shell 与连字）。

use gpui::{prelude::*, AnyElement, Context};

use crate::components::{segment_item, segmented_track};
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::settings_page::setting_row;
use crate::settings_page::switch;
use crate::shell::ArcPiShell;
use crate::theme::FmPalette;

pub(crate) fn render_terminal_shell_setting(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    setting_row(
        LucideIcon::Terminal,
        "右侧终端 Shell",
        Some("默认 PowerShell（优先 pwsh）；Ctrl+= / Ctrl+- / Ctrl+0 调整字号"),
        fm.settings.terminal_shell != "powershell",
        palette,
        segmented_track(palette).children(
            [
                ("cmd", "cmd"),
                ("powershell", "PowerShell"),
                ("pwsh", "pwsh 7"),
            ]
            .map(|(value, label)| {
                let selected = fm.settings.terminal_shell == value;
                segment_item(
                    format!("st-term-shell-{value}"),
                    None,
                    Some(label),
                    selected,
                    palette,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.settings.terminal_shell = value.to_owned();
                    cx.notify();
                }))
            }),
        ),
    )
}

pub(crate) fn render_terminal_ligatures_setting(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    setting_row(
        LucideIcon::Terminal,
        "终端字体连字",
        Some("Cascadia Mono 等字体启用 calt / liga 连字（可能影响极少数符号宽度）"),
        fm.settings.terminal_ligatures,
        palette,
        switch(
            "st-term-ligatures",
            "终端字体连字",
            fm.settings.terminal_ligatures,
            palette,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.fm.settings.terminal_ligatures = !this.fm.settings.terminal_ligatures;
            this.right_terminal_row_caches.borrow_mut().clear();
            cx.notify();
        })),
    )
}
