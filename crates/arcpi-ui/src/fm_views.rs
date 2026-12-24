use std::rc::Rc;

use gpui::{
    canvas, div, img, prelude::*, px, AnyElement, MouseButton, ScrollHandle, SharedString, Window,
};

use crate::shell::SidebarRectProbe;

use crate::components::{card, icon};
use crate::file_icons::render_file_icon_for_name;
use crate::fm_state::{FolderPrefs, MockEntry, SortDir, SortField, ViewMode};
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FW_STRONG, H_HEADER, H_ROW, H_ROW_COMPACT,
    LIST_INSET, ROW_WASH_INSET, R_8, R_ROW, S_12, S_16, S_2, S_4, S_8,
};

pub type WorkspaceHoverFn = Rc<dyn Fn(usize, bool, &mut Window, &mut gpui::App)>;
pub type WorkspaceColumnResizeFn = Rc<dyn Fn(SortField, f32, f32, &mut Window, &mut gpui::App)>;

/// 工作区视图共享的滚动、Glide 悬停与分栏子项上下文。
pub struct WorkspaceViewContext {
    pub scroll_handle: ScrollHandle,
    pub view_height: f32,
    pub row_probes: Vec<SidebarRectProbe>,
    pub hover: WorkspaceHoverFn,
    pub column_resize: WorkspaceColumnResizeFn,
    pub column_children: Vec<MockEntry>,
}

impl WorkspaceViewContext {
    fn probe_canvas(probe: SidebarRectProbe) -> AnyElement {
        canvas(
            move |bounds, _w, _cx| {
                probe.set(Some([
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                ]));
            },
            |_bounds, (), _w, _cx| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }
}

/// 双层立体暖黄文件夹图标（原创纯几何层叠：背板 + 内衬白纸（大图）+ 前翻盖 + 顶部高光沿）。
pub fn render_folder_icon(palette: &FmPalette, size_px: f32, dimmed: bool) -> impl IntoElement {
    let h = size_px * 0.84;
    let tab_w = size_px * 0.42;
    let tab_h = h * 0.24;
    let front_h = h * 0.70;
    let corner = (size_px * 0.12).clamp(1.5, 5.0);
    let back_c = if dimmed {
        palette.text_disabled()
    } else {
        palette.folder_back()
    };
    let front_c = if dimmed {
        palette.text_subtle()
    } else {
        palette.folder_front()
    };
    let show_paper = size_px >= 28.0 && !dimmed;

    div()
        .relative()
        .w(px(size_px))
        .h(px(h))
        .flex_none()
        // 左上角折耳
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(tab_w))
                .h(px(tab_h + corner))
                .rounded_t(px(corner))
                .bg(back_c),
        )
        // 背板主体
        .child(
            div()
                .absolute()
                .top(px(tab_h * 0.65))
                .left_0()
                .w(px(size_px))
                .h(px(h - tab_h * 0.65))
                .rounded(px(corner))
                .rounded_tl(px(0.0))
                .bg(back_c),
        )
        // 大图时夹层白纸细节
        .when(show_paper, |el| {
            let inset = (size_px * 0.08).max(2.0);
            el.child(
                div()
                    .absolute()
                    .top(px(tab_h * 0.85))
                    .left(px(inset))
                    .right(px(inset))
                    .h(px(h * 0.35))
                    .rounded_t(px((corner * 0.6).max(1.5)))
                    .bg(palette.folder_paper()),
            )
        })
        // 前翻盖（含 1px 顶部受光边）
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w(px(size_px))
                .h(px(front_h))
                .rounded(px(corner))
                .bg(front_c)
                .border_t_1()
                .border_color(if dimmed {
                    palette.clear().into()
                } else {
                    palette.folder_lip()
                }),
        )
}

