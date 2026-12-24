use super::*;
use crate::components::menu_row;
use crate::fm_files::{preview_entry_for_path, visible_right_panel_entries, FileSortField};

/// 将目录路径拆为可点击面包屑 `(完整路径, 展示标签)`。
pub(super) fn path_crumbs(path: &str) -> Vec<(String, String)> {
    use std::path::{Component, Path, PathBuf};
    let p = Path::new(path);
    let mut acc = PathBuf::new();
    let mut out: Vec<(String, String)> = Vec::new();
    for comp in p.components() {
        acc.push(comp.as_os_str());
        let label = match comp {
            Component::Prefix(prefix) => prefix.as_os_str().to_string_lossy().into_owned(),
            Component::RootDir => std::path::MAIN_SEPARATOR.to_string(),
            Component::CurDir => ".".to_owned(),
            Component::ParentDir => "..".to_owned(),
            Component::Normal(part) => part.to_string_lossy().into_owned(),
        };
        if matches!(comp, Component::RootDir) {
            if let Some(last) = out.last_mut() {
                if last.1.ends_with(':') {
                    last.0 = acc.to_string_lossy().into_owned();
                    continue;
                }
            }
        }
        out.push((acc.to_string_lossy().into_owned(), label));
    }
    if out.is_empty() {
        out.push((path.to_owned(), path.to_owned()));
    }
    out
}

