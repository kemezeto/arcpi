use arcpi_core::{AppCore, ThemeMode};
use gpui::{
    actions, div, prelude::*, px, rgb, rgba, Context, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, MouseButton, Rgba, SharedString, Window, WindowControlArea,
};
use gpui_icons::LucideIcon;

use crate::fm_state::{
    AuxiliaryPanel, FmOverlay, FmState, MockEntry, SidebarSectionConfig, SidebarSectionId, SortDir,
    SortField, ViewMode,
};
use crate::fm_views::{
    icon, render_alt_view, render_chip_button, render_details_view, render_entry_icon,
    render_icon_chip, render_operations_panel, render_preview_panel, render_primary_pill,
};
use crate::input::TextFieldState;
use crate::runtime::SessionRuntime;
use crate::theme::FmPalette;

actions!(
    arcpi_fm,
    [
        FocusSearch,
        ToggleHidden,
        ToggleSidebar,
        NewTab,
        CloseTab,
        UndoActionCmd,
        QuickPreviewCmd,
        DeleteSelectedCmd,
        CloseOverlay,
    ]
);

pub fn default_key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-h", ToggleHidden, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-t", NewTab, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-z", UndoActionCmd, None),
        KeyBinding::new("space", QuickPreviewCmd, None),
        KeyBinding::new("delete", DeleteSelectedCmd, None),
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

/// 1:1 复刻参考图的文件管理式工作台外壳（全套 Lucide SVG 矢量图标 + 纯 UI Mock 数据壳）。
pub struct ArcPiShell {
    core: AppCore,
    _runtime: Box<dyn SessionRuntime>,
    focus_handle: FocusHandle,
    theme: ThemeMode,
    fm: FmState,
}

impl Focusable for ArcPiShell {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ArcPiShell {
    pub fn new(
        core: AppCore,
        runtime: Box<dyn SessionRuntime>,
        focus_handle: FocusHandle,
        _cx: &mut Context<Self>,
    ) -> Self {
        let theme = core.get_theme().unwrap_or(ThemeMode::Dark);
        Self {
            core,
            _runtime: runtime,
            focus_handle,
            theme,
            fm: FmState::new(),
        }
    }

    fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        let next = match self.theme {
            ThemeMode::Dark => ThemeMode::Light,
            ThemeMode::Light => ThemeMode::Dark,
        };
        let _ = self.core.set_theme(next);
        self.theme = next;
        cx.notify();
    }

    fn toggle_sort(&mut self, field: SortField, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        let prefs = self.fm.prefs_mut(&path);
        if prefs.sort_field == field {
            prefs.sort_dir = match prefs.sort_dir {
                SortDir::Asc => SortDir::Desc,
                SortDir::Desc => SortDir::Asc,
            };
        } else {
            prefs.sort_field = field;
            prefs.sort_dir = SortDir::Asc;
        }
        cx.notify();
    }

    fn set_view(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        self.fm.prefs_mut(&path).view = mode;
        cx.notify();
    }

    fn toggle_aux_panel(&mut self, target: AuxiliaryPanel, cx: &mut Context<Self>) {
        self.fm.aux_panel = if self.fm.aux_panel == target {
            AuxiliaryPanel::None
        } else {
            target
        };
        cx.notify();
    }

