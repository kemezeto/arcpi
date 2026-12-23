use gpui::{div, prelude::*, px, SharedString};

use crate::components::{card, icon};
use crate::file_icons::render_file_icon_for_name;
use crate::fm_state::{FmState, FolderPrefs, MockEntry, SortDir, SortField, ViewMode};
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, FS_12, FS_13, FS_14, FS_15, FS_24, FW_STRONG, H_HEADER, H_ROW, H_ROW_COMPACT,
    LIST_INSET, ROW_WASH_INSET, R_12, R_4, R_8, R_ROW, S_12, S_16, S_2, S_20, S_24, S_4, S_6, S_8,
};

/// 双层立体暖黄文件夹图标（MIT 原创纯几何层叠：背板 + 内衬白纸（大图）+ 前翻盖 + 顶部高光沿）。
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
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_context: impl Fn(MockEntry, f32, f32, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_sort: impl Fn(SortField, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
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
    let text_hi = palette.text();

    div()
        .flex_1()
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        // 表头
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
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-mod")))
                            .w(px(140.0))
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
                            }),
                    )
                })
                .when(prefs.show_kind_col, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-kind")))
                            .w(px(130.0))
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
                            }),
                    )
                })
                .when(prefs.show_size_col, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("{id_prefix}-hdr-size")))
                            .w(px(88.0))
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
                            }),
                    )
                }),
        )
        // 行列表（上下内缩 row_wash_inset 2px，让相邻高亮行保持 Arke 精致呼吸感）
        .child(
            div()
                .flex_1()
                .w_full()
                .flex()
                .flex_col()
                .py(px(S_4))
                .px(px(LIST_INSET - S_8))
                .overflow_hidden()
                .children(entries.iter().enumerate().map(|(i, entry)| {
                    let is_sel = selected_name == Some(entry.name.as_str());
                    let sel_name = entry.name.clone();
                    let open_entry = entry.clone();
                    let ctx_entry = entry.clone();
                    let on_sel = on_select.clone();
                    let on_op = on_open.clone();
                    let on_ctx = on_context.clone();
                    let hover_bg = palette.wash();
                    let text_color = if entry.hidden {
                        palette.text_subtle()
                    } else {
                        palette.text()
                    };

                    div()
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
                        .on_mouse_down(gpui::MouseButton::Right, move |ev, w, cx| {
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
                                .when(!is_sel, |el| el.hover(move |s| s.bg(hover_bg)))
                                .child(
                                    div()
                                        .flex_1()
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
                                            .w(px(140.0))
                                            .pl(px(S_12))
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_muted())
                                            .child(entry.modified.clone()),
                                    )
                                })
                                .when(prefs.show_kind_col, |el| {
                                    el.child(
                                        div()
                                            .w(px(130.0))
                                            .pl(px(S_12))
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(entry.kind_label.clone()),
                                    )
                                })
                                .when(prefs.show_size_col, |el| {
                                    el.child(
                                        div()
                                            .w(px(88.0))
                                            .pl(px(S_12))
                                            .flex()
                                            .justify_end()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_muted())
                                            .child(entry.size_label.clone()),
                                    )
                                }),
                        )
                })),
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
    on_select: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_open: impl Fn(MockEntry, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
    on_context: impl Fn(MockEntry, f32, f32, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let icon_size = match view {
        ViewMode::Grid => 48.0,
        ViewMode::Tiles => 32.0,
        _ => 16.0,
    };

    if view == ViewMode::Grid || view == ViewMode::Tiles {
        return div()
            .flex_1()
            .w_full()
            .p(px(LIST_INSET))
            .flex()
            .flex_wrap()
            .content_start()
            .gap(px(S_8))
            .overflow_hidden()
            .children(entries.iter().enumerate().map(|(i, entry)| {
                let is_sel = selected_name == Some(entry.name.as_str());
                let sel_name = entry.name.clone();
                let open_entry = entry.clone();
                let ctx_entry = entry.clone();
                let on_sel = on_select.clone();
                let on_op = on_open.clone();
                let on_ctx = on_context.clone();
                let hover_bg = palette.wash();
                let tile_w = if view == ViewMode::Grid { 116.0 } else { 232.0 };

                div()
                    .id(SharedString::from(format!("{id_prefix}-card-{i}")))
                    .w(px(tile_w))
                    .p(px(S_12))
                    .rounded(px(R_8))
                    .bg(if is_sel {
                        palette.list_selection(focused)
                    } else {
                        palette.clear().into()
                    })
                    .when(!is_sel, |el| el.hover(move |s| s.bg(hover_bg)))
                    .flex()
                    .when(view == ViewMode::Grid, |el| {
                        el.flex_col().items_center().gap(px(S_8))
                    })
                    .when(view == ViewMode::Tiles, |el| {
                        el.flex_row().items_center().gap(px(S_12))
                    })
                    .cursor_pointer()
                    .on_click(move |ev, w, cx| {
                        if ev.click_count() >= 2 {
                            on_op(open_entry.clone(), w, cx);
                        } else {
                            on_sel(sel_name.clone(), w, cx);
                        }
                    })
                    .on_mouse_down(gpui::MouseButton::Right, move |ev, w, cx| {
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

    // Compact & Columns 视图
    div()
        .flex_1()
        .w_full()
        .p(px(S_12))
        .flex()
        .when(view == ViewMode::Columns, |el| el.flex_row().gap(px(S_12)))
        .when(view != ViewMode::Columns, |el| el.flex_col().gap(px(S_2)))
        .overflow_hidden()
        .child(
            div()
                .when(view == ViewMode::Columns, |el| {
                    el.w(px(260.0))
                        .pr(px(S_8))
                        .border_r_1()
                        .border_color(palette.line())
                })
                .when(view != ViewMode::Columns, |el| el.w_full())
                .flex()
                .flex_col()
                .gap(px(S_2))
                .children(entries.iter().enumerate().map(|(i, entry)| {
                    let is_sel = selected_name == Some(entry.name.as_str());
                    let sel_name = entry.name.clone();
                    let open_entry = entry.clone();
                    let ctx_entry = entry.clone();
                    let on_sel = on_select.clone();
                    let on_op = on_open.clone();
                    let on_ctx = on_context.clone();
                    let hover_bg = palette.wash();
                    div()
                        .id(SharedString::from(format!("{id_prefix}-cmp-{i}")))
                        .h(px(if view == ViewMode::Columns {
                            H_ROW
                        } else {
                            H_ROW_COMPACT
                        }))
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
                        .when(!is_sel, |el| el.hover(move |s| s.bg(hover_bg)))
                        .cursor_pointer()
                        .on_click(move |ev, w, cx| {
                            if ev.click_count() >= 2 {
                                on_op(open_entry.clone(), w, cx);
                            } else {
                                on_sel(sel_name.clone(), w, cx);
                            }
                        })
                        .on_mouse_down(gpui::MouseButton::Right, move |ev, w, cx| {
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
                })),
        )
        .when(view == ViewMode::Columns, |el| {
            let selected = entries
                .iter()
                .find(|e| selected_name == Some(e.name.as_str()));
            el.child(
                div()
                    .flex_1()
                    .p(px(S_16))
                    .flex()
                    .flex_col()
                    .gap(px(S_12))
                    .when_some(selected, |el, e| {
                        el.child(
                            card(palette)
                                .p(px(S_20))
                                .flex()
                                .flex_col()
                                .gap(px(S_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_12))
                                        .child(render_entry_icon(e, palette, 36.0))
                                        .child(
                                            div()
                                                .flex()
                                                .flex_col()
                                                .gap(px(S_2))
                                                .child(
                                                    div()
                                                        .text_size(px(FS_15))
                                                        .font_weight(FW_STRONG)
                                                        .text_color(palette.text())
                                                        .child(e.name.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(FS_12))
                                                        .text_color(palette.text_subtle())
                                                        .child(format!(
                                                            "{} · {}",
                                                            e.kind_label, e.size_label
                                                        )),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text_muted())
                                        .child(e.summary.clone()),
                                ),
                        )
                    })
                    .when(selected.is_none(), |el| {
                        el.child(
                            div()
                                .text_size(px(FS_14))
                                .text_color(palette.text_subtle())
                                .child("选择左侧项目查看详情"),
                        )
                    }),
            )
        })
        .into_any_element()
}

/// Arke 主页仪表盘视图（真实项目卡片 + 本机磁盘入口 + Agent 状态）。
pub fn render_home_view(
    id_prefix: &str,
    projects: &[(String, String)],
    palette: &FmPalette,
    on_navigate: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static + Clone,
) -> impl IntoElement {
    let fav_colors = [
        palette.fav_desktop,
        palette.fav_downloads,
        palette.fav_docs,
        palette.fav_pictures,
        palette.fav_music,
        palette.fav_videos,
    ];

    let bots = [
        ("Claude Code", "JSON Stream · 待命", palette.signal()),
        ("Codex", "JSON-RPC 2.0 · 待命", palette.diff_unique()),
        ("Pi", "RPC Mode · 待命", palette.success),
    ];

    let hover_bg = palette.wash_strong();

    div()
        .flex_1()
        .w_full()
        .px(px(S_24))
        .py(px(S_20))
        .flex()
        .flex_col()
        .gap(px(S_20))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_24))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("主页"),
                )
                .child(
                    div()
                        .text_size(px(FS_14))
                        .text_color(palette.text_subtle())
                        .child("Arke 风格工作台首页 · 快速进入常用项目、驱动器与 Agent 节点"),
                ),
        )
        // 真实项目卡片组（来自当前工作区项目列表）
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading("项目", palette))
                .when(projects.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child(
                                "还没有项目：在左侧“此电脑”中添加本地项目目录后，会显示在这里。",
                            ),
                    )
                })
                .child(div().flex().flex_wrap().gap(px(S_8)).children(
                    projects.iter().enumerate().map(|(i, (name, path))| {
                        let nav = on_navigate.clone();
                        let target = path.clone();
                        let color = fav_colors[i % fav_colors.len()];
                        card(palette)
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
                                    .flex()
                                    .flex_col()
                                    .gap(px(S_2))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_size(px(FS_14))
                                            .text_color(palette.text())
                                            .truncate()
                                            .child(name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .truncate()
                                            .child(path.clone()),
                                    ),
                            )
                    }),
                )),
        )
        // 设备与驱动器
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading("此电脑", palette))
                .child(div().flex().flex_wrap().gap(px(S_8)).child({
                    let nav = on_navigate.clone();
                    card(palette)
                        .id(SharedString::from(format!("{id_prefix}-home-this-pc")))
                        .w(px(280.0))
                        .p(px(S_12))
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hover_bg))
                        .on_click(move |_, w, cx| nav("此电脑".to_owned(), w, cx))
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
                        )
                })),
        )
        // Bot & WSL 快速入口
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(section_heading("bot 与 WSL", palette))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(S_8))
                        .children(bots.into_iter().enumerate().map(|(i, (name, sub, color))| {
                            let nav = on_navigate.clone();
                            card(palette)
                                .id(SharedString::from(format!("{id_prefix}-home-bot-{i}")))
                                .w(px(196.0))
                                .p(px(S_12))
                                .flex()
                                .items_center()
                                .gap(px(S_12))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_, w, cx| nav("bot".to_owned(), w, cx))
                                .child(icon(LucideIcon::Bot, 18.0, color))
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(S_2))
                                        .child(
                                            div()
                                                .text_size(px(FS_14))
                                                .text_color(palette.text())
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_subtle())
                                                .child(sub),
                                        ),
                                )
                        }))
                        .child({
                            let nav = on_navigate;
                            card(palette)
                                .id(SharedString::from(format!("{id_prefix}-home-wsl")))
                                .w(px(196.0))
                                .p(px(S_12))
                                .flex()
                                .items_center()
                                .gap(px(S_12))
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover_bg))
                                .on_click(move |_, w, cx| nav("WSL".to_owned(), w, cx))
                                .child(icon(LucideIcon::Terminal, 18.0, palette.text_muted()))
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
                                                .child("Ubuntu-24.04"),
                                        ),
                                )
                        }),
                ),
        )
}