impl ArcPiShell {
    /// 打开右侧文件面板的只读快速预览（文本/图片复用全局 QuickPreview 浮层）。
    pub(crate) fn open_right_panel_file_preview(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(entry) = preview_entry_for_path(&path) else {
            self.fm.toast = Some(ToastNotice {
                message: format!("无法预览：{path}"),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        if entry.is_dir {
            self.fm.refresh_right_panel_files(Some(path));
            cx.notify();
            return;
        }
        let preview = crate::fm_state::read_text_preview(&entry.full_path(), 64 * 1024);
        self.fm.overlay = Some(FmOverlay::QuickPreview { entry, preview });
        cx.notify();
    }

    /// 右侧文件面板：面包屑/可编辑路径、搜索、排序、隐藏文件、截断提示与只读条目交互。
    pub(super) fn render_files_browser(
        &self,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> AnyElement {
        let fm = &self.fm;
        let Some(tab) = fm.right_panel.active_tab() else {
            return div().into_any_element();
        };
        let tab_id = tab.id;
        let browse_path = tab.browse_path.clone();
        let browse_label = browse_path
            .clone()
            .unwrap_or_else(|| "未选择项目目录".to_owned());
        let has_dir = browse_path.is_some();
        let error = tab.load_error.clone();
        let has_error = error.is_some();
        let truncated = tab.file_truncated;
        let query = tab.file_search.value.trim().to_lowercase();
        let total_entries = tab.entries.len();
        let entries = visible_right_panel_entries(tab);
        let selected_path = tab.selected_path.clone();
        let list_focused = tab.list_focused;
        let sort_field = tab.file_sort;
        let sort_desc = tab.file_sort_desc;
        let show_hidden = tab.show_hidden;
        let search_focused = tab.file_search_focused;
        let path_focused = tab.file_path_focused;
        let search_empty = tab.file_search.value.is_empty();
        let search_dirty = !query.is_empty();

        tab.file_search.prepare_layout(13.0);
        let search_layout_paint = tab.file_search.layout_cell();
        let search_inner: AnyElement = if search_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if search_focused {
                row = row.child(blinking_caret(
                    "rp-files-search-empty-caret",
                    15.0,
                    palette.signal(),
                ));
            }
            row.child(tab.file_search.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &tab.file_search,
                palette,
                search_focused,
                "rp-files-search-caret",
                15.0,
                13.0,
                window,
            )
            .into_any_element()
        };

        tab.file_path_input.prepare_layout(13.0);
        let path_layout_paint = tab.file_path_input.layout_cell();
        let path_empty = tab.file_path_input.value.is_empty();
        let path_inner: AnyElement = if path_empty {
            let mut row = div().flex().items_center().gap(px(1.0));
            if path_focused {
                row = row.child(blinking_caret(
                    "rp-files-path-empty-caret",
                    15.0,
                    palette.signal(),
                ));
            }
            row.child(tab.file_path_input.placeholder.clone())
                .into_any_element()
        } else {
            render_field_text_content(
                &tab.file_path_input,
                palette,
                path_focused,
                "rp-files-path-caret",
                15.0,
                13.0,
                window,
            )
            .into_any_element()
        };

        let path_for_copy = browse_label.clone();
        let path_for_main = browse_label.clone();
        let path_for_term = browse_label.clone();
        let crumbs = browse_path.as_deref().map(path_crumbs).unwrap_or_default();

        let glide_root = self.right_panel_root_probe.clone();
        let glide_probe_prefix = format!("rp-file-{tab_id}-");
        let mut rows: Vec<AnyElement> = Vec::with_capacity(entries.len() + 1);
        let palette_tip = *palette;
        for (idx, item) in entries.iter().enumerate() {
            let is_dir = item.is_dir;
            let next_path = item.path.clone();
            let copy_path = item.path.clone();
            let term_path = item.path.clone();
            let select_path = item.path.clone();
            let select_path_ctx = item.path.clone();
            let hover_path = item.path.clone();
            let menu_path = item.path.clone();
            let menu_name = item.name.clone();
            let is_selected = selected_path.as_deref() == Some(item.path.as_str());
            let glide_key = format!("{glide_probe_prefix}{idx}");
            let glide_prefix_row = glide_probe_prefix.clone();
            let glide_probe = self.right_panel_probe(&glide_key);
            let glide_probe_draw = glide_probe.clone();
            let glide_root_row = glide_root.clone();
            let row_group: SharedString = format!("rp-file-row-{tab_id}-{idx}").into();
            rows.push(
                div()
                    .id(SharedString::from(format!("rp-entry-{idx}")))
                    .group(row_group.clone())
                    .relative()
                    .child(Self::right_panel_probe_canvas(glide_probe_draw))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            if let (Some(row), Some(root)) =
                                (glide_probe.get(), glide_root_row.get())
                            {
                                this.right_panel_glide.point_at(
                                    format!("{glide_prefix_row}{idx}"),
                                    row[1] - root[1],
                                    row[3],
                                );
                            }
                            cx.notify();
                        }
                    }))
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
                    .when(is_selected, |el| el.bg(palette.selection()))
                    .when(list_focused && is_selected, |el| {
                        el.bg(palette.wash_strong())
                    })
                    .on_click(cx.listener(move |this, ev: &gpui::ClickEvent, _, cx| {
                        cx.stop_propagation();
                        if let Some(tab) = this
                            .fm
                            .right_panel
                            .tabs
                            .iter_mut()
                            .find(|tab| tab.id == tab_id)
                        {
                            tab.list_focused = true;
                            tab.selected_path = Some(select_path.clone());
                            tab.file_search_focused = false;
                            tab.file_path_focused = false;
                        }
                        this.fm.right_terminal_focused = false;
                        this.fm.overlay = None;
                        if is_dir {
                            this.fm.refresh_right_panel_files(Some(next_path.clone()));
                        } else if ev.click_count() >= 2 {
                            this.open_right_panel_file_preview(next_path.clone(), cx);
                        }
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if let Some(tab) = this
                                .fm
                                .right_panel
                                .tabs
                                .iter_mut()
                                .find(|tab| tab.id == tab_id)
                            {
                                tab.list_focused = true;
                                tab.selected_path = Some(select_path_ctx.clone());
                            }
                            let pos = ev.position;
                            this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                            this.fm.overlay = Some(FmOverlay::RightPanelFileMenu {
                                path: menu_path.clone(),
                                name: menu_name.clone(),
                                is_dir,
                            });
                            cx.notify();
                        }),
                    )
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
                                    .child(item.name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_2))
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
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "rp-entry-actions-{tab_id}-{idx}"
                                    )))
                                    .invisible()
                                    .group_hover(row_group.clone(), |s| s.visible())
                                    .flex()
                                    .items_center()
                                    .gap(px(1.0))
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-entry-copy-{tab_id}-{idx}"
                                            )))
                                            .tooltip(move |_window, cx| {
                                                crate::components::tooltip_view(
                                                    cx,
                                                    "复制路径",
                                                    palette_tip,
                                                )
                                            })
                                            .size(px(22.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.copy_path_to_clipboard(copy_path.clone(), cx);
                                            }))
                                            .child(icon(
                                                LucideIcon::Copy,
                                                12.0,
                                                palette.text_subtle(),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id(SharedString::from(format!(
                                                "rp-entry-terminal-{tab_id}-{idx}"
                                            )))
                                            .tooltip(move |_window, cx| {
                                                crate::components::tooltip_view(
                                                    cx,
                                                    "在右侧终端打开",
                                                    palette_tip,
                                                )
                                            })
                                            .size(px(22.0))
                                            .rounded(px(4.0))
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .hover(|s| s.bg(palette.wash_strong()))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                this.open_path_in_right_terminal(
                                                    term_path.clone(),
                                                    cx,
                                                );
                                            }))
                                            .child(icon(
                                                LucideIcon::Terminal,
                                                12.0,
                                                palette.text_subtle(),
                                            )),
                                    )
                                    .when(!is_dir, |el| {
                                        el.child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "rp-entry-preview-{tab_id}-{idx}"
                                                )))
                                                .tooltip(move |_window, cx| {
                                                    crate::components::tooltip_view(
                                                        cx,
                                                        "快速预览",
                                                        palette_tip,
                                                    )
                                                })
                                                .size(px(22.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .hover(|s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.open_right_panel_file_preview(
                                                        hover_path.clone(),
                                                        cx,
                                                    );
                                                }))
                                                .child(icon(
                                                    LucideIcon::FileText,
                                                    12.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                    }),
                            ),
                    )
                    .into_any_element(),
            );
        }

        let crumb_nodes: Vec<AnyElement> = crumbs
            .into_iter()
            .enumerate()
            .map(|(idx, (path, label))| {
                let path_click = path.clone();
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.0))
                    .when(idx > 0, |el| {
                        el.child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child("›"),
                        )
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-crumb-{tab_id}-{idx}")))
                            .px(px(4.0))
                            .py(px(2.0))
                            .rounded(px(R_4))
                            .text_size(px(FS_12))
                            .mono_font()
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.fm.refresh_right_panel_files(Some(path_click.clone()));
                                cx.notify();
                            }))
                            .child(label),
                    )
                    .into_any_element()
            })
            .collect();

        let path_for_edit = browse_path.clone();

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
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
                        with_tooltip(
                            icon_button(
                                "rp-files-up",
                                LucideIcon::ArrowUp,
                                IconButtonSize::Compact,
                                false,
                                true,
                                palette,
                            ),
                            "返回上级目录",
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.navigate_right_panel_parent();
                            cx.notify();
                        })),
                    )
                    .when(!path_focused, |el| {
                        el.child(
                            div()
                                .id("rp-files-crumbs")
                                .flex_1()
                                .min_w_0()
                                .overflow_x_scroll()
                                .flex()
                                .items_center()
                                .gap(px(S_2))
                                .when(crumbs_empty(&browse_path), |el| {
                                    el.child(
                                        div()
                                            .px(px(S_6))
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .truncate()
                                            .child(browse_label.clone()),
                                    )
                                })
                                .children(crumb_nodes),
                        )
                    })
                    .when(path_focused, |el| {
                        el.child(
                            div()
                                .id(SharedString::from(format!("rp-files-path-box-{tab_id}")))
                                .role(gpui::Role::TextInput)
                                .aria_label("编辑目录路径")
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .h(px(28.0))
                                .px(px(S_8))
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.signal_line())
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .text_color(if path_empty {
                                    palette.text_subtle()
                                } else {
                                    palette.text()
                                })
                                .child(
                                    canvas(
                                        move |bounds, _w, _cx| {
                                            let l = f32::from(bounds.origin.x) + 8.0;
                                            let t = f32::from(bounds.origin.y);
                                            let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                                            let h = f32::from(bounds.size.height);
                                            let mut info =
                                                path_layout_paint.get().unwrap_or_default();
                                            info.left = l;
                                            info.top = t;
                                            info.width = w;
                                            info.height = h;
                                            path_layout_paint.set(Some(info));
                                        },
                                        |_bounds, (), _w, _cx| {},
                                    )
                                    .absolute()
                                    .top_0()
                                    .left_0()
                                    .size_full(),
                                )
                                .child(div().flex_1().min_w_0().child(path_inner))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(
                                        move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                            cx.stop_propagation();
                                            this.fm.right_terminal_focused = false;
                                            this.fm.overlay = None;
                                            this.text_menu = None;
                                            if let Some(tab) = this
                                                .fm
                                                .right_panel
                                                .tabs
                                                .iter_mut()
                                                .find(|tab| tab.id == tab_id)
                                            {
                                                tab.file_path_focused = true;
                                                tab.file_search_focused = false;
                                                tab.list_focused = false;
                                                let byte = tab
                                                    .file_path_input
                                                    .byte_at_point(
                                                        window,
                                                        f32::from(ev.position.x),
                                                        f32::from(ev.position.y),
                                                    )
                                                    .unwrap_or(tab.file_path_input.value.len());
                                                if ev.click_count >= 3 {
                                                    tab.file_path_input.select_all();
                                                } else if ev.click_count == 2 {
                                                    tab.file_path_input.select_word_at_byte(byte);
                                                } else {
                                                    tab.file_path_input
                                                        .set_caret_byte(byte, ev.modifiers.shift);
                                                }
                                                tab.file_path_input.dragging = true;
                                            }
                                            cx.notify();
                                        },
                                    ),
                                ),
                        )
                    })
                    .child(
                        with_tooltip(
                            icon_button(
                                "rp-files-edit-path",
                                LucideIcon::Pencil,
                                IconButtonSize::Compact,
                                path_focused,
                                true,
                                palette,
                            ),
                            "编辑目录路径",
                            palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(tab) = this
                                .fm
                                .right_panel
                                .tabs
                                .iter_mut()
                                .find(|tab| tab.id == tab_id)
                            {
                                if tab.file_path_focused {
                                    tab.file_path_focused = false;
                                } else {
                                    tab.file_path_input
                                        .set_value(path_for_edit.clone().unwrap_or_default());
                                    tab.file_path_input.select_all();
                                    tab.file_path_focused = true;
                                    tab.file_search_focused = false;
                                    tab.list_focused = false;
                                }
                            }
                            this.fm.right_terminal_focused = false;
                            cx.notify();
                        })),
                    )
                    .child(
                        with_tooltip(
                            icon_button(
                                "rp-files-refresh",
                                LucideIcon::RefreshCw,
                                IconButtonSize::Compact,
                                false,
                                true,
                                palette,
                            ),
                            "刷新文件列表",
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.refresh_right_panel_files(None);
                            this.fm.toast = Some(ToastNotice {
                                message: "已刷新文件列表".to_owned(),
                                can_undo: false,
                            });
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px(px(S_8))
                    .py(px(S_6))
                    .border_b_1()
                    .border_color(palette.line())
                    .flex()
                    .flex_none()
                    .flex_col()
                    .gap(px(S_6))
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-files-search-box-{tab_id}")))
                            .role(gpui::Role::TextInput)
                            .aria_label("搜索当前目录")
                            .relative()
                            .h(px(30.0))
                            .w_full()
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .border_1()
                            .border_color(if search_focused {
                                palette.signal_line()
                            } else {
                                palette.line()
                            })
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .text_size(px(FS_13))
                            .text_color(if search_empty {
                                palette.text_subtle()
                            } else {
                                palette.text()
                            })
                            .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
                            .child(
                                canvas(
                                    move |bounds, _w, _cx| {
                                        let l = f32::from(bounds.origin.x) + 8.0;
                                        let t = f32::from(bounds.origin.y);
                                        let w = (f32::from(bounds.size.width) - 16.0).max(0.0);
                                        let h = f32::from(bounds.size.height);
                                        let mut info =
                                            search_layout_paint.get().unwrap_or_default();
                                        info.left = l;
                                        info.top = t;
                                        info.width = w;
                                        info.height = h;
                                        search_layout_paint.set(Some(info));
                                    },
                                    |_bounds, (), _w, _cx| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .child(div().flex_1().min_w_0().child(search_inner))
                            .when(search_dirty, |el| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!(
                                            "rp-files-search-clear-{tab_id}"
                                        )))
                                        .size(px(18.0))
                                        .rounded(px(4.0))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.wash_strong()))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            if let Some(tab) = this
                                                .fm
                                                .right_panel
                                                .tabs
                                                .iter_mut()
                                                .find(|tab| tab.id == tab_id)
                                            {
                                                tab.file_search.clear();
                                                tab.file_search_focused = true;
                                            }
                                            cx.notify();
                                        }))
                                        .child(icon(LucideIcon::X, 11.0, palette.text_subtle())),
                                )
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.fm.right_terminal_focused = false;
                                    this.fm.path_input_focused = false;
                                    this.fm.chat_reply_focused = false;
                                    this.fm.new_chat.focused = false;
                                    this.fm.search_focused = false;
                                    this.fm.settings.search_focused = false;
                                    this.fm.overlay = None;
                                    this.text_menu = None;
                                    if let Some(tab) = this
                                        .fm
                                        .right_panel
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == tab_id)
                                    {
                                        tab.file_search_focused = true;
                                        tab.file_path_focused = false;
                                        tab.list_focused = false;
                                        let byte = tab
                                            .file_search
                                            .byte_at_point(
                                                window,
                                                f32::from(ev.position.x),
                                                f32::from(ev.position.y),
                                            )
                                            .unwrap_or(tab.file_search.value.len());
                                        if ev.click_count >= 3 {
                                            tab.file_search.select_all();
                                        } else if ev.click_count == 2 {
                                            tab.file_search.select_word_at_byte(byte);
                                        } else {
                                            tab.file_search
                                                .set_caret_byte(byte, ev.modifiers.shift);
                                        }
                                        tab.file_search.dragging = true;
                                    }
                                    cx.notify();
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(tab) = this
                                        .fm
                                        .right_panel
                                        .tabs
                                        .iter_mut()
                                        .find(|tab| tab.id == tab_id)
                                    {
                                        tab.file_search_focused = true;
                                    }
                                    this.fm.right_terminal_focused = false;
                                    this.fm.path_input_focused = false;
                                    this.fm.overlay = None;
                                    this.text_menu =
                                        Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                    cx.notify();
                                }),
                            ),
                    )
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_4))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_4))
                                    .child(
                                        button(
                                            format!("rp-files-sort-{tab_id}"),
                                            format!(
                                                "{} {}",
                                                sort_field.label(),
                                                if sort_desc { "↓" } else { "↑" }
                                            ),
                                            None,
                                            ButtonVariant::Quiet,
                                            ButtonSize::Small,
                                            palette,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.file_sort = match tab.file_sort {
                                                        FileSortField::Name => FileSortField::Size,
                                                        FileSortField::Size => {
                                                            FileSortField::Modified
                                                        }
                                                        FileSortField::Modified => {
                                                            FileSortField::Name
                                                        }
                                                    };
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        with_tooltip(
                                            icon_button(
                                                format!("rp-files-sort-dir-{tab_id}"),
                                                LucideIcon::ArrowUpDown,
                                                IconButtonSize::Compact,
                                                sort_desc,
                                                true,
                                                palette,
                                            ),
                                            "切换排序方向",
                                            palette,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.file_sort_desc = !tab.file_sort_desc;
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        button(
                                            format!("rp-files-hidden-{tab_id}"),
                                            "隐藏文件",
                                            None,
                                            if show_hidden {
                                                ButtonVariant::Standard
                                            } else {
                                                ButtonVariant::Quiet
                                            },
                                            ButtonSize::Small,
                                            palette,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                cx.stop_propagation();
                                                if let Some(tab) = this
                                                    .fm
                                                    .right_panel
                                                    .tabs
                                                    .iter_mut()
                                                    .find(|tab| tab.id == tab_id)
                                                {
                                                    tab.show_hidden = !tab.show_hidden;
                                                }
                                                cx.notify();
                                            }),
                                        ),
                                    ),
                            )
                            .when(search_dirty && has_dir, |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child(format!("{}/{}", entries.len(), total_entries)),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_4))
                            .when(has_dir, |el| {
                                el.child(
                                    button(
                                        "rp-files-copy",
                                        "复制路径",
                                        None,
                                        ButtonVariant::Quiet,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.copy_path_to_clipboard(path_for_copy.clone(), cx);
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        "rp-files-open-main",
                                        "主区打开",
                                        None,
                                        ButtonVariant::Quiet,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            let target = path_for_main.clone();
                                            this.fm.open_folder_tab(target.clone());
                                            this.fm.toast = Some(ToastNotice {
                                                message: format!("已在主工作区打开：{target}"),
                                                can_undo: false,
                                            });
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        "rp-files-open-term",
                                        "终端打开",
                                        None,
                                        ButtonVariant::Quiet,
                                        ButtonSize::Small,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.open_path_in_right_terminal(
                                                path_for_term.clone(),
                                                cx,
                                            );
                                        },
                                    )),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .id("rp-files-scroll")
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .p(px(S_8))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                        if !*hovered {
                            this.right_panel_glide.clear();
                            cx.notify();
                        }
                    }))
                    .when(truncated, |el| {
                        el.child(
                            div()
                                .mb(px(S_4))
                                .px(px(S_8))
                                .py(px(S_4))
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child("仅显示前 250 项；可用搜索筛选或进入子目录查看其余条目"),
                        )
                    })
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
                    .when(!has_dir && !has_error, |el| {
                        el.child(
                            div()
                                .p(px(S_16))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("当前会话未关联本地项目目录；可在主工作区打开目录后重试。"),
                        )
                    })
                    .when(entries_empty(&has_dir, &has_error, &entries), |el| {
                        el.child(
                            div()
                                .p(px(S_16))
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child(if query.is_empty() {
                                    "此目录为空".to_owned()
                                } else {
                                    format!("没有匹配“{}”的文件", query)
                                }),
                        )
                    })
                    .children(rows),
            )
            .into_any_element()
    }
}