/// 打开态双层立体暖黄文件夹（露出夹层浅白纸张 + 下翻前盖，与收起态一目了然区分）。
pub fn render_folder_open_icon(palette: &FmPalette, size_px: f32) -> impl IntoElement {
    let h = size_px * 0.84;
    let tab_w = size_px * 0.42;
    let tab_h = h * 0.24;
    let open_front_h = h * 0.48;
    let corner = (size_px * 0.12).clamp(1.5, 4.5);
    let back_c = palette.folder_back();
    let front_c = palette.folder_front();
    let paper_inset = (size_px * 0.10).max(1.5);

    div()
        .relative()
        .w(px(size_px))
        .h(px(h))
        .flex_none()
        // 左上角折耳
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .w(px(tab_w))
                .h(px(tab_h + corner))
                .rounded_t(px(corner))
                .bg(back_c),
        )
        // 完整背板
        .child(
            div()
                .absolute()
                .top(px(tab_h * 0.62))
                .left_0()
                .w(px(size_px))
                .h(px(h - tab_h * 0.62))
                .rounded(px(corner))
                .rounded_tl(px(0.0))
                .bg(back_c),
        )
        // 露出可见的夹层纸张，明确表达“已打开”
        .child(
            div()
                .absolute()
                .top(px(tab_h * 0.92))
                .left(px(paper_inset))
                .right(px(paper_inset))
                .h(px(h * 0.46))
                .rounded_t(px((corner * 0.65).max(1.0)))
                .bg(palette.folder_paper()),
        )
        // 下翻变矮的亮暖黄前盖（含顶部受光沿）
        .child(
            div()
                .absolute()
                .bottom_0()
                .left_0()
                .w(px(size_px))
                .h(px(open_front_h))
                .rounded(px(corner))
                .bg(front_c)
                .border_t_1()
                .border_color(palette.folder_lip()),
        )
}

/// 渲染按文件名区分类型的彩色扁平文件图标。
pub fn render_file_icon(_palette: &FmPalette, size_px: f32) -> impl IntoElement {
    render_file_icon_for_name("file.txt", size_px)
}

pub fn render_entry_icon(entry: &MockEntry, palette: &FmPalette, size_px: f32) -> impl IntoElement {
    if entry.is_dir {
        render_folder_icon(palette, size_px, entry.hidden).into_any_element()
    } else {
        render_file_icon_for_name(&entry.name, size_px)
    }
}