fn section_heading(title: &'static str, palette: &FmPalette) -> impl IntoElement {
    div()
        .text_size(px(FS_15))
        .font_weight(FW_STRONG)
        .text_color(palette.text())
        .child(title)
}

/// 按需右侧辅助面板：快速预览（Arke 纸张卡片样式）。
pub fn render_preview_panel(entry: Option<&MockEntry>, palette: &FmPalette) -> impl IntoElement {
    div()
        .w(px(268.0))
        .h_full()
        .rounded(px(R_8))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_16))
        .child(
            div()
                .text_size(px(FS_12))
                .font_weight(FW_STRONG)
                .text_color(palette.text_subtle())
                .child("预览"),
        )
        .when_some(entry.cloned(), |el, item| {
            el.child(
                card(palette)
                    .py(px(S_24))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(render_entry_icon(&item, palette, 56.0)),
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
            )
            .child(
                card(palette)
                    .p(px(S_12))
                    .flex()
                    .flex_col()
                    .gap(px(S_8))
                    .child(meta_row("类型", &item.kind_label, palette))
                    .child(meta_row("大小", &item.size_label, palette))
                    .child(meta_row("修改", &item.modified, palette))
                    .child(meta_row("位置", &item.parent_path, palette)),
            )
        })
        .when(entry.is_none(), |el| {
            el.child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("选中任意项目查看预览详情（按 Space 快速预览）"),
            )
        })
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

/// 按需右侧辅助面板：操作中心（Arke 纸张卡片 + 日志条目）。
pub fn render_operations_panel(fm: &FmState, palette: &FmPalette) -> impl IntoElement {
    div()
        .w(px(280.0))
        .h_full()
        .rounded(px(R_8))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("操作中心"),
                )
                .child(
                    div()
                        .px(px(S_6))
                        .py(px(1.0))
                        .rounded(px(R_4))
                        .bg(palette.wash())
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!("{}", fm.operations.len())),
                ),
        )
        .children(fm.operations.iter().take(10).map(|op| {
            card(palette)
                .p(px(S_12))
                .rounded(px(R_12))
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(FS_13))
                        .child(
                            div()
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(op.label.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(op.timestamp.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(op.detail.clone()),
                )
        }))
}
