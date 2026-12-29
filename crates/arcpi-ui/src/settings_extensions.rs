//! 设置页「拓展」分类入口：MCP 服务 / Skills 双子标签切换与刷新。

use gpui::{div, prelude::*, px, AnyElement, Context};
use gpui_component::alert::Alert;

use crate::components::{button, segment_item, segmented_track, ButtonSize, ButtonVariant};
use crate::extensions_state::ExtensionsSubTab;
use crate::fm_state::FmState;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, S_12, S_20, S_8};

pub(crate) fn render_extensions_settings(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext = &fm.settings.extensions;
    let active_tab = ext.active_tab;

    let tab_bar = div()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(
            segmented_track(palette)
                .child(
                    segment_item(
                        "ext-tab-mcp",
                        Some(LucideIcon::WorkflowGraph),
                        Some(ExtensionsSubTab::Mcp.label()),
                        active_tab == ExtensionsSubTab::Mcp,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.active_tab = ExtensionsSubTab::Mcp;
                        this.fm.settings.extensions.confirm_delete = None;
                        cx.notify();
                    })),
                )
                .child(
                    segment_item(
                        "ext-tab-skills",
                        Some(LucideIcon::FolderCode),
                        Some(ExtensionsSubTab::Skills.label()),
                        active_tab == ExtensionsSubTab::Skills,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.active_tab = ExtensionsSubTab::Skills;
                        this.fm.settings.extensions.confirm_delete = None;
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("变更后将自动按账本防覆盖规则同步"),
                )
                .child(
                    button(
                        "ext-refresh",
                        "重新扫描",
                        Some(LucideIcon::RefreshCw),
                        ButtonVariant::Standard,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.refresh_extensions_overview(cx);
                    })),
                ),
        );

    let body = match active_tab {
        ExtensionsSubTab::Mcp => crate::settings_mcp::render_mcp_tab(fm, palette, cx),
        ExtensionsSubTab::Skills => crate::settings_skills::render_skills_tab(fm, palette, cx),
    };

    div()
        .flex()
        .flex_col()
        .gap(px(S_20))
        .child(tab_bar)
        .when_some(ext.last_error.clone(), |el, err| {
            el.child(Alert::error("ext-last-error", err))
        })
        .child(body)
        .into_any_element()
}
