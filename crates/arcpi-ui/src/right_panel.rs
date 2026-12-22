use gpui::{canvas, div, prelude::*, px, AnyElement, Context, MouseButton, SharedString, Window};

use crate::components::{
    blinking_caret, button, icon, icon_button, keycap, menu_surface, ButtonSize, ButtonVariant,
    IconButtonSize,
};
use crate::file_icons::render_file_icon_for_name;
use crate::fm_state::{
    format_file_size, FmOverlay, FmState, LocalDirEntry, RightPanelMode, ToastNotice,
};
use crate::fm_views::render_folder_icon;
use crate::icons::LucideIcon;
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::terminal_text::filter_terminal_output;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_12, R_8, R_PAPER, S_12,
    S_16, S_2, S_20, S_4, S_6, S_8,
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
    let terminal_active =
        fm.right_panel.open && fm.right_panel.active_mode() == RightPanelMode::Terminal;
    let files_active = fm.right_panel.open && fm.right_panel.active_mode() == RightPanelMode::Files;

    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_4))
        .child(
            icon_button(
                format!("{id_prefix}-top-terminal"),
                LucideIcon::Terminal,
                IconButtonSize::Medium,
                terminal_active,
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.fm.toggle_right_panel_mode(RightPanelMode::Terminal);
                this.fm.right_terminal_focused = this.fm.right_panel.open
                    && this.fm.right_panel.active_mode() == RightPanelMode::Terminal;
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
}

struct LauncherSpec {
    id: &'static str,
    glyph: LucideIcon,
    label: &'static str,
    hint: LauncherHint,
    target: Option<RightPanelMode>,
}

fn launcher_row(
    spec: LauncherSpec,
    compact: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let fg = palette.text();
    let icon_fg = palette.text_muted();

    let mut row = div()
        .id(spec.id)
        .w_full()
        .h(px(if compact { 30.0 } else { 36.0 }))
        .px(px(if compact { S_8 } else { S_12 }))
        .rounded(px(R_8))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .text_size(px(if compact { FS_13 } else { FS_14 }))
        .text_color(fg)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(if compact { S_8 } else { S_12 }))
                .child(icon(spec.glyph, if compact { 14.0 } else { 15.0 }, icon_fg))
                .child(spec.label),
        )
        .child(match spec.hint {
            LauncherHint::Shortcut(k) => keycap(k, palette).into_any_element(),
        });

    if let Some(mode) = spec.target {
        row = row
            .cursor_pointer()
            .hover(|s| s.bg(palette.wash()))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.set_right_panel_mode(mode);
                if matches!(this.fm.overlay, Some(FmOverlay::RightPanelNewTabMenu)) {
                    this.fm.overlay = None;
                    this.fm.menu_anchor = None;
                }
                if mode == RightPanelMode::Git {
                    this.spawn_git_probe_if_needed(cx);
                }
                if mode == RightPanelMode::Terminal {
                    this.fm.right_terminal_focused = true;
                }
                cx.notify();
            }));
    }

    row.into_any_element()
}

