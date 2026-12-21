use gpui::{div, prelude::*, px, rgb, Rgba, SharedString};
use gpui_icons::{lucide, LucideIcon};

use crate::fm_state::{FmState, FolderPrefs, MockEntry, SortDir, SortField, ViewMode};
use crate::theme::FmPalette;

/// 渲染指定尺寸与颜色的 Lucide 矢量 SVG 图标（GPUI 要求显式 text_color）。
pub fn icon(glyph: LucideIcon, size_px: f32, color: Rgba) -> impl IntoElement {
    lucide(glyph).size(px(size_px)).text_color(color)
}

/// 纯几何实心暖黄文件夹图标（贴近参考图 Windows 文件夹观感）。
pub fn render_folder_icon(color: Rgba, size_px: f32) -> impl IntoElement {
    let tab_w = size_px * 0.44;
    let tab_h = size_px * 0.22;
    let body_h = size_px * 0.72;
    div()
        .w(px(size_px))
        .h(px(size_px * 0.88))
        .flex()
        .flex_col()
        .justify_end()
        .child(div().w(px(tab_w)).h(px(tab_h)).rounded_t(px(2.0)).bg(color))
        .child(
            div()
                .w(px(size_px))
                .h(px(body_h))
                .rounded(px(2.0))
                .rounded_tl(px(0.0))
                .bg(color),
        )
}

/// 纯几何文件缩略图标。
/// Lucide 矢量文件图标。
pub fn render_file_icon(palette: &FmPalette, size_px: f32) -> impl IntoElement {
    icon(LucideIcon::FileText, size_px, palette.text_secondary)
}

pub fn render_entry_icon(entry: &MockEntry, palette: &FmPalette, size_px: f32) -> impl IntoElement {
    if entry.is_dir {
        let color = if entry.hidden {
            palette.text_muted
        } else {
            palette.folder_yellow
        };
        render_folder_icon(color, size_px).into_any_element()
    } else {
        render_file_icon(palette, size_px).into_any_element()
    }
}

/// 详细信息表格视图（1:1 复刻截图：名称 ⌃ | 修改日期 | 类型 | 大小）。
#[allow(clippy::too_many_arguments)]
pub fn render_details_view(
    id_prefix: &str,
    entries: &[MockEntry],
    prefs: &FolderPrefs,
    selected_name: Option<&str>,
    palette: &FmPalette,
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_sort: impl Fn(SortField, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let sort_arrow = |field: SortField| -> &'static str {
        if prefs.sort_field == field {
            match prefs.sort_dir {
                SortDir::Asc => " ⌃",
                SortDir::Desc => " ⌄",
            }
        } else {
            ""
        }
    };

    let on_sort_name = on_sort.clone();
    let on_sort_mod = on_sort.clone();
    let on_sort_kind = on_sort.clone();
    let on_sort_size = on_sort;

    div()
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        // 表头
        .child(
            div()
                .h(px(30.0))
                .w_full()
                .flex()
                .items_center()
                .px(px(16.0))
                .text_xs()
                .text_color(palette.text_secondary)
                .border_b_1()
                .border_color(palette.border)
                .child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-hdr-name")))
                        .flex_1()
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|s| s.text_color(palette.text_primary))
                        .on_click(move |_, w, cx| on_sort_name(SortField::Name, w, cx))
                        .child(format!("名称{}", sort_arrow(SortField::Name))),
                )
                .when(prefs.show_modified_col, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-mod")))
                            .w(px(140.0))
                            .pl(px(10.0))
                            .border_l_1()
                            .border_color(palette.border)
                            .cursor_pointer()
                            .hover(|s| s.text_color(palette.text_primary))
                            .on_click(move |_, w, cx| on_sort_mod(SortField::Modified, w, cx))
                            .child(format!("修改日期{}", sort_arrow(SortField::Modified))),
                    )
                })
                .when(prefs.show_kind_col, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-kind")))
                            .w(px(110.0))
                            .pl(px(10.0))
                            .border_l_1()
                            .border_color(palette.border)
                            .cursor_pointer()
                            .hover(|s| s.text_color(palette.text_primary))
                            .on_click(move |_, w, cx| on_sort_kind(SortField::Kind, w, cx))
                            .child(format!("类型{}", sort_arrow(SortField::Kind))),
                    )
                })
                .when(prefs.show_size_col, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-size")))
                            .w(px(90.0))
                            .pl(px(10.0))
                            .border_l_1()
                            .border_color(palette.border)
                            .cursor_pointer()
                            .hover(|s| s.text_color(palette.text_primary))
                            .on_click(move |_, w, cx| on_sort_size(SortField::Size, w, cx))
                            .child(format!("大小{}", sort_arrow(SortField::Size))),
                    )
                }),
        )
        // 行列表
        .child(
            div()
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .py(px(4.0))
                .overflow_hidden()
                .children(entries.iter().enumerate().map(|(i, entry)| {
                    let is_sel = selected_name == Some(entry.name.as_str());
                    let sel_name = entry.name.clone();
                    let open_entry = entry.clone();
                    let on_sel = on_select.clone();
                    let on_op = on_open.clone();
                    let text_color = if entry.hidden {
                        palette.text_muted
                    } else {
                        palette.text_primary
                    };

                    div()
                        .id(SharedString::from(format!("{id_prefix}-row-{i}")))
                        .h(px(30.0))
                        .w_full()
                        .flex()
                        .items_center()
                        .px(px(16.0))
                        .rounded(px(4.0))
                        .bg(if is_sel {
                            palette.row_selected_bg()
                        } else {
                            palette.canvas_bg
                        })
                        .hover(|s| s.bg(palette.row_hover_bg()))
                        .cursor_pointer()
                        .on_click(move |ev, w, cx| {
                            if ev.click_count() >= 2 {
                                on_op(open_entry.clone(), w, cx);
                            } else {
                                on_sel(sel_name.clone(), w, cx);
                            }
                        })
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .items_center()
                                .gap(px(10.0))
                                .overflow_hidden()
                                .child(render_entry_icon(entry, palette, 15.0))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(text_color)
                                        .child(entry.name.clone()),
                                ),
                        )
                        .when(prefs.show_modified_col, |el| {
                            el.child(
                                div()
                                    .w(px(140.0))
                                    .pl(px(10.0))
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .child(entry.modified.clone()),
                            )
                        })
                        .when(prefs.show_kind_col, |el| {
                            el.child(
                                div()
                                    .w(px(110.0))
                                    .pl(px(10.0))
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .child(entry.kind_label.clone()),
                            )
                        })
                        .when(prefs.show_size_col, |el| {
                            el.child(
                                div()
                                    .w(px(90.0))
                                    .pl(px(10.0))
                                    .text_xs()
                                    .text_color(palette.text_secondary)
                                    .child(entry.size_label.clone()),
                            )
                        })
                })),
        )
}