/// Arke 详细信息视图（表头 30px、行高 32px、`row_wash_inset` 2px、圆角 `r_row` 8px、左右 `list_inset` 16px）。
#[allow(clippy::too_many_arguments)]
pub fn render_details_view(
    id_prefix: &str,
    entries: &[MockEntry],
    prefs: &FolderPrefs,
    selected_name: Option<&str>,
    focused: bool,
    palette: &FmPalette,
    ctx: &WorkspaceViewContext,
    on_select: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut Window, &mut gpui::App) + 'static + Clone,
    on_context: impl Fn(MockEntry, f32, f32, &mut Window, &mut gpui::App) + 'static + Clone,
    on_sort: impl Fn(SortField, &mut Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let sort_icon = |field: SortField| -> Option<LucideIcon> {
        if prefs.sort_field == field {
            Some(match prefs.sort_dir {
                SortDir::Asc => LucideIcon::ChevronUp,
                SortDir::Desc => LucideIcon::ChevronDown,
            })
        } else {
            None
        }
    };
    let on_sort_name = on_sort.clone();
    let on_sort_mod = on_sort.clone();
    let on_sort_kind = on_sort.clone();
    let on_sort_size = on_sort;
    let resize_mod = ctx.column_resize.clone();
    let resize_kind = ctx.column_resize.clone();
    let resize_size = ctx.column_resize.clone();
    let modified_col_w = prefs.modified_col_w;
    let kind_col_w = prefs.kind_col_w;
    let size_col_w = prefs.size_col_w;
    let text_hi = palette.text();
    let total_rows = entries.len();
    let offset_y = f32::from(ctx.scroll_handle.offset().y);
    let view_h = ctx.view_height.max(H_ROW);
    let first_visible = ((-offset_y) / H_ROW).floor().max(0.0) as usize;
    let details_start = first_visible.saturating_sub(6).min(total_rows);
    let visible_rows = (view_h / H_ROW).ceil() as usize + 12;
    let details_end = (details_start + visible_rows).min(total_rows);

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .h(px(H_HEADER))
                .w_full()
                .flex()
                .flex_none()
                .items_center()
                .px(px(LIST_INSET))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .border_b_1()
                .border_color(palette.line())
                .child(
                    div()
                        .id(SharedString::from(format!("{id_prefix}-hdr-name")))
                        .flex_1()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .cursor_pointer()
                        .hover(move |s| s.text_color(text_hi))
                        .on_click(move |_, w, cx| on_sort_name(SortField::Name, w, cx))
                        .child("名称")
                        .when_some(sort_icon(SortField::Name), |el, glyph| {
                            el.child(icon(glyph, 12.0, palette.text_subtle()))
                        }),
                )
                .when(prefs.show_modified_col, |el| {
                    let w = prefs.modified_col_w;
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-mod")))
                            .relative()
                            .w(px(w))
                            .pl(px(S_12))
                            .flex()
                            .items_center()
                            .gap(px(S_4))
                            .border_l_1()
                            .border_color(palette.line())
                            .cursor_pointer()
                            .hover(move |s| s.text_color(text_hi))
                            .on_click(move |_, w, cx| on_sort_mod(SortField::Modified, w, cx))
                            .child("修改日期")
                            .when_some(sort_icon(SortField::Modified), |el, glyph| {
                                el.child(icon(glyph, 12.0, palette.text_subtle()))
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-resize-mod")))
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(6.0))
                                    .cursor_col_resize()
                                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                        cx.stop_propagation();
                                        resize_mod(
                                            SortField::Modified,
                                            f32::from(ev.position.x),
                                            modified_col_w,
                                            window,
                                            cx,
                                        );
                                    }),
                            ),
                    )
                })
                .when(prefs.show_kind_col, |el| {
                    let w = prefs.kind_col_w;
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-kind")))
                            .relative()
                            .w(px(w))
                            .pl(px(S_12))
                            .flex()
                            .items_center()
                            .gap(px(S_4))
                            .border_l_1()
                            .border_color(palette.line())
                            .cursor_pointer()
                            .hover(move |s| s.text_color(text_hi))
                            .on_click(move |_, w, cx| on_sort_kind(SortField::Kind, w, cx))
                            .child("类型")
                            .when_some(sort_icon(SortField::Kind), |el, glyph| {
                                el.child(icon(glyph, 12.0, palette.text_subtle()))
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-resize-kind")))
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(6.0))
                                    .cursor_col_resize()
                                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                        cx.stop_propagation();
                                        resize_kind(
                                            SortField::Kind,
                                            f32::from(ev.position.x),
                                            kind_col_w,
                                            window,
                                            cx,
                                        );
                                    }),
                            ),
                    )
                })
                .when(prefs.show_size_col, |el| {
                    let w = prefs.size_col_w;
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-size")))
                            .relative()
                            .w(px(w))
                            .pl(px(S_12))
                            .flex()
                            .items_center()
                            .justify_end()
                            .gap(px(S_4))
                            .border_l_1()
                            .border_color(palette.line())
                            .cursor_pointer()
                            .hover(move |s| s.text_color(text_hi))
                            .on_click(move |_, w, cx| on_sort_size(SortField::Size, w, cx))
                            .child("大小")
                            .when_some(sort_icon(SortField::Size), |el, glyph| {
                                el.child(icon(glyph, 12.0, palette.text_subtle()))
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-resize-size")))
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .h_full()
                                    .w(px(6.0))
                                    .cursor_col_resize()
                                    .on_mouse_down(MouseButton::Left, move |ev, window, cx| {
                                        cx.stop_propagation();
                                        resize_size(
                                            SortField::Size,
                                            f32::from(ev.position.x),
                                            size_col_w,
                                            window,
                                            cx,
                                        );
                                    }),
                            ),
                    )
                }),
        )
        .child(
            div()
                .id(SharedString::from(format!("{id_prefix}-rows")))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .track_scroll(&ctx.scroll_handle)
                .py(px(S_4))
                .px(px(LIST_INSET - S_8))
                .flex()
                .flex_col()
                .when(details_start > 0, |el| {
                    el.child(div().h(px(H_ROW * details_start as f32)).flex_none())
                })
                .children(entries[details_start..details_end].iter().enumerate().map(
                    |(offset, entry)| {
                        let i = details_start + offset;
                        let is_sel = selected_name == Some(entry.name.as_str());
                        let sel_name = entry.name.clone();
                        let open_entry = entry.clone();
                        let ctx_entry = entry.clone();
                        let on_sel = on_select.clone();
                        let on_op = on_open.clone();
                        let on_ctx = on_context.clone();
                        let text_color = if entry.hidden {
                            palette.text_subtle()
                        } else {
                            palette.text()
                        };
                        let probe = ctx.row_probes.get(i).cloned();
                        let hover = ctx.hover.clone();
                        let row = div()
                            .id(SharedString::from(format!("{id_prefix}-row-{i}")))
                            .h(px(H_ROW))
                            .w_full()
                            .py(px(ROW_WASH_INSET))
                            .cursor_pointer()
                            .on_click(move |ev, w, cx| {
                                if ev.click_count() >= 2 {
                                    on_op(open_entry.clone(), w, cx);
                                } else {
                                    on_sel(sel_name.clone(), w, cx);
                                }
                            })
                            .on_mouse_down(MouseButton::Right, move |ev, w, cx| {
                                cx.stop_propagation();
                                on_ctx(
                                    ctx_entry.clone(),
                                    f32::from(ev.position.x),
                                    f32::from(ev.position.y),
                                    w,
                                    cx,
                                );
                            })
                            .child(
                                div()
                                    .id(SharedString::from(format!("{id_prefix}-row-bg-{i}")))
                                    .relative()
                                    .h_full()
                                    .w_full()
                                    .px(px(S_8))
                                    .rounded(px(R_ROW))
                                    .flex()
                                    .items_center()
                                    .bg(if is_sel {
                                        palette.list_selection(focused)
                                    } else {
                                        palette.clear().into()
                                    })
                                    .on_hover(move |hovered: &bool, w, cx| {
                                        hover(i, *hovered, w, cx);
                                    })
                                    .when_some(probe, |el, probe| {
                                        el.child(WorkspaceViewContext::probe_canvas(probe))
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .items_center()
                                            .gap(px(S_12))
                                            .overflow_hidden()
                                            .child(render_entry_icon(entry, palette, 16.0))
                                            .child(
                                                div()
                                                    .text_size(px(FS_14))
                                                    .text_color(text_color)
                                                    .truncate()
                                                    .child(entry.name.clone()),
                                            ),
                                    )
                                    .when(prefs.show_modified_col, |el| {
                                        el.child(
                                            div()
                                                .w(px(prefs.modified_col_w))
                                                .flex_none()
                                                .pl(px(S_12))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_muted())
                                                .truncate()
                                                .child(entry.modified.clone()),
                                        )
                                    })
                                    .when(prefs.show_kind_col, |el| {
                                        el.child(
                                            div()
                                                .w(px(prefs.kind_col_w))
                                                .flex_none()
                                                .pl(px(S_12))
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .truncate()
                                                .child(entry.kind_label.clone()),
                                        )
                                    })
                                    .when(prefs.show_size_col, |el| {
                                        el.child(
                                            div()
                                                .w(px(prefs.size_col_w))
                                                .flex_none()
                                                .pl(px(S_12))
                                                .flex()
                                                .justify_end()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_muted())
                                                .child(entry.size_label.clone()),
                                        )
                                    }),
                            );
                        row
                    },
                ))
                .when(details_end < entries.len(), |el| {
                    el.child(
                        div()
                            .h(px(H_ROW * (entries.len() - details_end) as f32))
                            .flex_none(),
                    )
                }),
        )
}