fn crumbs_empty(browse_path: &Option<String>) -> bool {
    browse_path.as_deref().is_none_or(|p| p.trim().is_empty())
}

fn entries_empty(has_dir: &bool, has_error: &bool, entries: &[super::LocalDirEntry]) -> bool {
    *has_dir && !*has_error && entries.is_empty()
}

/// 右侧文件条目右键菜单：打开/预览、复制路径、在右侧终端打开、刷新。
pub fn render_right_panel_file_menu(
    path: &str,
    name: &str,
    is_dir: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let path_owned = path.to_owned();
    let path_copy = path.to_owned();
    let path_term = path.to_owned();
    let path_main = if is_dir {
        path.to_owned()
    } else {
        std::path::Path::new(path)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_owned())
    };
    let open_label = if is_dir {
        "打开目录"
    } else {
        "快速预览"
    };
    menu_surface(224.0, palette)
        .child(
            div()
                .px(px(S_8))
                .py(px(S_4))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .truncate()
                .child(name.to_owned()),
        )
        .child(
            menu_row(
                "rp-file-ctx-open",
                open_label,
                Some(if is_dir {
                    LucideIcon::Folder
                } else {
                    LucideIcon::FileText
                }),
                false,
                Some("Enter"),
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.open_right_panel_file_preview(path_owned.clone(), cx);
            })),
        )
        .child(
            menu_row(
                "rp-file-ctx-copy",
                "复制路径",
                Some(LucideIcon::Copy),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.copy_path_to_clipboard(path_copy.clone(), cx);
            })),
        )
        .child(
            menu_row(
                "rp-file-ctx-main",
                if is_dir {
                    "在主工作区打开目录"
                } else {
                    "在主工作区打开所在目录"
                },
                Some(LucideIcon::FolderInput),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                let target = path_main.clone();
                this.fm.open_folder_tab(target.clone());
                this.fm.toast = Some(ToastNotice {
                    message: format!("已在主工作区打开：{target}"),
                    can_undo: false,
                });
                cx.notify();
            })),
        )
        .child(
            menu_row(
                "rp-file-ctx-terminal",
                "在右侧终端打开",
                Some(LucideIcon::Terminal),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.open_path_in_right_terminal(path_term.clone(), cx);
            })),
        )
        .child(
            menu_row(
                "rp-file-ctx-refresh",
                "刷新",
                Some(LucideIcon::RefreshCw),
                false,
                None,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.overlay = None;
                this.fm.menu_anchor = None;
                this.fm.refresh_right_panel_files(None);
                cx.notify();
            })),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::path_crumbs;

    #[test]
    fn path_crumbs_build_cumulative_paths() {
        let sep = std::path::MAIN_SEPARATOR;
        let crumbs = path_crumbs(&format!("a{sep}b{sep}c"));
        assert_eq!(crumbs.len(), 3);
        assert_eq!(crumbs[0].0, "a");
        assert_eq!(crumbs[1].0, format!("a{sep}b"));
        assert_eq!(crumbs[2].0, format!("a{sep}b{sep}c"));
        assert_eq!(crumbs[2].1, "c");
    }

    #[test]
    fn path_crumbs_fallback_for_empty_path() {
        let crumbs = path_crumbs("");
        assert_eq!(crumbs.len(), 1);
        assert_eq!(crumbs[0].0, "");
    }
}