fn launcher_items_column(
    id_prefix: &'static str,
    compact: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let row = |suffix: &'static str,
               glyph: LucideIcon,
               label: &'static str,
               hint: LauncherHint,
               target: Option<RightPanelMode>,
               cx: &mut Context<ArcPiShell>| {
        let id = match (id_prefix, suffix) {
            ("menu", "term") => "rp-menu-term",
            ("menu", "web") => "rp-menu-web",
            ("menu", "mobile") => "rp-menu-mobile",
            ("menu", "files") => "rp-menu-files",
            ("menu", "git") => "rp-menu-git",
            ("menu", "board") => "rp-menu-board",
            ("menu", "artifacts") => "rp-menu-artifacts",
            ("menu", "sidechat") => "rp-menu-sidechat",
            ("menu", "requests") => "rp-menu-requests",
            ("menu", _) => "rp-menu-desktop",
            (_, "term") => "rp-open-term",
            (_, "web") => "rp-open-web",
            (_, "mobile") => "rp-open-mobile",
            (_, "files") => "rp-open-files",
            (_, "git") => "rp-open-git",
            (_, "board") => "rp-open-board",
            (_, "artifacts") => "rp-open-artifacts",
            (_, "sidechat") => "rp-open-sidechat",
            (_, "requests") => "rp-open-requests",
            _ => "rp-open-desktop",
        };
        launcher_row(
            LauncherSpec {
                id,
                glyph,
                label,
                hint,
                target,
            },
            compact,
            palette,
            cx,
        )
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_2))
        .child(row(
            "term",
            LucideIcon::Terminal,
            "终端",
            LauncherHint::Shortcut("T"),
            Some(RightPanelMode::Terminal),
            cx,
        ))
        .child(row(
            "web",
            LucideIcon::Globe,
            "网页",
            LauncherHint::Shortcut("P"),
            Some(RightPanelMode::Web),
            cx,
        ))
        .child(div().h(px(1.0)).mx(px(S_6)).my(px(S_4)).bg(palette.line()))
        .child(row(
            "files",
            LucideIcon::Folder,
            "文件",
            LauncherHint::Shortcut("F"),
            Some(RightPanelMode::Files),
            cx,
        ))
        .child(row(
            "git",
            LucideIcon::ArrowUpDown,
            "Git",
            LauncherHint::Shortcut("G"),
            Some(RightPanelMode::Git),
            cx,
        ))
}

/// 右侧拓展栏顶栏 `+` 按钮点击后弹出的新建标签下拉菜单。
pub fn render_new_tab_menu(palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    menu_surface(252.0, palette)
        .child(launcher_items_column("menu", true, palette, cx))
        .into_any_element()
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
                .child(launcher_items_column("open", false, palette, cx)),
        )
        .into_any_element()
}

fn tab_mode_icon(mode: RightPanelMode) -> LucideIcon {
    match mode {
        RightPanelMode::Launcher => LucideIcon::PanelRight,
        RightPanelMode::Files => LucideIcon::Folder,
        RightPanelMode::Apps => LucideIcon::LayoutGrid,
        RightPanelMode::Terminal => LucideIcon::Terminal,
        RightPanelMode::Web => LucideIcon::Globe,
        RightPanelMode::Git => LucideIcon::ArrowUpDown,
        RightPanelMode::Artifacts => LucideIcon::Star,
        RightPanelMode::SideChat => LucideIcon::MessageSquare,
        RightPanelMode::Requests => LucideIcon::ChartColumn,
    }
}