/// 紧凑列表 / 网格 / 分栏 / 平铺 其余 4 种 Arke 视图。
#[allow(clippy::too_many_arguments)]
pub fn render_alt_view(
    id_prefix: &str,
    view: ViewMode,
    entries: &[MockEntry],
    selected_name: Option<&str>,
    focused: bool,
    palette: &FmPalette,
    ctx: &WorkspaceViewContext,
    on_select: impl Fn(String, &mut Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut Window, &mut gpui::App) + 'static + Clone,
    on_context: impl Fn(MockEntry, f32, f32, &mut Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let icon_size = match view {
        ViewMode::Grid => 48.0,
        ViewMode::Tiles => 32.0,
        _ => 16.0,
    };

    if view == ViewMode::Grid || view == ViewMode::Tiles {
        return div()
            .id(SharedString::from(format!("{id_prefix}-alt-scroll")))
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(LIST_INSET))
            .overflow_y_scroll()
            .track_scroll(&ctx.scroll_handle)
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(S_8))
            .children(entries.iter().enumerate().map(|(i, entry)| {
                let is_sel = selected_name == Some(entry.name.as_str());
                let sel_name = entry.name.clone();
                let open_entry = entry.clone();
                let ctx_entry = entry.clone();
                let on_sel = on_select.clone();
                let on_op = on_open.clone();
                let on_ctx = on_context.clone();
                let probe = ctx.row_probes.get(i).cloned();
                let hover = ctx.hover.clone();
                let tile_w = if view == ViewMode::Grid { 116.0 } else { 232.0 };

                div()
                    .id(SharedString::from(format!("{id_prefix}-card-{i}")))
                    .relative()
                    .w(px(tile_w))
                    .p(px(S_12))
                    .rounded(px(R_8))
                    .bg(if is_sel {
                        palette.list_selection(focused)
                    } else {
                        palette.clear().into()
                    })
                    .flex()
                    .when(view == ViewMode::Grid, |el| {
                        el.flex_col().items_center().gap(px(S_8))
                    })
                    .when(view == ViewMode::Tiles, |el| {
                        el.flex_row().items_center().gap(px(S_12))
                    })
                    .cursor_pointer()
                    .on_hover(move |hovered: &bool, w, cx| {
                        hover(i, *hovered, w, cx);
                    })
                    .when_some(probe, |el, probe| {
                        el.child(WorkspaceViewContext::probe_canvas(probe))
                    })
                    .on_click(move |ev, w, cx| {
                        if ev.click_count() >= 2 {
                            on_op(open_entry.clone(), w, cx);
                        } else {
                            on_sel(sel_name.clone(), w, cx);
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |ev, w, cx| {
                        cx.stop_propagation();
                        on_ctx(
                            ctx_entry.clone(),
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            w,
                            cx,
                        );
                    })
                    .child(render_entry_icon(entry, palette, icon_size))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(S_2))
                            .overflow_hidden()
                            .child(
                                div()
                                    .text_size(px(if view == ViewMode::Grid {
                                        FS_12
                                    } else {
                                        FS_14
                                    }))
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(entry.name.clone()),
                            )
                            .when(view == ViewMode::Tiles, |el| {
                                el.child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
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

    if view == ViewMode::Columns {
        let selected = entries
            .iter()
            .find(|e| selected_name == Some(e.name.as_str()));
        let left_rows: Vec<AnyElement> = entries
            .iter()
            .enumerate()
            .map(|(i, entry)| {
                let is_sel = selected_name == Some(entry.name.as_str());
                let sel_name = entry.name.clone();
                let open_entry = entry.clone();
                let ctx_entry = entry.clone();
                let on_sel = on_select.clone();
                let on_op = on_open.clone();
                let on_ctx = on_context.clone();
                let probe = ctx.row_probes.get(i).cloned();
                let hover = ctx.hover.clone();
                div()
                    .id(SharedString::from(format!("{id_prefix}-cmp-{i}")))
                    .relative()
                    .h(px(H_ROW))
                    .px(px(S_8))
                    .rounded(px(R_8))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_8))
                    .bg(if is_sel {
                        palette.list_selection(focused)
                    } else {
                        palette.clear().into()
                    })
                    .cursor_pointer()
                    .on_hover(move |hovered: &bool, w, cx| {
                        hover(i, *hovered, w, cx);
                    })
                    .when_some(probe, |el, probe| {
                        el.child(WorkspaceViewContext::probe_canvas(probe))
                    })
                    .on_click(move |ev, w, cx| {
                        if ev.click_count() >= 2 {
                            on_op(open_entry.clone(), w, cx);
                        } else {
                            on_sel(sel_name.clone(), w, cx);
                        }
                    })
                    .on_mouse_down(MouseButton::Right, move |ev, w, cx| {
                        cx.stop_propagation();
                        on_ctx(
                            ctx_entry.clone(),
                            f32::from(ev.position.x),
                            f32::from(ev.position.y),
                            w,
                            cx,
                        );
                    })
                    .child(render_entry_icon(entry, palette, 15.0))
                    .child(
                        div()
                            .text_size(px(FS_14))
                            .text_color(palette.text())
                            .truncate()
                            .child(entry.name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        let right_content: AnyElement = match selected {
            Some(entry) => {
                let child_rows: Vec<AnyElement> = ctx
                    .column_children
                    .iter()
                    .enumerate()
                    .map(|(i, child)| {
                        let open_child = child.clone();
                        let on_op = on_open.clone();
                        div()
                            .id(SharedString::from(format!("{id_prefix}-col-child-{i}")))
                            .h(px(H_ROW))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash()))
                            .on_click(move |ev, w, cx| {
                                if ev.click_count() >= 2 {
                                    on_op(open_child.clone(), w, cx);
                                }
                            })
                            .child(render_entry_icon(child, palette, 15.0))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(FS_13))
                                    .text_color(palette.text())
                                    .truncate()
                                    .child(child.name.clone()),
                            )
                            .when(!child.is_dir, |el| {
                                el.child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(child.size_label.clone()),
                                )
                            })
                            .into_any_element()
                    })
                    .collect();
                let mut col = div().p(px(S_12)).flex().flex_col().gap(px(S_8)).child(
                    card(palette)
                        .p(px(S_12))
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .child(render_entry_icon(entry, palette, 28.0))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(S_2))
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(entry.name.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!(
                                            "{} · {}",
                                            entry.kind_label, entry.size_label
                                        )),
                                ),
                        ),
                );
                if entry.is_dir {
                    col = col.child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(format!(
                                "目录内容 · {} 项（双击打开）",
                                ctx.column_children.len()
                            )),
                    );
                    if child_rows.is_empty() {
                        col = col.child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("此目录为空"),
                        );
                    } else {
                        col = col.child(div().flex().flex_col().gap(px(S_2)).children(child_rows));
                    }
                } else {
                    col = col.child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_muted())
                            .child(entry.summary.clone()),
                    );
                }
                col.into_any_element()
            }
            None => div()
                .p(px(S_16))
                .text_size(px(FS_14))
                .text_color(palette.text_subtle())
                .child("选择左侧项目查看详情")
                .into_any_element(),
        };
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .overflow_hidden()
            .child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-cols-left")))
                    .w(px(260.0))
                    .h_full()
                    .flex_none()
                    .pr(px(S_8))
                    .border_r_1()
                    .border_color(palette.line())
                    .overflow_y_scroll()
                    .track_scroll(&ctx.scroll_handle)
                    .p(px(S_8))
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(left_rows),
            )
            .child(
                div()
                    .id(SharedString::from(format!("{id_prefix}-cols-right")))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(right_content),
            )
            .into_any_element();
    }

    // Compact 视图
    let compact_offset = f32::from(ctx.scroll_handle.offset().y);
    let compact_view_h = ctx.view_height.max(H_ROW_COMPACT);
    let compact_first = ((-compact_offset) / H_ROW_COMPACT).floor().max(0.0) as usize;
    let compact_start = compact_first.saturating_sub(6).min(entries.len());
    let compact_visible = (compact_view_h / H_ROW_COMPACT).ceil() as usize + 12;
    let compact_end = (compact_start + compact_visible).min(entries.len());
    div()
        .id(SharedString::from(format!("{id_prefix}-alt-scroll")))
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(S_12))
        .overflow_y_scroll()
        .track_scroll(&ctx.scroll_handle)
        .flex()
        .flex_col()
        .gap(px(S_2))
        .when(compact_start > 0, |el| {
            el.child(
                div()
                    .h(px((H_ROW_COMPACT + S_2) * compact_start as f32))
                    .flex_none(),
            )
        })
        .children(
            entries[compact_start..compact_end]
                .iter()
                .enumerate()
                .map(|(offset, entry)| {
                    let i = compact_start + offset;
                    let is_sel = selected_name == Some(entry.name.as_str());
                    let sel_name = entry.name.clone();
                    let open_entry = entry.clone();
                    let ctx_entry = entry.clone();
                    let on_sel = on_select.clone();
                    let on_op = on_open.clone();
                    let on_ctx = on_context.clone();
                    let probe = ctx.row_probes.get(i).cloned();
                    let hover = ctx.hover.clone();
                    div()
                        .id(SharedString::from(format!("{id_prefix}-cmp-{i}")))
                        .relative()
                        .h(px(H_ROW_COMPACT))
                        .flex_none()
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .bg(if is_sel {
                            palette.list_selection(focused)
                        } else {
                            palette.clear().into()
                        })
                        .cursor_pointer()
                        .on_hover(move |hovered: &bool, w, cx| {
                            hover(i, *hovered, w, cx);
                        })
                        .when_some(probe, |el, probe| {
                            el.child(WorkspaceViewContext::probe_canvas(probe))
                        })
                        .on_click(move |ev, w, cx| {
                            if ev.click_count() >= 2 {
                                on_op(open_entry.clone(), w, cx);
                            } else {
                                on_sel(sel_name.clone(), w, cx);
                            }
                        })
                        .on_mouse_down(MouseButton::Right, move |ev, w, cx| {
                            cx.stop_propagation();
                            on_ctx(
                                ctx_entry.clone(),
                                f32::from(ev.position.x),
                                f32::from(ev.position.y),
                                w,
                                cx,
                            );
                        })
                        .child(render_entry_icon(entry, palette, 15.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(FS_14))
                                .text_color(palette.text())
                                .truncate()
                                .child(entry.name.clone()),
                        )
                }),
        )
        .when(compact_end < entries.len(), |el| {
            el.child(
                div()
                    .h(px(
                        (H_ROW_COMPACT + S_2) * (entries.len() - compact_end) as f32
                    ))
                    .flex_none(),
            )
        })
        .into_any_element()
}