/// 紧凑列表 / 网格 / 分栏 / 平铺 其余 4 种视图。
pub fn render_alt_view(
    id_prefix: &str,
    view: ViewMode,
    entries: &[MockEntry],
    selected_name: Option<&str>,
    palette: &FmPalette,
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let icon_size = match view {
        ViewMode::Grid => 36.0,
        ViewMode::Tiles => 28.0,
        _ => 15.0,
    };

    if view == ViewMode::Grid || view == ViewMode::Tiles {
        return div()
            .flex_1()
            .w_full()
            .p(px(14.0))
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(10.0))
            .overflow_hidden()
            .children(entries.iter().enumerate().map(|(i, entry)| {
                let is_sel = selected_name == Some(entry.name.as_str());
                let sel_name = entry.name.clone();
                let open_entry = entry.clone();
                let on_sel = on_select.clone();
                let on_op = on_open.clone();
                let tile_w = if view == ViewMode::Grid { 108.0 } else { 210.0 };

                div()
                    .id(SharedString::from(format!("{id_prefix}-card-{i}")))
                    .w(px(tile_w))
                    .p(px(10.0))
                    .rounded(px(8.0))
                    .bg(if is_sel {
                        palette.row_selected_bg()
                    } else {
                        palette.canvas_bg
                    })
                    .hover(|s| s.bg(palette.row_hover_bg()))
                    .flex()
                    .when(view == ViewMode::Grid, |el| {
                        el.flex_col().items_center().gap(px(6.0))
                    })
                    .when(view == ViewMode::Tiles, |el| {
                        el.flex_row().items_center().gap(px(10.0))
                    })
                    .cursor_pointer()
                    .on_click(move |ev, w, cx| {
                        if ev.click_count() >= 2 {
                            on_op(open_entry.clone(), w, cx);
                        } else {
                            on_sel(sel_name.clone(), w, cx);
                        }
                    })
                    .child(render_entry_icon(entry, palette, icon_size))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(palette.text_primary)
                                    .child(entry.name.clone()),
                            )
                            .when(view == ViewMode::Tiles, |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(palette.text_muted)
                                        .child(format!(
                                            "{} · {}",
                                            entry.kind_label, entry.size_label
                                        )),
                                )
                            }),
                    )
            }))
            .into_any_element();
    }

    // Compact & Columns 视图
    div()
        .flex_1()
        .w_full()
        .p(px(10.0))
        .flex()
        .when(view == ViewMode::Columns, |el| el.flex_row().gap(px(8.0)))
        .when(view != ViewMode::Columns, |el| el.flex_col().gap(px(2.0)))
        .overflow_hidden()
        .child(
            div()
                .when(view == ViewMode::Columns, |el| {
                    el.w(px(240.0)).border_r_1().border_color(palette.border)
                })
                .when(view != ViewMode::Columns, |el| el.w_full())
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(entries.iter().enumerate().map(|(i, entry)| {
                    let is_sel = selected_name == Some(entry.name.as_str());
                    let sel_name = entry.name.clone();
                    let open_entry = entry.clone();
                    let on_sel = on_select.clone();
                    let on_op = on_open.clone();
                    div()
                        .id(SharedString::from(format!("{id_prefix}-cmp-{i}")))
                        .h(px(26.0))
                        .px(px(10.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .bg(if is_sel {
                            palette.row_selected_bg()
                        } else {
                            palette.canvas_bg
                        })
                        .hover(|s| s.bg(palette.row_hover_bg()))
                        .cursor_pointer()
                        .on_click(move |ev, w, cx| {
                            if ev.click_count() >= 2 {
                                on_op(open_entry.clone(), w, cx);
                            } else {
                                on_sel(sel_name.clone(), w, cx);
                            }
                        })
                        .child(render_entry_icon(entry, palette, 13.0))
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_primary)
                                .child(entry.name.clone()),
                        )
                })),
        )
        .when(view == ViewMode::Columns, |el| {
            let preview_text = entries
                .iter()
                .find(|e| selected_name == Some(e.name.as_str()))
                .map(|e| format!("{}\n{}", e.name, e.summary))
                .unwrap_or_else(|| "选择左侧项目查看详情".to_owned());
            el.child(
                div()
                    .flex_1()
                    .p(px(16.0))
                    .text_xs()
                    .text_color(palette.text_secondary)
                    .child(preview_text),
            )
        })
        .into_any_element()
}