    fn open_entry(&mut self, entry: MockEntry, cx: &mut Context<Self>) {
        if entry.is_dir {
            self.fm.navigate_current(entry.full_path());
        } else {
            self.fm.overlay = Some(FmOverlay::QuickPreview { entry });
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        if let Some(FmOverlay::NewFolderModal { mut input }) = self.fm.overlay.take() {
            if key == "enter" {
                let name = input.value;
                self.fm.create_mock_folder(Some(name));
                cx.notify();
                return;
            }
            input.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
            self.fm.overlay = Some(FmOverlay::NewFolderModal { input });
            cx.notify();
            return;
        }

        if self.fm.search_focused {
            if key == "enter" {
                self.fm.search_focused = false;
            } else {
                self.fm.search_query.apply_keystroke(
                    key,
                    ev.keystroke.key_char.as_deref(),
                    ctrl,
                    alt,
                );
            }
            cx.notify();
        }
    }

    /// 顶部全局操作栏（38px，深炭黑 #141414）：品牌 + 导航 + 居中搜索框 + 历史/窗口控制。
    fn render_titlebar(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.fm.active_tab();
        let can_back = tab.can_back();
        let can_fwd = tab.can_forward();
        let cur_path = self.fm.current_path();
        let search_placeholder = format!("搜索\"{cur_path}\" (Ctrl+F)");

        div()
            .h(px(38.0))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(12.0))
            .bg(palette.shell_bg)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        div()
                            .w(px(24.0))
                            .h(px(24.0))
                            .mr(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(LucideIcon::FolderOpen, 17.0, palette.brand)),
                    )
                    .child(self.nav_icon_btn(
                        "nav-back",
                        LucideIcon::ArrowLeft,
                        can_back,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_back();
                            cx.notify();
                        }),
                    ))
                    .child(self.nav_icon_btn(
                        "nav-fwd",
                        LucideIcon::ArrowRight,
                        can_fwd,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_forward();
                            cx.notify();
                        }),
                    ))
                    .child(self.nav_icon_btn(
                        "nav-refresh",
                        LucideIcon::RotateCw,
                        true,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.toast = Some(crate::fm_state::ToastNotice {
                                message: "已刷新当前视图".to_owned(),
                                can_undo: false,
                            });
                            cx.notify();
                        }),
                    ))
                    .child(self.nav_icon_btn(
                        "nav-new-folder-top",
                        LucideIcon::Pencil,
                        true,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.overlay = Some(FmOverlay::NewFolderModal {
                                input: TextFieldState::new("输入新文件夹名称…"),
                            });
                            cx.notify();
                        }),
                    ))
                    .child(div().ml(px(14.0)).child(self.nav_icon_btn(
                        "nav-sidebar-toggle",
                        LucideIcon::PanelLeft,
                        true,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                            cx.notify();
                        }),
                    ))),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .id("global-search-bar")
                    .w(px(460.0))
                    .h(px(28.0))
                    .px(px(12.0))
                    .rounded(px(6.0))
                    .bg(palette.control_bg)
                    .border_1()
                    .border_color(if self.fm.search_focused {
                        palette.accent
                    } else {
                        palette.border
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(8.0))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_focused = true;
                        this.fm.overlay = None;
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.0))
                            .overflow_hidden()
                            .child(icon(LucideIcon::Search, 13.0, palette.text_muted))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(if self.fm.search_query.value.is_empty() {
                                        palette.text_muted
                                    } else {
                                        palette.text_primary
                                    })
                                    .child(if self.fm.search_query.value.is_empty() {
                                        search_placeholder
                                    } else if self.fm.search_focused {
                                        format!("{}|", self.fm.search_query.value)
                                    } else {
                                        self.fm.search_query.value.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("search-opts-btn")
                            .p(px(2.0))
                            .flex()
                            .items_center()
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.fm.overlay = match this.fm.overlay {
                                    Some(FmOverlay::SearchOptions) => None,
                                    _ => Some(FmOverlay::SearchOptions),
                                };
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::ChevronDown, 13.0, palette.text_muted)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .h_full()
                    .child(
                        div()
                            .id("ops-toggle-top")
                            .w(px(34.0))
                            .h(px(28.0))
                            .mr(px(4.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(if self.fm.aux_panel == AuxiliaryPanel::Operations {
                                palette.active_bg
                            } else {
                                palette.shell_bg
                            })
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toggle_aux_panel(AuxiliaryPanel::Operations, cx);
                            }))
                            .child(icon(
                                LucideIcon::Clock,
                                14.0,
                                if self.fm.aux_panel == AuxiliaryPanel::Operations {
                                    palette.text_primary
                                } else {
                                    palette.text_secondary
                                },
                            )),
                    )
                    .child(
                        div()
                            .id("win-min")
                            .w(px(42.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.hover_bg))
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _| window.minimize_window())
                            .child(icon(LucideIcon::Minus, 13.0, palette.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(42.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.hover_bg))
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window())
                            .child(icon(LucideIcon::Square, 11.0, palette.text_secondary)),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(44.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.danger).text_color(rgb(0xffffff)))
                            .window_control_area(WindowControlArea::Close)
                            .on_click(|_, window, _| window.remove_window())
                            .child(icon(LucideIcon::X, 14.0, palette.text_secondary)),
                    ),
            )
    }

    fn nav_icon_btn(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        enabled: bool,
        palette: FmPalette,
        on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    ) -> impl IntoElement {
        let fg = if enabled {
            palette.text_secondary
        } else {
            palette.text_muted
        };
        div()
            .id(id)
            .w(px(26.0))
            .h(px(26.0))
            .rounded(px(5.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(palette.hover_bg))
            .on_click(on_click)
            .child(icon(glyph, 14.0, fg))
    }

    /// 左侧导航栏（208px，可折叠，支持配置显隐与重排区块）。
    fn render_sidebar(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let sections: Vec<SidebarSectionConfig> = self
            .fm
            .sidebar_sections
            .iter()
            .filter(|s| s.visible)
            .cloned()
            .collect();

        div()
            .w(px(208.0))
            .h_full()
            .flex()
            .flex_col()
            .justify_between()
            .px(px(8.0))
            .pt(px(6.0))
            .pb(px(10.0))
            .bg(palette.shell_bg)
            .child(
                div().flex().flex_col().gap(px(4.0)).children(
                    sections
                        .iter()
                        .enumerate()
                        .map(|(i, sec)| self.render_sidebar_section(i, sec, palette, cx)),
                ),
            )
            .child(
                div()
                    .id("sidebar-settings-btn")
                    .h(px(30.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .text_xs()
                    .text_color(palette.text_secondary)
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.hover_bg).text_color(palette.text_primary))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.overlay = Some(FmOverlay::SettingsModal);
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::Settings, 14.0, palette.text_secondary))
                    .child("设置"),
            )
    }

    fn render_sidebar_section(
        &self,
        _idx: usize,
        sec: &SidebarSectionConfig,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur = self.fm.current_path();
        match sec.id {
            SidebarSectionId::Home => div()
                .id("sec-home")
                .h(px(32.0))
                .px(px(10.0))
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap(px(8.0))
                .bg(if cur == "主页" {
                    palette.active_bg
                } else {
                    palette.shell_bg
                })
                .text_xs()
                .text_color(palette.text_primary)
                .cursor_pointer()
                .hover(|s| s.bg(palette.hover_bg))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.navigate_current("主页");
                    cx.notify();
                }))
                .child(icon(LucideIcon::House, 15.0, palette.brand))
                .child("主页")
                .into_any_element(),
            SidebarSectionId::Favorites => div()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .pt(px(8.0))
                .mt(px(4.0))
                .border_t_1()
                .border_color(palette.border)
                .child(
                    div()
                        .id("sec-fav-hdr")
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .text_xs()
                        .text_color(palette.text_primary)
                        .cursor_pointer()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(s) = this
                                .fm
                                .sidebar_sections
                                .iter_mut()
                                .find(|x| x.id == SidebarSectionId::Favorites)
                            {
                                s.expanded = !s.expanded;
                            }
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::Pin, 14.0, palette.text_secondary))
                        .child("收藏夹"),
                )
                .when(sec.expanded, |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.0))
                            .px(px(4.0))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(self.fav_tile(
                                        "fav-desktop",
                                        "桌面",
                                        LucideIcon::Monitor,
                                        palette.fav_desktop,
                                        palette,
                                        cx,
                                    ))
                                    .child(self.fav_tile(
                                        "fav-downloads",
                                        "下载",
                                        LucideIcon::CircleArrowDown,
                                        palette.fav_downloads,
                                        palette,
                                        cx,
                                    ))
                                    .child(self.fav_tile(
                                        "fav-docs",
                                        "文档",
                                        LucideIcon::FileText,
                                        palette.fav_docs,
                                        palette,
                                        cx,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .child(self.fav_tile(
                                        "fav-pictures",
                                        "图片",
                                        LucideIcon::Image,
                                        palette.fav_pictures,
                                        palette,
                                        cx,
                                    ))
                                    .child(self.fav_tile(
                                        "fav-music",
                                        "音乐",
                                        LucideIcon::Headphones,
                                        palette.fav_music,
                                        palette,
                                        cx,
                                    ))
                                    .child(self.fav_tile(
                                        "fav-videos",
                                        "视频",
                                        LucideIcon::SquarePlay,
                                        palette.fav_videos,
                                        palette,
                                        cx,
                                    )),
                            ),
                    )
                })
                .into_any_element(),
            SidebarSectionId::RecycleBin => self
                .sidebar_link(
                    "sec-recycle",
                    LucideIcon::Trash,
                    "回收站",
                    "回收站",
                    false,
                    palette,
                    cx,
                )
                .into_any_element(),
            SidebarSectionId::Shelf => self
                .sidebar_link(
                    "sec-shelf",
                    LucideIcon::Inbox,
                    "暂存架",
                    "暂存架",
                    true,
                    palette,
                    cx,
                )
                .into_any_element(),
            SidebarSectionId::ThisPc => div()
                .mt(px(4.0))
                .pt(px(6.0))
                .border_t_1()
                .border_color(palette.border)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(self.sidebar_link(
                    "sec-pc",
                    LucideIcon::Laptop,
                    "此电脑",
                    "此电脑",
                    true,
                    palette,
                    cx,
                ))
                .when(sec.expanded, |el| {
                    el.child(self.sidebar_link(
                        "sec-disk-d",
                        LucideIcon::HardDrive,
                        "数据盘 (D:)",
                        "D:\\",
                        false,
                        palette,
                        cx,
                    ))
                })
                .into_any_element(),
            SidebarSectionId::Network => div()
                .flex()
                .items_center()
                .justify_between()
                .pr(px(4.0))
                .child(div().flex_1().child(self.sidebar_link(
                    "sec-net",
                    LucideIcon::Globe,
                    "网络",
                    "网络",
                    false,
                    palette,
                    cx,
                )))
                .child(
                    div()
                        .id("sidebar-add-btn")
                        .w(px(22.0))
                        .h(px(22.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.hover_bg))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = Some(FmOverlay::SettingsModal);
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::Plus, 13.0, palette.text_muted)),
                )
                .into_any_element(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn fav_tile(
        &self,
        id: &'static str,
        label: &'static str,
        glyph: LucideIcon,
        icon_color: Rgba,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.fm.current_path() == label;
        div()
            .id(id)
            .w(px(58.0))
            .py(px(8.0))
            .rounded(px(6.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(5.0))
            .bg(if is_active {
                palette.active_bg
            } else {
                palette.shell_bg
            })
            .cursor_pointer()
            .hover(|s| s.bg(palette.hover_bg))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.navigate_current(label);
                cx.notify();
            }))
            .child(icon(glyph, 19.0, icon_color))
            .child(
                div()
                    .text_xs()
                    .text_color(palette.text_secondary)
                    .child(label),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn sidebar_link(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        label: &'static str,
        target: &'static str,
        has_chevron: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.fm.current_path() == target;
        div()
            .id(id)
            .h(px(30.0))
            .px(px(10.0))
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .bg(if is_active {
                palette.active_bg
            } else {
                palette.shell_bg
            })
            .text_xs()
            .text_color(if is_active {
                palette.text_primary
            } else {
                palette.text_secondary
            })
            .cursor_pointer()
            .hover(|s| s.bg(palette.hover_bg).text_color(palette.text_primary))
            .on_click(cx.listener(move |this, _, _, cx| {
                if target == "此电脑" {
                    if let Some(s) = this
                        .fm
                        .sidebar_sections
                        .iter_mut()
                        .find(|x| x.id == SidebarSectionId::ThisPc)
                    {
                        s.expanded = !s.expanded;
                    }
                }
                this.fm.navigate_current(target);
                cx.notify();
            }))
            .child(icon(glyph, 14.0, palette.text_secondary))
            .child(label)
            .when(has_chevron, |el| {
                el.child(icon(LucideIcon::ChevronRight, 12.0, palette.text_muted))
            })
    }

    /// 右侧圆角主工作区（#1d1d1d）。
    fn render_workspace(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let prefs = self.fm.prefs_for(&cur_path);
        let hidden_count = self.fm.hidden_count_for(&cur_path);
        let entries_primary = self.fm.visible_entries_for(&self.fm.active_tab().path);

        div()
            .flex_1()
            .h_full()
            .rounded_tl(px(10.0))
            .border_t_1()
            .border_l_1()
            .border_color(palette.border)
            .bg(palette.canvas_bg)
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(self.render_tab_strip(palette, cx))
            .child(self.render_toolbar(&cur_path, &prefs, palette, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_pane_canvas(
                        "primary",
                        &self.fm.active_tab().path,
                        &entries_primary,
                        self.fm.active_tab().selected.as_deref(),
                        !self.fm.focused_secondary,
                        false,
                        palette,
                        cx,
                    ))
                    .when(self.fm.dual_pane_enabled, |el| {
                        let sec_entries = self.fm.visible_entries_for(&self.fm.secondary_path);
                        el.child(div().w(px(1.0)).h_full().bg(palette.border))
                            .child(self.render_pane_canvas(
                                "secondary",
                                &self.fm.secondary_path,
                                &sec_entries,
                                self.fm.secondary_selected.as_deref(),
                                self.fm.focused_secondary,
                                true,
                                palette,
                                cx,
                            ))
                    })
                    .when(self.fm.aux_panel == AuxiliaryPanel::Preview, |el| {
                        let sel = self.fm.selected_entry();
                        el.child(render_preview_panel(sel.as_ref(), &palette))
                    })
                    .when(self.fm.aux_panel == AuxiliaryPanel::Operations, |el| {
                        el.child(render_operations_panel(&self.fm, &palette))
                    }),
            )
            .child(self.render_status_bar(entries_primary.len(), hidden_count, palette, cx))
    }

    fn render_tab_strip(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(36.0))
            .w_full()
            .px(px(10.0))
            .flex()
            .items_center()
            .justify_between()
            .bg(palette.shell_bg)
            .border_b_1()
            .border_color(palette.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .children(self.fm.tabs.iter().enumerate().map(|(idx, tab)| {
                        let is_active = idx == self.fm.active_tab_idx;
                        let title = tab.display_title();
                        let show_close = self.fm.tabs.len() > 1 || is_active;
                        div()
                            .id(SharedString::from(format!("tab-{}", tab.id)))
                            .h(px(28.0))
                            .min_w(px(140.0))
                            .px(px(10.0))
                            .rounded(px(6.0))
                            .bg(if is_active {
                                palette.canvas_bg
                            } else {
                                palette.shell_bg
                            })
                            .border_1()
                            .border_color(if is_active {
                                palette.border
                            } else {
                                palette.shell_bg
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(8.0))
                            .cursor_pointer()
                            .hover(|s| {
                                if !is_active {
                                    s.bg(palette.hover_bg)
                                } else {
                                    s
                                }
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.active_tab_idx = idx;
                                this.fm.focused_secondary = false;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.0))
                                    .child(icon(
                                        LucideIcon::HardDrive,
                                        13.0,
                                        palette.text_secondary,
                                    ))
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(if is_active {
                                                palette.text_primary
                                            } else {
                                                palette.text_secondary
                                            })
                                            .child(title),
                                    ),
                            )
                            .when(show_close, |el| {
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("tab-close-{}", tab.id)))
                                        .p(px(2.0))
                                        .rounded(px(3.0))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(palette.hover_bg))
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.close_tab(idx);
                                            cx.notify();
                                        }))
                                        .child(icon(LucideIcon::X, 12.0, palette.text_muted)),
                                )
                            })
                    }))
                    .child(
                        div()
                            .id("new-tab-btn")
                            .w(px(26.0))
                            .h(px(26.0))
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.hover_bg))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.open_new_tab("主页");
                                cx.notify();
                            }))
                            .child(icon(LucideIcon::Plus, 14.0, palette.text_secondary)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        render_icon_chip(
                            "tab-dual-pane",
                            LucideIcon::Columns2,
                            None,
                            self.fm.dual_pane_enabled,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.dual_pane_enabled = !this.fm.dual_pane_enabled;
                            if !this.fm.dual_pane_enabled {
                                this.fm.focused_secondary = false;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        render_icon_chip(
                            "tab-preview-toggle",
                            LucideIcon::PanelRight,
                            None,
                            self.fm.aux_panel == AuxiliaryPanel::Preview,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                        })),
                    ),
            )
    }

    fn render_toolbar(
        &self,
        cur_path: &str,
        prefs: &crate::fm_state::FolderPrefs,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let crumb = cur_path.trim_end_matches('\\');
        let segments: Vec<String> = crumb
            .split('\\')
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();

        div()
            .h(px(40.0))
            .w_full()
            .px(px(12.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(10.0))
            .bg(palette.canvas_bg)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(self.nav_icon_btn(
                        "path-up",
                        LucideIcon::ArrowUp,
                        true,
                        palette,
                        cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_up();
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .h(px(28.0))
                            .px(px(10.0))
                            .rounded(px(6.0))
                            .bg(palette.control_bg)
                            .border_1()
                            .border_color(palette.border)
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_xs()
                                    .text_color(palette.text_primary)
                                    .child(icon(LucideIcon::ChevronRight, 12.0, palette.text_muted))
                                    .children(segments.iter().enumerate().map(|(i, seg)| {
                                        let target = if i == 0 && seg.ends_with(':') {
                                            format!("{seg}\\")
                                        } else {
                                            segments[..=i].join("\\")
                                        };
                                        div()
                                            .id(SharedString::from(format!("crumb-{i}")))
                                            .flex()
                                            .items_center()
                                            .gap(px(4.0))
                                            .px(px(4.0))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .hover(|s| s.bg(palette.hover_bg))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm.navigate_current(target.clone());
                                                cx.notify();
                                            }))
                                            .child(seg.clone())
                                            .child(icon(
                                                LucideIcon::ChevronRight,
                                                12.0,
                                                palette.text_muted,
                                            ))
                                    })),
                            )
                            .child(icon(LucideIcon::ChevronDown, 13.0, palette.text_muted)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(
                        render_icon_chip(
                            "act-paste",
                            LucideIcon::ClipboardPaste,
                            Some("粘贴"),
                            false,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.record_paste_mock();
                            cx.notify();
                        })),
                    )
                    .child(
                        render_icon_chip(
                            "act-new-folder",
                            LucideIcon::FolderPlus,
                            Some("新建文件夹"),
                            false,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.create_mock_folder(None);
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(palette.border))
                    .child(
                        render_icon_chip(
                            "act-sort",
                            LucideIcon::ArrowUpDown,
                            None,
                            matches!(self.fm.overlay, Some(FmOverlay::SortMenu)),
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::SortMenu) => None,
                                _ => Some(FmOverlay::SortMenu),
                            };
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(palette.border))
                    .child(self.view_btn(
                        "vw-details",
                        LucideIcon::List,
                        ViewMode::Details,
                        prefs.view,
                        palette,
                        cx,
                    ))
                    .child(self.view_btn(
                        "vw-compact",
                        LucideIcon::TextAlignJustify,
                        ViewMode::Compact,
                        prefs.view,
                        palette,
                        cx,
                    ))
                    .child(self.view_btn(
                        "vw-grid",
                        LucideIcon::LayoutGrid,
                        ViewMode::Grid,
                        prefs.view,
                        palette,
                        cx,
                    ))
                    .child(self.view_btn(
                        "vw-columns",
                        LucideIcon::Columns3,
                        ViewMode::Columns,
                        prefs.view,
                        palette,
                        cx,
                    ))
                    .child(self.view_btn(
                        "vw-tiles",
                        LucideIcon::LayoutList,
                        ViewMode::Tiles,
                        prefs.view,
                        palette,
                        cx,
                    ))
                    .child(
                        render_icon_chip(
                            "vw-more",
                            LucideIcon::ChevronDown,
                            None,
                            matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::ViewMenu) => None,
                                _ => Some(FmOverlay::ViewMenu),
                            };
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(4.0)).bg(palette.border))
                    .child(
                        render_icon_chip(
                            "tb-preview",
                            LucideIcon::PanelRight,
                            None,
                            self.fm.aux_panel == AuxiliaryPanel::Preview,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                        })),
                    )
                    .child(
                        render_icon_chip(
                            "tb-dual",
                            LucideIcon::Columns2,
                            None,
                            self.fm.dual_pane_enabled,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.dual_pane_enabled = !this.fm.dual_pane_enabled;
                            cx.notify();
                        })),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn view_btn(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        mode: ViewMode,
        current: ViewMode,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        render_icon_chip(id, glyph, None, mode == current, &palette)
            .on_click(cx.listener(move |this, _, _, cx| this.set_view(mode, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pane_canvas(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        _focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_sort = cx.entity().clone();

        let on_select = move |name: String, _: &mut Window, cx: &mut gpui::App| {
            entity_sel.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                if is_secondary {
                    this.fm.secondary_selected = Some(name);
                } else {
                    this.fm.active_tab_mut().selected = Some(name);
                }
                cx.notify();
            });
        };
        let on_open = move |entry: MockEntry, _: &mut Window, cx: &mut gpui::App| {
            entity_open.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.open_entry(entry, cx);
            });
        };
        let on_sort = move |field: SortField, _: &mut Window, cx: &mut gpui::App| {
            entity_sort.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.toggle_sort(field, cx);
            });
        };

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(prefs.view == ViewMode::Details, |el| {
                el.child(render_details_view(
                    id_prefix,
                    entries,
                    &prefs,
                    selected,
                    &palette,
                    on_select.clone(),
                    on_open.clone(),
                    on_sort,
                ))
            })
            .when(prefs.view != ViewMode::Details, |el| {
                el.child(render_alt_view(
                    id_prefix, prefs.view, entries, selected, &palette, on_select, on_open,
                ))
            })
    }

    fn render_status_bar(
        &self,
        visible_count: usize,
        hidden_count: usize,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let hidden_text = if hidden_count > 0 && !self.fm.show_hidden {
            format!("{visible_count} 个项目 · 另有 {hidden_count} 个隐藏项 (Ctrl+H 显示)")
        } else {
            format!("{visible_count} 个项目")
        };

        div()
            .h(px(26.0))
            .w_full()
            .px(px(14.0))
            .bg(palette.canvas_bg)
            .border_t_1()
            .border_color(palette.border)
            .flex()
            .items_center()
            .justify_between()
            .text_xs()
            .text_color(palette.text_secondary)
            .child(hidden_text)
            .when_some(self.fm.toast.clone(), |el, toast| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().text_color(palette.text_primary).child(toast.message))
                        .when(toast.can_undo, |el| {
                            el.child(
                                div()
                                    .id("toast-undo-btn")
                                    .px(px(6.0))
                                    .py(px(1.0))
                                    .rounded(px(4.0))
                                    .bg(palette.control_bg)
                                    .border_1()
                                    .border_color(palette.border_strong)
                                    .flex()
                                    .items_center()
                                    .gap(px(4.0))
                                    .text_color(palette.accent)
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.fm.undo_last();
                                        cx.notify();
                                    }))
                                    .child(icon(LucideIcon::Undo2, 11.0, palette.accent))
                                    .child("撤销"),
                            )
                        }),
                )
            })
    }

    fn render_overlay(
        &self,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let overlay = self.fm.overlay.as_ref()?;
        let cur_path = self.fm.current_path();
        let prefs = self.fm.prefs_for(&cur_path);

        let content = match overlay {
            FmOverlay::SortMenu => div()
                .w(px(200.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(
                    [
                        SortField::Name,
                        SortField::Modified,
                        SortField::Kind,
                        SortField::Size,
                    ]
                    .into_iter()
                    .map(|f| {
                        let active = prefs.sort_field == f;
                        render_chip_button(
                            format!("sort-opt-{}", f.label()),
                            format!("按{}排序", f.label()),
                            active,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.toggle_sort(f, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element(),
            FmOverlay::ViewMenu => div()
                .w(px(210.0))
                .p(px(6.0))
                .rounded(px(8.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(
                    [
                        ViewMode::Details,
                        ViewMode::Compact,
                        ViewMode::Grid,
                        ViewMode::Columns,
                        ViewMode::Tiles,
                    ]
                    .into_iter()
                    .map(|m| {
                        render_chip_button(
                            format!("vm-{}", m.label()),
                            m.label(),
                            prefs.view == m,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_view(m, cx);
                            this.fm.overlay = None;
                            cx.notify();
                        }))
                    }),
                )
                .into_any_element(),
            FmOverlay::SearchOptions => div()
                .w(px(250.0))
                .p(px(12.0))
                .rounded(px(8.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child("搜索选项"),
                )
                .child(
                    render_chip_button(
                        "so-sub",
                        if self.fm.search_include_subfolders {
                            "☑ 包含所有子位置"
                        } else {
                            "☐ 包含所有子位置"
                        },
                        self.fm.search_include_subfolders,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_include_subfolders = !this.fm.search_include_subfolders;
                        cx.notify();
                    })),
                )
                .child(
                    render_chip_button(
                        "so-dir",
                        if self.fm.search_folders_only {
                            "☑ 仅显示文件夹"
                        } else {
                            "☐ 仅显示文件夹"
                        },
                        self.fm.search_folders_only,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_folders_only = !this.fm.search_folders_only;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            FmOverlay::QuickPreview { entry } => div()
                .w(px(420.0))
                .p(px(20.0))
                .rounded(px(10.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.text_primary)
                                .child(format!("快速预览 · {}", entry.name)),
                        )
                        .child(
                            render_icon_chip("qp-close", LucideIcon::X, None, false, &palette)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.fm.overlay = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .py(px(24.0))
                        .rounded(px(8.0))
                        .bg(palette.canvas_bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_entry_icon(entry, &palette, 64.0)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(palette.text_secondary)
                        .child(entry.summary.clone()),
                )
                .into_any_element(),
            FmOverlay::NewFolderModal { input } => div()
                .w(px(360.0))
                .p(px(18.0))
                .rounded(px(10.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .text_sm()
                        .text_color(palette.text_primary)
                        .child("新建文件夹"),
                )
                .child(input.render_box(&palette, true))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.0))
                        .child(
                            render_chip_button("nf-cancel", "取消", false, &palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.fm.overlay = None;
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(render_primary_pill("nf-ok", "创建", &palette).on_click(
                            cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::NewFolderModal { input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.create_mock_folder(Some(input.value));
                                    cx.notify();
                                }
                            }),
                        )),
                )
                .into_any_element(),
            FmOverlay::SettingsModal => div()
                .w(px(440.0))
                .p(px(20.0))
                .rounded(px(10.0))
                .bg(palette.overlay_bg)
                .border_1()
                .border_color(palette.border_strong)
                .flex()
                .flex_col()
                .gap(px(12.0))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_sm()
                                .text_color(palette.text_primary)
                                .child("设置 · 外观与侧栏区块"),
                        )
                        .child(
                            render_chip_button("st-close", "完成", false, &palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.fm.overlay = None;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_secondary)
                                .child("界面主题"),
                        )
                        .child(
                            render_icon_chip(
                                "st-theme",
                                match self.theme {
                                    ThemeMode::Dark => LucideIcon::Moon,
                                    ThemeMode::Light => LucideIcon::Sun,
                                },
                                Some(match self.theme {
                                    ThemeMode::Dark => "深色（点击切浅色）",
                                    ThemeMode::Light => "浅色（点击切深色）",
                                }),
                                false,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_theme(cx))),
                        ),
                )
                .child(
                    div()
                        .pt(px(6.0))
                        .border_t_1()
                        .border_color(palette.border)
                        .text_xs()
                        .text_color(palette.text_muted)
                        .child("侧栏区块（显示 / 隐藏 / 上下重排）"),
                )
                .children(self.fm.sidebar_sections.iter().enumerate().map(|(i, sec)| {
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(8.0))
                        .py(px(4.0))
                        .rounded(px(6.0))
                        .bg(palette.control_bg)
                        .child(
                            div()
                                .text_xs()
                                .text_color(palette.text_primary)
                                .child(sec.id.label()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .child(
                                    render_icon_chip(
                                        format!("sec-up-{i}"),
                                        LucideIcon::ChevronUp,
                                        None,
                                        false,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.move_sidebar_section(i, -1);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    render_icon_chip(
                                        format!("sec-dn-{i}"),
                                        LucideIcon::ChevronDown,
                                        None,
                                        false,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.fm.move_sidebar_section(i, 1);
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    render_chip_button(
                                        format!("sec-vis-{i}"),
                                        if sec.visible { "显示" } else { "隐藏" },
                                        sec.visible,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(s) = this.fm.sidebar_sections.get_mut(i) {
                                                s.visible = !s.visible;
                                            }
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                }))
                .into_any_element(),
        };

        Some(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(0x00000066))
                .child(content),
        )
    }
}

impl Render for ArcPiShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = FmPalette::for_theme(self.theme);

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(palette.shell_bg)
            .text_color(palette.text_primary)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|this, _: &FocusSearch, _, cx| {
                this.fm.search_focused = true;
                this.fm.overlay = None;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleHidden, _, cx| {
                this.fm.show_hidden = !this.fm.show_hidden;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &NewTab, _, cx| {
                this.fm.open_new_tab("主页");
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| {
                let idx = this.fm.active_tab_idx;
                this.fm.close_tab(idx);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &UndoActionCmd, _, cx| {
                this.fm.undo_last();
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &QuickPreviewCmd, _, cx| {
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    if let Some(entry) = this.fm.selected_entry() {
                        this.fm.overlay = Some(FmOverlay::QuickPreview { entry });
                        cx.notify();
                    }
                }
            }))
            .on_action(cx.listener(|this, _: &DeleteSelectedCmd, _, cx| {
                if !this.fm.search_focused && this.fm.overlay.is_none() {
                    this.fm.delete_selected_to_recycle();
                    cx.notify();
                }
            }))
            .on_action(cx.listener(|this, _: &CloseOverlay, _, cx| {
                this.fm.overlay = None;
                this.fm.search_focused = false;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::on_key_down))
            .child(self.render_titlebar(palette, cx))
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar(palette, cx))
                    })
                    .child(self.render_workspace(palette, cx)),
            )
            .when_some(self.render_overlay(palette, cx), |el, ov| el.child(ov))
    }
}