fn render_files_browser(
    fm: &FmState,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(tab) = fm.right_panel.active_tab() else {
        return div().into_any_element();
    };
    let tab_id = tab.id;
    let browse_label = tab
        .browse_path
        .clone()
        .unwrap_or_else(|| "未选择项目目录".to_owned());
    let has_dir = tab.browse_path.is_some();
    let raw_entries = tab.entries.clone();
    let error = tab.load_error.clone();
    let has_error = error.is_some();
    let query = tab.file_search.value.trim().to_lowercase();
    let entries: Vec<LocalDirEntry> = if query.is_empty() {
        raw_entries
    } else {
        raw_entries
            .into_iter()
            .filter(|entry| entry.name.to_lowercase().contains(&query))
            .collect()
    };
    let search_focused = tab.file_search_focused;
    tab.file_search.prepare_layout(13.0);
    let search_layout_paint = tab.file_search.layout_cell();
    let search_empty = tab.file_search.value.is_empty();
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
    let path_for_copy = browse_label.clone();
    let path_for_main = browse_label.clone();
    let path_for_term = browse_label.clone();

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
                        this.fm.toast = Some(ToastNotice {
                            message: "已刷新文件列表".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    })),
                ),
        )
        // 搜索框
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
                                    let mut info = search_layout_paint.get().unwrap_or_default();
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
                                        tab.file_search.set_caret_byte(byte, ev.modifiers.shift);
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
                                        this.open_path_in_right_terminal(path_for_term.clone(), cx);
                                    },
                                )),
                            )
                        }),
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
                .when(!has_dir && !has_error, |el| {
                    el.child(
                        div()
                            .p(px(S_16))
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child("当前会话未关联本地项目目录；可在主工作区打开目录后重试。"),
                    )
                })
                .when(entries.is_empty() && !has_error && has_dir, |el| {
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
                .children(entries.into_iter().enumerate().map(|(idx, item)| {
                    let is_dir = item.is_dir;
                    let next_path = item.path.clone();
                    let copy_path = item.path.clone();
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
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.copy_path_to_clipboard(copy_path.clone(), cx);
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

fn render_terminal_panel(
    fm: &FmState,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let Some(tab) = fm.right_panel.active_tab() else {
        return div().into_any_element();
    };
    let tab_id = tab.id;
    let output = tab.term_output.clone();
    let running = tab.term_running;
    let started = tab.term_started;
    let exit_code = tab.term_exit_code;
    let input_focused = fm.right_terminal_focused;
    let search_open = tab.term_search_open;
    let search_focused = tab.term_search_focused;
    let search_query = tab.term_search.value.clone();
    let workdir = tab.term_cwd.clone().or_else(|| fm.active_project_path());
    tab.term_input.prepare_layout(13.0);
    let layout_paint = tab.term_input.layout_cell();
    let input_empty = tab.term_input.value.is_empty();
    let inner: AnyElement = if input_empty {
        let mut row = div().flex().items_center().gap(px(1.0));
        if input_focused {
            row = row.child(blinking_caret(
                "rp-term-empty-caret",
                16.0,
                palette.signal(),
            ));
        }
        row.child(tab.term_input.placeholder.clone())
            .into_any_element()
    } else {
        render_field_text_content(
            &tab.term_input,
            palette,
            input_focused,
            "rp-term-caret",
            16.0,
            13.0,
            window,
        )
        .into_any_element()
    };
    let status_text: String = if running {
        "终端 · 运行中".to_owned()
    } else if started {
        "终端 · 已停止".to_owned()
    } else if let Some(code) = exit_code {
        format!("终端 · 已退出（{code}）")
    } else if !output.is_empty() {
        "终端 · 已退出".to_owned()
    } else {
        "终端 · 未启动".to_owned()
    };

    // 输出搜索栏（按需展开）
    tab.term_search.prepare_layout(13.0);
    let search_layout_paint = tab.term_search.layout_cell();
    let search_empty = tab.term_search.value.is_empty();
    let search_inner: AnyElement = if search_empty {
        let mut row = div().flex().items_center().gap(px(1.0));
        if search_focused {
            row = row.child(blinking_caret(
                "rp-term-search-empty-caret",
                15.0,
                palette.signal(),
            ));
        }
        row.child(tab.term_search.placeholder.clone())
            .into_any_element()
    } else {
        render_field_text_content(
            &tab.term_search,
            palette,
            search_focused,
            "rp-term-search-caret",
            15.0,
            13.0,
            window,
        )
        .into_any_element()
    };
    let show_search = search_open || !search_query.trim().is_empty();
    let display_output = if search_query.trim().is_empty() {
        output.clone()
    } else {
        filter_terminal_output(&output, &search_query)
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(40.0))
                .w_full()
                .flex_none()
                .px(px(S_8))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_4))
                .border_b_1()
                .border_color(palette.line())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(status_text),
                        )
                        .child(
                            div()
                                .mono_font()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(workdir.unwrap_or_else(|| "默认工作目录".to_owned())),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(2.0))
                        .child(
                            icon_button(
                                format!("rp-term-search-{tab_id}"),
                                LucideIcon::Search,
                                IconButtonSize::Compact,
                                search_focused,
                                true,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                                        tab.term_search_open = !tab.term_search_open;
                                        tab.term_search_focused = tab.term_search_open;
                                        if !tab.term_search_open {
                                            tab.term_search.clear();
                                        }
                                        if tab.term_search_open {
                                            this.fm.right_terminal_focused = false;
                                        }
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button(
                                format!("rp-term-copy-{tab_id}"),
                                "复制",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.copy_active_right_terminal_output(cx);
                            })),
                        )
                        .child(
                            icon_button(
                                format!("rp-term-restart-{tab_id}"),
                                LucideIcon::RefreshCw,
                                IconButtonSize::Compact,
                                false,
                                true,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.restart_active_right_terminal(cx);
                            })),
                        )
                        .child(
                            button(
                                format!("rp-term-clear-{tab_id}"),
                                "清空",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.clear_active_right_terminal(cx);
                            })),
                        )
                        .child(
                            button(
                                format!("rp-term-stop-{tab_id}"),
                                "停止",
                                None,
                                ButtonVariant::Quiet,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.stop_active_right_terminal(cx);
                            })),
                        ),
                ),
        )
        .when(show_search, |el| {
            el.child(
                div()
                    .flex_none()
                    .w_full()
                    .px(px(S_8))
                    .py(px(S_6))
                    .border_b_1()
                    .border_color(palette.line())
                    .child(
                        div()
                            .id(SharedString::from(format!("rp-term-search-box-{tab_id}")))
                            .role(gpui::Role::TextInput)
                            .aria_label("筛选终端输出")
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
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                    cx.stop_propagation();
                                    this.fm.right_terminal_focused = false;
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
                                        tab.term_search_open = true;
                                        tab.term_search_focused = true;
                                        let byte = tab
                                            .term_search
                                            .byte_at_point(
                                                window,
                                                f32::from(ev.position.x),
                                                f32::from(ev.position.y),
                                            )
                                            .unwrap_or(tab.term_search.value.len());
                                        if ev.click_count >= 3 {
                                            tab.term_search.select_all();
                                        } else if ev.click_count == 2 {
                                            tab.term_search.select_word_at_byte(byte);
                                        } else {
                                            tab.term_search
                                                .set_caret_byte(byte, ev.modifiers.shift);
                                        }
                                        tab.term_search.dragging = true;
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
                                        tab.term_search_focused = true;
                                    }
                                    this.fm.right_terminal_focused = false;
                                    this.fm.overlay = None;
                                    this.text_menu =
                                        Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                    cx.notify();
                                }),
                            ),
                    ),
            )
        })
        .child(
            div()
                .id(SharedString::from(format!("rp-term-output-{tab_id}")))
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .p(px(S_8))
                .mono_font()
                .text_size(px(FS_12))
                .line_height(px(18.0))
                .text_color(palette.text())
                .when(display_output.is_empty(), |el| {
                    el.child(
                        div()
                            .text_color(palette.text_subtle())
                            .child("输入命令后按 Enter 执行（工作目录取当前会话项目或上次 cd）"),
                    )
                })
                .when(!display_output.is_empty(), |el| {
                    el.child(display_output.clone())
                }),
        )
        .child(
            div()
                .flex_none()
                .w_full()
                .p(px(S_8))
                .border_t_1()
                .border_color(palette.line())
                .child(
                    div()
                        .id(SharedString::from(format!("rp-term-input-{tab_id}")))
                        .role(gpui::Role::TextInput)
                        .aria_label("终端输入框")
                        .relative()
                        .h(px(34.0))
                        .w_full()
                        .px(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(if input_focused {
                            palette.signal_line()
                        } else {
                            palette.line()
                        })
                        .flex()
                        .items_center()
                        .text_size(px(FS_13))
                        .text_color(if input_empty {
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
                                    let mut info = layout_paint.get().unwrap_or_default();
                                    info.left = l;
                                    info.top = t;
                                    info.width = w;
                                    info.height = h;
                                    layout_paint.set(Some(info));
                                },
                                |_bounds, (), _w, _cx| {},
                            )
                            .absolute()
                            .top_0()
                            .left_0()
                            .size_full(),
                        )
                        .child(inner)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                                cx.stop_propagation();
                                this.fm.right_terminal_focused = true;
                                this.fm.chat_reply_focused = false;
                                this.fm.new_chat.focused = false;
                                this.fm.search_focused = false;
                                this.fm.settings.search_focused = false;
                                this.fm.new_chat.project_search_focused = false;
                                this.fm.overlay = None;
                                this.text_menu = None;
                                if let Some(tab) = this
                                    .fm
                                    .right_panel
                                    .tabs
                                    .iter_mut()
                                    .find(|tab| tab.id == tab_id)
                                {
                                    tab.term_search_focused = false;
                                    let byte = tab
                                        .term_input
                                        .byte_at_point(
                                            window,
                                            f32::from(ev.position.x),
                                            f32::from(ev.position.y),
                                        )
                                        .unwrap_or(tab.term_input.value.len());
                                    if ev.click_count >= 3 {
                                        tab.term_input.select_all();
                                    } else if ev.click_count == 2 {
                                        tab.term_input.select_word_at_byte(byte);
                                    } else {
                                        tab.term_input.set_caret_byte(byte, ev.modifiers.shift);
                                    }
                                    tab.term_input.dragging = true;
                                }
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                                cx.stop_propagation();
                                this.fm.right_terminal_focused = true;
                                if let Some(tab) = this
                                    .fm
                                    .right_panel
                                    .tabs
                                    .iter_mut()
                                    .find(|tab| tab.id == tab_id)
                                {
                                    tab.term_search_focused = false;
                                }
                                this.fm.chat_reply_focused = false;
                                this.fm.new_chat.focused = false;
                                this.fm.overlay = None;
                                this.text_menu =
                                    Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                                cx.notify();
                            }),
                        ),
                ),
        )
        .into_any_element()
}