/// 按需右侧辅助面板：快速预览。
pub fn render_preview_panel(entry: Option<&MockEntry>, palette: &FmPalette) -> impl IntoElement {
    div()
        .w(px(260.0))
        .h_full()
        .border_l_1()
        .border_color(palette.border)
        .bg(palette.shell_bg)
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_xs()
                .text_color(palette.text_muted)
                .child("预览面板"),
        )
        .when_some(entry.cloned(), |el, item| {
            el.child(
                div()
                    .py(px(16.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.0))
                    .bg(palette.canvas_bg)
                    .border_1()
                    .border_color(palette.border)
                    .child(render_entry_icon(&item, palette, 54.0)),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(palette.text_primary)
                    .child(item.name.clone()),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.0))
                    .text_xs()
                    .text_color(palette.text_secondary)
                    .child(format!("类型：{}", item.kind_label))
                    .child(format!("大小：{}", item.size_label))
                    .child(format!("修改：{}", item.modified))
                    .child(format!("路径：{}", item.parent_path)),
            )
        })
        .when(entry.is_none(), |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(palette.text_muted)
                    .child("选中任意项目查看预览详情（按 Space 快速预览）"),
            )
        })
}

/// 按需右侧辅助面板：文件操作中心。
pub fn render_operations_panel(fm: &FmState, palette: &FmPalette) -> impl IntoElement {
    div()
        .w(px(270.0))
        .h_full()
        .border_l_1()
        .border_color(palette.border)
        .bg(palette.shell_bg)
        .p(px(14.0))
        .flex()
        .flex_col()
        .gap(px(10.0))
        .child(
            div()
                .text_xs()
                .text_color(palette.text_muted)
                .child("操作中心"),
        )
        .children(fm.operations.iter().take(10).map(|op| {
            div()
                .p(px(8.0))
                .rounded(px(6.0))
                .bg(palette.canvas_bg)
                .border_1()
                .border_color(palette.border)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_xs()
                        .child(
                            div()
                                .text_color(palette.text_primary)
                                .child(op.label.clone()),
                        )
                        .child(
                            div()
                                .text_color(palette.text_muted)
                                .child(op.timestamp.clone()),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_secondary)
                        .child(op.detail.clone()),
                )
        }))
}

pub fn render_icon_chip(
    id: impl Into<SharedString>,
    glyph: LucideIcon,
    label: Option<&'static str>,
    active: bool,
    palette: &FmPalette,
) -> gpui::Stateful<gpui::Div> {
    let fg = if active {
        palette.text_primary
    } else {
        palette.text_secondary
    };
    div()
        .id(id.into())
        .h(px(26.0))
        .px(if label.is_some() { px(8.0) } else { px(6.0) })
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(5.0))
        .bg(if active {
            palette.active_bg
        } else {
            palette.canvas_bg
        })
        .border_1()
        .border_color(if active {
            palette.border_strong
        } else {
            palette.canvas_bg
        })
        .text_xs()
        .text_color(fg)
        .cursor_pointer()
        .hover(|s| s.bg(palette.hover_bg).text_color(palette.text_primary))
        .child(icon(glyph, 14.0, fg))
        .when_some(label, |el, text| el.child(text))
}

pub fn render_chip_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    palette: &FmPalette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .h(px(26.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap(px(5.0))
        .bg(if active {
            palette.active_bg
        } else {
            palette.canvas_bg
        })
        .border_1()
        .border_color(if active {
            palette.border_strong
        } else {
            palette.canvas_bg
        })
        .text_xs()
        .text_color(if active {
            palette.text_primary
        } else {
            palette.text_secondary
        })
        .cursor_pointer()
        .hover(|s| s.bg(palette.hover_bg).text_color(palette.text_primary))
        .child(label.into())
}

pub fn render_primary_pill(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    palette: &FmPalette,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id.into())
        .h(px(26.0))
        .px(px(12.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .bg(palette.accent)
        .text_xs()
        .text_color(rgb(0xffffff))
        .cursor_pointer()
        .child(label.into())
}