/// 按需右侧辅助面板：只读快速预览（文本 / 图片 / 元数据）。
pub fn render_preview_panel(entry: Option<&MockEntry>, palette: &FmPalette) -> AnyElement {
    let mut panel = div()
        .id("workspace-preview-scroll")
        .w(px(268.0))
        .h_full()
        .rounded(px(R_8))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .overflow_y_scroll()
        .child(
            div()
                .text_size(px(FS_12))
                .font_weight(FW_STRONG)
                .text_color(palette.text_subtle())
                .child("预览"),
        );
    if let Some(item) = entry.cloned() {
        let is_image = !item.is_dir
            && item
                .name
                .rsplit_once('.')
                .map(|(_, ext)| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
                    )
                })
                .unwrap_or(false);
        let full_path = item.full_path();
        panel = panel
            .child(
                card(palette)
                    .py(px(S_16))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(render_entry_icon(&item, palette, 44.0)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(
                        div()
                            .text_size(px(FS_15))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .child(item.name.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(item.summary.clone()),
                    ),
            );
        if is_image {
            panel = panel.child(
                card(palette)
                    .w_full()
                    .max_h(px(220.0))
                    .p(px(S_8))
                    .flex()
                    .items_center()
                    .justify_center()
                    .overflow_hidden()
                    .child(img(full_path.clone()).max_w(px(220.0)).max_h(px(200.0))),
            );
        } else if !item.is_dir {
            if let Some(text) = crate::fm_state::read_text_preview(&full_path, 64 * 1024) {
                panel = panel.child(
                    card(palette).w_full().h(px(240.0)).p(px(S_8)).child(
                        div()
                            .id("workspace-preview-text")
                            .size_full()
                            .overflow_y_scroll()
                            .mono_font()
                            .text_size(px(FS_12))
                            .line_height(px(18.0))
                            .text_color(palette.text())
                            .child(text),
                    ),
                );
            } else {
                panel = panel.child(
                    div()
                        .p(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child("二进制文件或超过 64KB，不提供文本预览；按 Space 可打开快速预览"),
                );
            }
        } else {
            panel = panel.child(
                div()
                    .p(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child("文件夹：双击进入目录"),
            );
        }
        panel = panel.child(
            card(palette)
                .p(px(S_12))
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(meta_row("类型", &item.kind_label, palette))
                .child(meta_row("大小", &item.size_label, palette))
                .child(meta_row("修改", &item.modified, palette))
                .child(meta_row("位置", &item.parent_path, palette)),
        );
    } else {
        panel = panel.child(
            div()
                .text_size(px(FS_13))
                .text_color(palette.text_subtle())
                .child("选中任意项目查看预览详情（按 Space 快速预览）"),
        );
    }
    panel.into_any_element()
}

fn meta_row(label: &'static str, value: &str, palette: &FmPalette) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .text_size(px(FS_12))
        .child(div().text_color(palette.text_subtle()).child(label))
        .child(
            div()
                .text_color(palette.text_muted())
                .truncate()
                .child(value.to_owned()),
        )
}