fn render_git_panel(fm: &FmState, palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    use arcpi_core::GitChangeEntry;
    let tab_key = fm.active_tab().chat_key().to_owned();
    let thread = fm.chat_threads.get(&tab_key);
    let probed = thread.is_some_and(|t| t.git_probed);
    let branch = thread.and_then(|t| t.git_branch.clone());
    let ahead = thread.map(|t| t.git_ahead).unwrap_or(0);
    let behind = thread.map(|t| t.git_behind).unwrap_or(0);
    let changes: Vec<GitChangeEntry> = thread.map(|t| t.git_changes.clone()).unwrap_or_default();
    let header = div()
        .w_full()
        .px(px(S_12))
        .py(px(S_8))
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
                .gap(px(S_8))
                .min_w_0()
                .child(icon(LucideIcon::ArrowUpDown, 15.0, palette.text_muted()))
                .child(
                    div()
                        .mono_font()
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .truncate()
                        .child(branch.clone().unwrap_or_else(|| "Git".to_owned())),
                ),
        )
        .child(
            icon_button(
                "rp-git-refresh",
                LucideIcon::RefreshCw,
                IconButtonSize::Compact,
                false,
                true,
                palette,
            )
            .on_click(cx.listener(|this, _, _, cx| {
                this.refresh_active_git_panel(cx);
            })),
        );

    let sync_badges = div()
        .flex()
        .items_center()
        .gap(px(S_6))
        .child(
            div()
                .px(px(S_6))
                .py(px(2.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!("↑{ahead}")),
        )
        .child(
            div()
                .px(px(S_6))
                .py(px(2.0))
                .rounded(px(R_8))
                .bg(palette.wash())
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(format!("↓{behind}")),
        );

    let body: AnyElement = if branch.is_none() {
        let (title, desc) = if probed {
            (
                "未检测到 Git 仓库",
                "当前项目不是 Git 仓库，或本机未安装 git CLI。",
            )
        } else {
            (
                "正在检测 Git 状态…",
                "首次打开时会异步读取当前分支与工作区变更。",
            )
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
            .child(icon(LucideIcon::ArrowUpDown, 24.0, palette.text_subtle()))
            .child(
                div()
                    .text_size(px(FS_15))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child(title),
            )
            .child(
                div()
                    .max_w(px(240.0))
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child(desc),
            )
            .into_any_element()
    } else {
        let rows: Vec<AnyElement> = if changes.is_empty() {
            vec![div()
                .p(px(S_16))
                .text_size(px(FS_13))
                .text_color(palette.text_subtle())
                .child("工作区干净，没有待处理的文件变更")
                .into_any_element()]
        } else {
            changes
                .iter()
                .enumerate()
                .map(|(idx, change)| {
                    let color = match change.status_label.as_str() {
                        "删除" | "冲突" => palette.danger,
                        "新增" => palette.diff_add_fg(),
                        "未跟踪" => palette.text_subtle(),
                        _ => palette.signal(),
                    };
                    div()
                        .id(SharedString::from(format!("rp-git-change-{idx}")))
                        .w_full()
                        .px(px(S_12))
                        .py(px(S_6))
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .rounded(px(R_8))
                        .hover(|s| s.bg(palette.wash()))
                        .child(
                            div()
                                .w(px(58.0))
                                .flex_none()
                                .text_size(px(FS_12))
                                .text_color(color)
                                .child(change.status_label.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .truncate()
                                .child(change.path.clone()),
                        )
                        .when(change.staged, |el| {
                            el.child(
                                div()
                                    .flex_none()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child("已暂存"),
                            )
                        })
                        .into_any_element()
                })
                .collect()
        };
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .px(px(S_12))
                    .py(px(S_8))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child(format!("工作区变更 · {} 项", changes.len())),
                    )
                    .child(sync_badges),
            )
            .child(
                div()
                    .id("rp-git-changes-scroll")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scroll()
                    .p(px(S_6))
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(rows),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(S_12))
                    .py(px(S_6))
                    .border_t_1()
                    .border_color(palette.line())
                    .text_size(px(FS_11))
                    .text_color(palette.text_subtle())
                    .child("只读状态视图 · 暂存/提交请在终端或外部 Git 工具中操作"),
            )
            .into_any_element()
    };

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .flex()
        .flex_col()
        .child(header)
        .child(body)
        .into_any_element()
}

fn render_web_panel(fm: &FmState, palette: &FmPalette, cx: &mut Context<ArcPiShell>) -> AnyElement {
    let enabled = fm.settings.browser_open_external;
    let links = [
        ("本地开发服务 :3000", "http://localhost:3000"),
        ("本地开发服务 :5173", "http://localhost:5173"),
        ("本地开发服务 :8080", "http://localhost:8080"),
        ("本地开发服务 :1420", "http://localhost:1420"),
        ("项目仓库 GitHub", "https://github.com"),
    ];
    let rows: Vec<AnyElement> = links
        .into_iter()
        .enumerate()
        .map(|(idx, (label, url))| {
            div()
                .id(SharedString::from(format!("rp-web-link-{idx}")))
                .w_full()
                .px(px(S_12))
                .py(px(S_12))
                .rounded(px(R_8))
                .border_1()
                .border_color(palette.line())
                .bg(palette.card())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .when(enabled, |el| {
                    el.cursor_pointer().hover(|s| s.bg(palette.wash()))
                })
                .when(!enabled, |el| el.opacity(0.55))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_external_url(url, cx);
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .min_w_0()
                        .child(icon(LucideIcon::Globe, 15.0, palette.text_muted()))
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text())
                                .truncate()
                                .child(label),
                        ),
                )
                .child(
                    div()
                        .mono_font()
                        .flex_none()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(url.replace("http://", "").replace("https://", "")),
                )
                .into_any_element()
        })
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("使用系统默认浏览器打开链接（仅允许 http/https）"),
        )
        .when(!enabled, |el| {
            el.child(
                div()
                    .p(px(S_12))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .text_size(px(FS_12))
                    .text_color(palette.text_muted())
                    .child("已在设置 → 浏览器中关闭“使用系统默认浏览器打开链接”。"),
            )
        })
        .child(
            div()
                .id("rp-web-links-scroll")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .children(rows),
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
            let tab_key = fm.active_tab().chat_key().to_owned();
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

/// 聊天右侧拓展面板（多标签页切换/关闭/新建 + 弹簧动画宽度裁剪）。
pub fn render_right_panel(
    fm: &FmState,
    current_w: f32,
    fixed_inner_w: Option<f32>,
    window: &Window,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> impl IntoElement {
    let mode = fm.right_panel.active_mode();
    let active_idx = fm.right_panel.active_tab_idx;
    let tabs_meta: Vec<(u64, RightPanelMode, String, bool)> = fm
        .right_panel
        .tabs
        .iter()
        .map(|t| {
            (
                t.id,
                t.mode,
                t.title(),
                t.mode == RightPanelMode::Terminal && t.term_running,
            )
        })
        .collect();
    let body = match mode {
        RightPanelMode::Launcher => render_launcher(palette, cx),
        RightPanelMode::Files => render_files_browser(fm, window, palette, cx),
        RightPanelMode::Terminal => render_terminal_panel(fm, window, palette, cx),
        RightPanelMode::Git => render_git_panel(fm, palette, cx),
        RightPanelMode::Web => render_web_panel(fm, palette, cx),
        other => render_placeholder(fm, other, palette),
    };

    let inner = div().h_full().flex().flex_col();
    let inner = match fixed_inner_w {
        Some(w) => inner.w(px(w)),
        None => inner.w_full(),
    };
    let hover_bg = palette.wash();
    let close_hover_bg = palette.wash_strong();
    let text_hi = palette.text();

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
                // 顶栏（左 `+` · 中间可滚动多标签条 · 右收起按钮）
                .child(
                    div()
                        .h(px(44.0))
                        .w_full()
                        .px(px(S_8))
                        .border_b_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            icon_button(
                                "rp-new-launcher",
                                LucideIcon::Plus,
                                IconButtonSize::Medium,
                                matches!(fm.overlay, Some(FmOverlay::RightPanelNewTabMenu)),
                                true,
                                palette,
                            )
                            .on_click(cx.listener(
                                |this, ev: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if matches!(
                                        this.fm.overlay,
                                        Some(FmOverlay::RightPanelNewTabMenu)
                                    ) {
                                        this.fm.overlay = None;
                                        this.fm.menu_anchor = None;
                                    } else {
                                        let pos = ev.position();
                                        this.fm.menu_anchor =
                                            Some((f32::from(pos.x), f32::from(pos.y)));
                                        this.fm.overlay = Some(FmOverlay::RightPanelNewTabMenu);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            div()
                                .id("rp-tabs-scroll")
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .overflow_x_scroll()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .children(tabs_meta.into_iter().enumerate().map(
                                    |(idx, (tab_id, tab_mode, title, running))| {
                                        let is_active = idx == active_idx;
                                        let grp: SharedString =
                                            format!("rp-tab-grp-{tab_id}").into();
                                        let icon_color = if is_active {
                                            palette.text()
                                        } else {
                                            palette.text_subtle()
                                        };
                                        div()
                                            .id(SharedString::from(format!("rp-tab-{tab_id}")))
                                            .group(grp.clone())
                                            .h(px(28.0))
                                            .max_w(px(136.0))
                                            .flex_none()
                                            .pl(px(S_8))
                                            .pr(px(S_4))
                                            .rounded(px(R_8))
                                            .bg(if is_active {
                                                palette.wash_strong()
                                            } else {
                                                palette.clear().into()
                                            })
                                            .text_size(px(FS_12))
                                            .font_weight(if is_active {
                                                FW_STRONG
                                            } else {
                                                gpui::FontWeight::NORMAL
                                            })
                                            .text_color(if is_active {
                                                palette.text()
                                            } else {
                                                palette.text_muted()
                                            })
                                            .flex()
                                            .items_center()
                                            .gap(px(S_6))
                                            .cursor_pointer()
                                            .when(!is_active, |el| {
                                                el.hover(move |s| {
                                                    s.bg(hover_bg).text_color(text_hi)
                                                })
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm.select_right_panel_tab(idx);
                                                let now_mode = this.fm.right_panel.active_mode();
                                                this.fm.right_terminal_focused =
                                                    now_mode == RightPanelMode::Terminal;
                                                if now_mode == RightPanelMode::Git {
                                                    this.spawn_git_probe_if_needed(cx);
                                                }
                                                cx.notify();
                                            }))
                                            .child(icon(tab_mode_icon(tab_mode), 13.0, icon_color))
                                            .when(running, |el| {
                                                el.child(
                                                    div()
                                                        .size(px(6.0))
                                                        .rounded_full()
                                                        .flex_none()
                                                        .bg(palette.signal()),
                                                )
                                            })
                                            .child(div().min_w_0().truncate().child(title))
                                            .child(
                                                div()
                                                    .id(SharedString::from(format!(
                                                        "rp-tab-close-{tab_id}"
                                                    )))
                                                    .size(px(16.0))
                                                    .flex_none()
                                                    .rounded(px(4.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .when(!is_active, |el| {
                                                        el.invisible()
                                                            .group_hover(grp, |s| s.visible())
                                                    })
                                                    .hover(move |s| s.bg(close_hover_bg))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.stop_propagation();
                                                        if let Some(tab) =
                                                            this.fm.right_panel.tabs.get(idx)
                                                        {
                                                            if tab.mode == RightPanelMode::Terminal
                                                            {
                                                                let was_running = tab.term_running;
                                                                let tab_id = tab.id;
                                                                this.stop_right_terminal_tab(tab_id);
                                                                if was_running {
                                                                    this.fm.toast = Some(ToastNotice {
                                                                        message: "已停止运行中的终端并关闭标签".to_owned(),
                                                                        can_undo: false,
                                                                    });
                                                                }
                                                            }
                                                        }
                                                        this.fm.close_right_panel_tab(idx);
                                                        if !this.fm.right_panel.open {
                                                            this.right_panel_drag = None;
                                                        }
                                                        cx.notify();
                                                    }))
                                                    .child(icon(
                                                        LucideIcon::X,
                                                        11.0,
                                                        palette.text_subtle(),
                                                    )),
                                            )
                                    },
                                )),
                        )
                        .child(
                            div().flex_none().flex().items_center().child(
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
                                        if matches!(
                                            this.fm.overlay,
                                            Some(FmOverlay::RightPanelNewTabMenu)
                                        ) {
                                            this.fm.overlay = None;
                                            this.fm.menu_anchor = None;
                                        }
                                        let running_count = this
                                            .fm
                                            .right_panel
                                            .tabs
                                            .iter()
                                            .filter(|tab| {
                                                tab.mode == RightPanelMode::Terminal
                                                    && tab.term_running
                                            })
                                            .count();
                                        this.stop_all_right_terminals();
                                        this.fm.close_right_panel();
                                        if running_count > 0 {
                                            this.fm.toast = Some(ToastNotice {
                                                message: format!(
                                                    "已停止 {running_count} 个运行中的终端并收起面板"
                                                ),
                                                can_undo: false,
                                            });
                                        }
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
