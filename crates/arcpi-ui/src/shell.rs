use arcpi_core::{AppCore, ThemeMode};
use gpui::{
    actions, div, img, prelude::*, px, rgb, Context, FocusHandle, Focusable, KeyBinding,
    KeyDownEvent, MouseButton, Rgba, SharedString, Window, WindowControlArea,
};

use crate::components::{
    button, dialog_surface, icon, icon_button, keycap, menu_row, menu_surface, segment_item,
    segmented_track, side_rule, switch, ButtonSize, ButtonVariant, IconButtonSize,
};
use crate::fm_state::{
    AuxiliaryPanel, FmOverlay, FmState, HostKind, MockEntry, PaletteTarget, ProjectSortMode,
    SidebarSectionConfig, SidebarSectionId, SortDir, SortField, ViewMode,
};
use crate::fm_views::{
    render_alt_view, render_details_view, render_entry_icon, render_home_view,
    render_operations_panel, render_preview_panel,
};
use crate::icons::LucideIcon;
use crate::input::TextFieldState;
use crate::runtime::SessionRuntime;
use crate::theme::{
    ArkeTheme, FmPalette, UiFont as _, DIALOG_W, DIALOG_W_WIDE, FS_12, FS_13, FS_14, FS_15,
    FW_STRONG, H_BAR, H_CTL, H_ROW_SIDE, PAPER_GAP, RAIL_W, R_12, R_8, R_PAPER, R_ROW, SIDEBAR_W,
    S_12, S_16, S_2, S_20, S_4, S_6, S_8, TILE_H, TILE_ICON,
};

actions!(
    arcpi_fm,
    [
        FocusSearch,
        ToggleHidden,
        ToggleSidebar,
        NewTab,
        OpenPalette,
        OpenCommandPalette,
        CloseTab,
        UndoActionCmd,
        QuickPreviewCmd,
        DeleteSelectedCmd,
        CloseOverlay,
    ]
);

#[derive(Clone, Debug)]
struct DraggedHostProject {
    host: HostKind,
    id: u64,
    name: SharedString,
}

struct DragProjectGhost {
    label: SharedString,
}

impl Render for DragProjectGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(S_8))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(rgb(0x222326))
            .border_1()
            .border_color(rgb(0xfb923c))
            .text_size(px(FS_12))
            .text_color(rgb(0xcdd0d5))
            .child(self.label.clone())
    }
}

pub fn default_key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("ctrl-f", FocusSearch, None),
        KeyBinding::new("ctrl-h", ToggleHidden, None),
        KeyBinding::new("ctrl-b", ToggleSidebar, None),
        KeyBinding::new("ctrl-t", OpenPalette, None),
        KeyBinding::new("ctrl-k", OpenPalette, None),
        KeyBinding::new("ctrl-shift-p", OpenCommandPalette, None),
        KeyBinding::new("ctrl-w", CloseTab, None),
        KeyBinding::new("ctrl-z", UndoActionCmd, None),
        KeyBinding::new("space", QuickPreviewCmd, None),
        KeyBinding::new("delete", DeleteSelectedCmd, None),
        KeyBinding::new("escape", CloseOverlay, None),
    ]
}

/// 1:1 复刻 Arke 设计系统与「框架 + 圆角纸面」布局壳（保留用户定制的标题栏精简与侧栏命名）。
pub struct ArcPiShell {
    core: AppCore,
    _runtime: Box<dyn SessionRuntime>,
    focus_handle: FocusHandle,
    theme: ArkeTheme,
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
        let mode = core.get_theme().unwrap_or(ThemeMode::Dark);
        Self {
            core,
            _runtime: runtime,
            focus_handle,
            theme: ArkeTheme::from_mode(mode),
            fm: FmState::new(),
        }
    }

    fn set_arke_theme(&mut self, next: ArkeTheme, cx: &mut Context<Self>) {
        self.theme = next;
        let _ = self.core.set_theme(next.to_mode());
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

    fn open_palette(&mut self, command_mode: bool, cx: &mut Context<Self>) {
        let mut input = TextFieldState::new(if command_mode {
            "输入命令…"
        } else {
            "前往位置，或输入 > 搜索命令…"
        });
        if command_mode {
            input.value = ">".to_owned();
        }
        self.fm.search_focused = false;
        self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected: 0 });
        cx.notify();
    }

    fn run_palette_target(&mut self, target: PaletteTarget, cx: &mut Context<Self>) {
        self.fm.overlay = None;
        match target {
            PaletteTarget::Navigate(path) => self.fm.navigate_current(path),
            PaletteTarget::Command("new_folder") => self.fm.create_mock_folder(None),
            PaletteTarget::Command("toggle_dual") => {
                self.fm.dual_pane_enabled = !self.fm.dual_pane_enabled;
                if !self.fm.dual_pane_enabled {
                    self.fm.focused_secondary = false;
                }
            }
            PaletteTarget::Command("toggle_preview") => {
                self.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                return;
            }
            PaletteTarget::Command("toggle_ops") => {
                self.toggle_aux_panel(AuxiliaryPanel::Operations, cx);
                return;
            }
            PaletteTarget::Command("toggle_hidden") => {
                self.fm.show_hidden = !self.fm.show_hidden;
            }
            PaletteTarget::Command("toggle_sidebar") => {
                self.fm.sidebar_collapsed = !self.fm.sidebar_collapsed;
            }
            PaletteTarget::Command("open_settings") => {
                self.fm.overlay = Some(FmOverlay::SettingsModal);
            }
            PaletteTarget::Command("theme_dark") => {
                self.set_arke_theme(ArkeTheme::Dark, cx);
                return;
            }
            PaletteTarget::Command("theme_gray") => {
                self.set_arke_theme(ArkeTheme::Gray, cx);
                return;
            }
            PaletteTarget::Command("theme_light") => {
                self.set_arke_theme(ArkeTheme::Light, cx);
                return;
            }
            PaletteTarget::Command(_) => {}
        }
        cx.notify();
    }

    fn on_key_down(&mut self, ev: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        let ctrl = ev.keystroke.modifiers.control;
        let alt = ev.keystroke.modifiers.alt;

        if let Some(FmOverlay::CommandPalette {
            mut input,
            mut selected,
        }) = self.fm.overlay.take()
        {
            let candidates = self.fm.palette_candidates(&input.value);
            match key {
                "down" => {
                    if !candidates.is_empty() {
                        selected = (selected + 1).min(candidates.len() - 1);
                    }
                    self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                    cx.notify();
                }
                "up" => {
                    selected = selected.saturating_sub(1);
                    self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected });
                    cx.notify();
                }
                "enter" => {
                    if let Some(item) = candidates.get(selected) {
                        self.run_palette_target(item.target.clone(), cx);
                    } else {
                        cx.notify();
                    }
                }
                _ => {
                    input.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
                    self.fm.overlay = Some(FmOverlay::CommandPalette { input, selected: 0 });
                    cx.notify();
                }
            }
            return;
        }

        if let Some(FmOverlay::AddProjectModal { host, mut input }) = self.fm.overlay.take() {
            if key == "enter" {
                self.fm.add_host_project(host, input.value);
                cx.notify();
                return;
            }
            input.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
            self.fm.overlay = Some(FmOverlay::AddProjectModal { host, input });
            cx.notify();
            return;
        }

        if let Some(FmOverlay::RenameProjectModal {
            project_id,
            mut input,
        }) = self.fm.overlay.take()
        {
            if key == "enter" {
                self.fm.rename_host_project(project_id, input.value);
                cx.notify();
                return;
            }
            input.apply_keystroke(key, ev.keystroke.key_char.as_deref(), ctrl, alt);
            self.fm.overlay = Some(FmOverlay::RenameProjectModal { project_id, input });
            cx.notify();
            return;
        }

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

    /// 顶部全局栏（48px Arke `h_bar`，保留用户精简：品牌标 + 侧栏折叠 + 居中搜索框 + 窗口控制）。
    fn render_titlebar(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let search_placeholder = format!("搜索 \"{cur_path}\" (Ctrl+F)");

        div()
            .h(px(H_BAR))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .pl(px(S_12))
            .bg(palette.frame())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_8))
                    .child(
                        div()
                            .size(px(28.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img("brand/arcpi-mark.svg")
                                    .w(px(20.0))
                                    .h(px(20.0))
                                    .flex_shrink_0(),
                            ),
                    )
                    .child(
                        icon_button(
                            "nav-sidebar-toggle",
                            LucideIcon::PanelLeft,
                            IconButtonSize::Large,
                            self.fm.sidebar_collapsed,
                            false,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.sidebar_collapsed = !this.fm.sidebar_collapsed;
                            cx.notify();
                        })),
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
                    .id("global-search-bar")
                    .w(px(460.0))
                    .h(px(H_CTL))
                    .px(px(S_12))
                    .rounded(px(R_8))
                    .bg(palette.wash())
                    .border_1()
                    .border_color(if self.fm.search_focused {
                        palette.signal_line()
                    } else {
                        palette.line()
                    })
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_8))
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
                            .gap(px(S_8))
                            .overflow_hidden()
                            .child(icon(LucideIcon::Search, 14.0, palette.text_subtle()))
                            .child(
                                div()
                                    .text_size(px(FS_14))
                                    .text_color(if self.fm.search_query.value.is_empty() {
                                        palette.text_subtle()
                                    } else {
                                        palette.text()
                                    })
                                    .truncate()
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
                        icon_button(
                            "search-opts-btn",
                            LucideIcon::ChevronDown,
                            IconButtonSize::Small,
                            matches!(self.fm.overlay, Some(FmOverlay::SearchOptions)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::SearchOptions) => None,
                                _ => Some(FmOverlay::SearchOptions),
                            };
                            cx.notify();
                        })),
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
                    .flex_none()
                    .items_center()
                    .h_full()
                    .child(
                        div()
                            .id("win-min")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Min)
                            .on_click(|_, window, _| window.minimize_window())
                            .child(icon(LucideIcon::Minus, 14.0, palette.text_muted())),
                    )
                    .child(
                        div()
                            .id("win-max")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .window_control_area(WindowControlArea::Max)
                            .on_click(|_, window, _| window.zoom_window())
                            .child(icon(LucideIcon::Square, 11.0, palette.text_muted())),
                    )
                    .child(
                        div()
                            .id("win-close")
                            .w(px(46.0))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.danger).text_color(rgb(0xffffff)))
                            .window_control_area(WindowControlArea::Close)
                            .on_click(|_, window, _| window.remove_window())
                            .child(icon(LucideIcon::X, 15.0, palette.text_muted())),
                    ),
            )
    }

    /// 折叠态左侧 52px 图标轨（对齐 Arke `rail_w = 52`）。
    fn render_sidebar_rail(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let cur = self.fm.current_path();
        let rail_btn = |id: &'static str, glyph: LucideIcon, target: &'static str| {
            let active = cur == target;
            icon_button(id, glyph, IconButtonSize::Large, active, false, &palette).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.fm.navigate_current(target);
                    cx.notify();
                }),
            )
        };

        div()
            .w(px(RAIL_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .items_center()
            .justify_between()
            .py(px(S_8))
            .bg(palette.frame())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(S_4))
                    .child(rail_btn("rail-home", LucideIcon::House, "主页"))
                    .child(rail_btn("rail-fav", LucideIcon::FolderCode, "项目1"))
                    .child(rail_btn("rail-bot", LucideIcon::Bot, "bot"))
                    .child(rail_btn("rail-pc", LucideIcon::Laptop, "此电脑"))
                    .child(rail_btn("rail-wsl", LucideIcon::Terminal, "WSL")),
            )
            .child(
                icon_button(
                    "rail-settings",
                    LucideIcon::Settings,
                    IconButtonSize::Large,
                    matches!(self.fm.overlay, Some(FmOverlay::SettingsModal)),
                    false,
                    &palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.overlay = Some(FmOverlay::SettingsModal);
                    cx.notify();
                })),
            )
    }

    /// 展开态左侧导航栏（248px Arke `SIDEBAR_W`，保留用户命名：常用/项目1-6/bot/WSL）。
    fn render_sidebar(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let sections: Vec<SidebarSectionConfig> = self
            .fm
            .sidebar_sections
            .iter()
            .filter(|s| s.visible)
            .cloned()
            .collect();
        let hover_bg = palette.wash();
        let text_hi = palette.text();

        div()
            .w(px(SIDEBAR_W))
            .h_full()
            .flex()
            .flex_none()
            .flex_col()
            .justify_between()
            .pl(px(S_12))
            .pr(px(S_8))
            .pt(px(S_4))
            .pb(px(S_12))
            .bg(palette.frame())
            .child(
                div().flex().flex_col().gap(px(S_2)).children(
                    sections
                        .iter()
                        .enumerate()
                        .map(|(i, sec)| self.render_sidebar_section(i, sec, palette, cx)),
                ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sidebar-settings-btn")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(FS_14))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = Some(FmOverlay::SettingsModal);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_8))
                                    .child(icon(LucideIcon::Settings, 16.0, palette.text_muted()))
                                    .child("设置"),
                            )
                            .child(keycap("Ctrl+T", &palette)),
                    ),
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
        let hover_bg = palette.wash();
        match sec.id {
            SidebarSectionId::Home => div()
                .id("sec-home")
                .h(px(H_ROW_SIDE))
                .px(px(S_8))
                .rounded(px(R_ROW))
                .flex()
                .items_center()
                .gap(px(S_8))
                .bg(if cur == "主页" {
                    palette.selection()
                } else {
                    palette.clear().into()
                })
                .text_size(px(FS_14))
                .text_color(if cur == "主页" {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .when(cur != "主页", |el| el.hover(move |s| s.bg(hover_bg)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.fm.navigate_current("主页");
                    cx.notify();
                }))
                .child(icon(
                    LucideIcon::House,
                    16.0,
                    if cur == "主页" {
                        palette.signal()
                    } else {
                        palette.text_muted()
                    },
                ))
                .child("主页")
                .into_any_element(),
            SidebarSectionId::Favorites => {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(side_rule(&palette))
                    .child(
                        div()
                            .id("sec-fav-hdr")
                            .h(px(H_ROW_SIDE))
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .text_size(px(FS_14))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text())
                            .cursor_pointer()
                            .hover(move |s| s.bg(hover_bg))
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
                            .child(icon(LucideIcon::Pin, 15.0, palette.text_muted()))
                            .child("常用"),
                    )
                    .when(sec.expanded, |el| {
                        let mut tiles: Vec<(String, String, Rgba)> = vec![
                            (
                                "fav-proj-1".to_owned(),
                                "项目1".to_owned(),
                                palette.fav_desktop,
                            ),
                            (
                                "fav-proj-2".to_owned(),
                                "项目2".to_owned(),
                                palette.fav_downloads,
                            ),
                            (
                                "fav-proj-3".to_owned(),
                                "项目3".to_owned(),
                                palette.fav_docs,
                            ),
                            (
                                "fav-proj-4".to_owned(),
                                "项目4".to_owned(),
                                palette.fav_pictures,
                            ),
                            (
                                "fav-proj-5".to_owned(),
                                "项目5".to_owned(),
                                palette.fav_music,
                            ),
                            (
                                "fav-proj-6".to_owned(),
                                "项目6".to_owned(),
                                palette.fav_videos,
                            ),
                        ];
                        for p in self.fm.global_pinned_projects() {
                            tiles.push((format!("fav-pin-{}", p.id), p.name, palette.signal()));
                        }
                        let rows: Vec<Vec<(String, String, Rgba)>> =
                            tiles.chunks(3).map(|chunk| chunk.to_vec()).collect();
                        el.child(div().flex().flex_col().gap(px(S_4)).children(
                            rows.into_iter().map(|row| {
                                let pad = 3usize.saturating_sub(row.len());
                                div()
                                    .flex()
                                    .gap(px(S_4))
                                    .children(row.into_iter().map(|(id, label, color)| {
                                        self.fav_tile_dyn(id, label, color, palette, cx)
                                    }))
                                    .children((0..pad).map(|_| div().flex_1()))
                            }),
                        ))
                    })
                    .into_any_element()
            }
            SidebarSectionId::Bot => self
                .sidebar_link("sec-bot", LucideIcon::Bot, "bot", "bot", false, palette, cx)
                .into_any_element(),
            SidebarSectionId::ThisPc => self
                .render_host_section(HostKind::ThisPc, sec.expanded, palette, cx)
                .into_any_element(),
            SidebarSectionId::Wsl => self
                .render_host_section(HostKind::Wsl, sec.expanded, palette, cx)
                .into_any_element(),
        }
    }

    /// 全局主机区块（`此电脑` / `WSL`）：顶层无箭头，右侧包含「排序」与「打开项目」两个按钮。
    fn render_host_section(
        &self,
        host: HostKind,
        expanded: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cur_path = self.fm.current_path();
        let hover_bg = palette.wash();
        let text_hi = palette.text();
        let host_label = host.label();
        let host_icon = match host {
            HostKind::ThisPc => LucideIcon::Laptop,
            HostKind::Wsl => LucideIcon::Terminal,
        };
        let is_active = cur_path == host_label;
        let sort_mode = self.fm.host_sort_mode(host);
        let projects = self.fm.visible_host_projects(host);
        let id_prefix = match host {
            HostKind::ThisPc => "pc",
            HostKind::Wsl => "wsl",
        };

        div()
            .flex()
            .flex_col()
            .gap(px(S_2))
            .when(host == HostKind::ThisPc, |el| el.child(side_rule(&palette)))
            // 顶层主机行（无箭头）+ 右侧 2 个按钮：排序、打开项目
            .child(
                div()
                    .h(px(H_ROW_SIDE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_2))
                    .child(
                        div()
                            .id(SharedString::from(format!("sec-{id_prefix}")))
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(S_8))
                            .rounded(px(R_ROW))
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .bg(if is_active {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .text_size(px(FS_14))
                            .text_color(if is_active {
                                palette.text()
                            } else {
                                palette.text_muted()
                            })
                            .cursor_pointer()
                            .when(!is_active, |el| {
                                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = this
                                    .fm
                                    .sidebar_sections
                                    .iter_mut()
                                    .find(|x| x.id == host.section_id())
                                {
                                    s.expanded = !s.expanded;
                                }
                                this.fm.navigate_current(host_label);
                                cx.notify();
                            }))
                            .child(icon(
                                host_icon,
                                16.0,
                                if is_active {
                                    palette.signal()
                                } else {
                                    palette.text_muted()
                                },
                            ))
                            .child(host_label),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(S_2))
                            .child(
                                icon_button(
                                    format!("host-sort-{id_prefix}"),
                                    LucideIcon::ArrowUpDown,
                                    IconButtonSize::Compact,
                                    matches!(
                                        self.fm.overlay,
                                        Some(FmOverlay::HostSortMenu { host: h }) if h == host
                                    ),
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.fm.overlay = Some(FmOverlay::HostSortMenu { host });
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                icon_button(
                                    format!("host-add-{id_prefix}"),
                                    LucideIcon::FolderPlus,
                                    IconButtonSize::Compact,
                                    false,
                                    true,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        let placeholder = match host {
                                            HostKind::ThisPc => {
                                                "输入本地路径或项目名，如 D:\\projects\\app"
                                            }
                                            HostKind::Wsl => {
                                                "输入 WSL 路径或项目名，如 /home/dev/app"
                                            }
                                        };
                                        this.fm.overlay = Some(FmOverlay::AddProjectModal {
                                            host,
                                            input: TextFieldState::new(placeholder),
                                        });
                                        cx.notify();
                                    },
                                )),
                            ),
                    ),
            )
            // 展开的项目列表（每行左侧带箭头 + 拖动手柄，右侧放「置顶 + ···」）
            .when(expanded, |el| {
                el.children(projects.into_iter().map(|proj| {
                    let proj_id = proj.id;
                    let proj_name: SharedString = proj.name.clone().into();
                    let nav_name = proj.name.clone();
                    let is_proj_active = cur_path == proj.path || cur_path == proj.name;
                    let drag_payload = DraggedHostProject {
                        host,
                        id: proj_id,
                        name: proj_name.clone(),
                    };

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .id(SharedString::from(format!("host-proj-{proj_id}")))
                                .h(px(28.0))
                                .pl(px(S_8))
                                .pr(px(S_4))
                                .rounded(px(R_ROW))
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(S_2))
                                .bg(if is_proj_active {
                                    palette.selection()
                                } else {
                                    palette.clear().into()
                                })
                                .text_size(px(FS_14))
                                .text_color(if is_proj_active {
                                    palette.text()
                                } else {
                                    palette.text_muted()
                                })
                                .cursor_pointer()
                                .when(!is_proj_active, |el| {
                                    el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                })
                                .on_drag(drag_payload, |dragged, _, _, cx| {
                                    cx.new(|_| DragProjectGhost {
                                        label: dragged.name.clone(),
                                    })
                                })
                                .on_drop(cx.listener(
                                    move |this, dragged: &DraggedHostProject, _, cx| {
                                        if dragged.host == host {
                                            this.fm.reorder_host_project(host, dragged.id, proj_id);
                                            cx.notify();
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.fm.toggle_host_project_expand(proj_id);
                                    this.fm.navigate_current(nav_name.clone());
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_2))
                                        .when(sort_mode == ProjectSortMode::Manual, |el| {
                                            el.child(icon(
                                                LucideIcon::GripVertical,
                                                12.0,
                                                palette.text_disabled(),
                                            ))
                                        })
                                        .child(
                                            div()
                                                .id(SharedString::from(format!(
                                                    "host-proj-arrow-{proj_id}"
                                                )))
                                                .size(px(18.0))
                                                .rounded(px(4.0))
                                                .flex()
                                                .flex_none()
                                                .items_center()
                                                .justify_center()
                                                .hover(move |s| s.bg(palette.wash_strong()))
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.toggle_host_project_expand(proj_id);
                                                    cx.notify();
                                                }))
                                                .child(icon(
                                                    if proj.expanded {
                                                        LucideIcon::ChevronDown
                                                    } else {
                                                        LucideIcon::ChevronRight
                                                    },
                                                    12.0,
                                                    palette.text_subtle(),
                                                )),
                                        )
                                        .child(icon(
                                            LucideIcon::FolderCode,
                                            14.0,
                                            if is_proj_active || proj.pinned_global {
                                                palette.signal()
                                            } else {
                                                palette.text_muted()
                                            },
                                        ))
                                        .child(div().truncate().child(proj_name)),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .gap(px(S_2))
                                        .child(
                                            icon_button(
                                                format!("proj-pin-{proj_id}"),
                                                LucideIcon::Pin,
                                                IconButtonSize::Small,
                                                proj.pinned_local,
                                                true,
                                                &palette,
                                            )
                                            .when(proj.pinned_local, |b| {
                                                b.text_color(palette.signal())
                                            })
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.toggle_project_pin_local(proj_id);
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            icon_button(
                                                format!("proj-more-{proj_id}"),
                                                LucideIcon::Ellipsis,
                                                IconButtonSize::Small,
                                                matches!(
                                                    self.fm.overlay,
                                                    Some(FmOverlay::ProjectMenu { project_id })
                                                        if project_id == proj_id
                                                ),
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    cx.stop_propagation();
                                                    this.fm.overlay =
                                                        Some(FmOverlay::ProjectMenu {
                                                            project_id: proj_id,
                                                        });
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                ),
                        )
                        .when(proj.expanded, |el| {
                            el.children(proj.sessions.iter().enumerate().map(
                                |(si, (title, agent))| {
                                    let target = format!("{}/{}", proj.name, title);
                                    let is_sess_active = cur_path == target;
                                    let nav_target = target;
                                    div()
                                        .id(SharedString::from(format!("host-sess-{proj_id}-{si}")))
                                        .h(px(26.0))
                                        .pl(px(34.0))
                                        .pr(px(S_8))
                                        .rounded(px(R_ROW))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(S_6))
                                        .bg(if is_sess_active {
                                            palette.selection()
                                        } else {
                                            palette.clear().into()
                                        })
                                        .text_size(px(FS_13))
                                        .text_color(if is_sess_active {
                                            palette.text()
                                        } else {
                                            palette.text_subtle()
                                        })
                                        .cursor_pointer()
                                        .when(!is_sess_active, |el| {
                                            el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.fm.navigate_current(nav_target.clone());
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(S_6))
                                                .overflow_hidden()
                                                .child(icon(
                                                    LucideIcon::Bot,
                                                    12.0,
                                                    if is_sess_active {
                                                        palette.signal()
                                                    } else {
                                                        palette.text_subtle()
                                                    },
                                                ))
                                                .child(div().truncate().child(title.clone())),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_size(px(11.0))
                                                .text_color(palette.text_disabled())
                                                .child(agent.clone()),
                                        )
                                },
                            ))
                        })
                }))
            })
    }

    /// Arke 常用瓷砖（高 56px，图标 20px，统一 `folder-code`，支持动态全局置顶项目）。
    fn fav_tile_dyn(
        &self,
        id: String,
        label: String,
        icon_color: Rgba,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let is_active = self.fm.current_path() == label;
        let hover_bg = palette.wash();
        let nav_label = label.clone();
        div()
            .id(SharedString::from(id))
            .flex_1()
            .min_w_0()
            .h(px(TILE_H))
            .rounded(px(R_8))
            .px(px(S_2))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S_4))
            .bg(if is_active {
                palette.selection()
            } else {
                palette.clear().into()
            })
            .cursor_pointer()
            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.fm.navigate_current(nav_label.clone());
                cx.notify();
            }))
            .child(icon(
                LucideIcon::FolderCode,
                TILE_ICON,
                if is_active {
                    palette.signal()
                } else {
                    icon_color
                },
            ))
            .child(
                div()
                    .w_full()
                    .flex()
                    .justify_center()
                    .text_size(px(FS_12))
                    .text_color(if is_active {
                        palette.text()
                    } else {
                        palette.text_muted()
                    })
                    .truncate()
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
        let hover_bg = palette.wash();
        let text_hi = palette.text();
        div()
            .id(id)
            .h(px(H_ROW_SIDE))
            .px(px(S_8))
            .rounded(px(R_ROW))
            .flex()
            .items_center()
            .gap(px(S_8))
            .bg(if is_active {
                palette.selection()
            } else {
                palette.clear().into()
            })
            .text_size(px(FS_14))
            .text_color(if is_active {
                palette.text()
            } else {
                palette.text_muted()
            })
            .cursor_pointer()
            .when(!is_active, |el| {
                el.hover(move |s| s.bg(hover_bg).text_color(text_hi))
            })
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
            .child(icon(
                glyph,
                16.0,
                if is_active {
                    palette.signal()
                } else {
                    palette.text_muted()
                },
            ))
            .child(label)
            .when(has_chevron, |el| {
                el.child(icon(LucideIcon::ChevronRight, 12.0, palette.text_subtle()))
            })
    }

    /// 右侧工作区：上方标签栏 + 下方留 `paper_gap` (4px) 的完整圆角纸面画布。
    fn render_workspace(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let entries_primary = self.fm.visible_entries_for(&self.fm.active_tab().path);
        let active_path = self.fm.active_tab().path.clone();

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .pr(px(PAPER_GAP))
            .pb(px(PAPER_GAP))
            .child(self.render_tab_strip(palette, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .gap(px(PAPER_GAP))
                    .child(self.render_paper_pane(
                        "primary",
                        &active_path,
                        &entries_primary,
                        self.fm.active_tab().selected.as_deref(),
                        !self.fm.focused_secondary,
                        false,
                        palette,
                        cx,
                    ))
                    .when(self.fm.dual_pane_enabled, |el| {
                        let sec_entries = self.fm.visible_entries_for(&self.fm.secondary_path);
                        el.child(self.render_paper_pane(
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
    }

    /// 独立圆角纸面画布（对齐 Arke `paper()` + `r_paper` 8px + `elev_2()` 阴影）。
    #[allow(clippy::too_many_arguments)]
    fn render_paper_pane(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let hidden_count = self.fm.hidden_count_for(path);
        let show_active_ring = self.fm.dual_pane_enabled && focused;

        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .rounded(px(R_PAPER))
            .bg(palette.surface())
            .shadow(palette.elev_2())
            .when(show_active_ring, |el| {
                el.border_1().border_color(palette.signal_line())
            })
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(self.render_toolbar(path, &prefs, palette, cx))
            .child(self.render_pane_canvas(
                id_prefix,
                path,
                entries,
                selected,
                focused,
                is_secondary,
                palette,
                cx,
            ))
            .child(self.render_status_bar(entries.len(), hidden_count, palette, cx))
    }

    fn render_tab_strip(&self, palette: FmPalette, cx: &mut Context<Self>) -> impl IntoElement {
        let hover_bg = palette.wash();
        div()
            .h(px(38.0))
            .w_full()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .pb(px(S_4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_4))
                    .overflow_hidden()
                    .children(self.fm.tabs.iter().enumerate().map(|(idx, tab)| {
                        let is_active = idx == self.fm.active_tab_idx;
                        let title = tab.display_title();
                        let show_close = self.fm.tabs.len() > 1 || is_active;
                        div()
                            .id(SharedString::from(format!("tab-{}", tab.id)))
                            .h(px(32.0))
                            .min_w(px(156.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if is_active {
                                palette.surface()
                            } else {
                                palette.clear().into()
                            })
                            .border_1()
                            .border_color(if is_active {
                                palette.line()
                            } else {
                                palette.clear().into()
                            })
                            .when(is_active, |el| el.shadow(palette.elev_1()))
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .cursor_pointer()
                            .when(!is_active, |el| el.hover(move |s| s.bg(hover_bg)))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.active_tab_idx = idx;
                                this.fm.focused_secondary = false;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .overflow_hidden()
                                    .child(icon(
                                        LucideIcon::HardDrive,
                                        14.0,
                                        if is_active {
                                            palette.text()
                                        } else {
                                            palette.text_subtle()
                                        },
                                    ))
                                    .child(
                                        div()
                                            .text_size(px(FS_14))
                                            .text_color(if is_active {
                                                palette.text()
                                            } else {
                                                palette.text_muted()
                                            })
                                            .truncate()
                                            .child(title),
                                    ),
                            )
                            .when(show_close, |el| {
                                el.child(
                                    icon_button(
                                        format!("tab-close-{}", tab.id),
                                        LucideIcon::X,
                                        IconButtonSize::Small,
                                        false,
                                        true,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.fm.close_tab(idx);
                                            cx.notify();
                                        },
                                    )),
                                )
                            })
                    }))
                    .child(
                        icon_button(
                            "new-tab-btn",
                            LucideIcon::Plus,
                            IconButtonSize::Medium,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_palette(false, cx);
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        icon_button(
                            "tab-dual-pane",
                            LucideIcon::Columns2,
                            IconButtonSize::Medium,
                            self.fm.dual_pane_enabled,
                            true,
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
                        icon_button(
                            "tab-preview-toggle",
                            LucideIcon::PanelRight,
                            IconButtonSize::Medium,
                            self.fm.aux_panel == AuxiliaryPanel::Preview,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.toggle_aux_panel(AuxiliaryPanel::Preview, cx);
                        })),
                    ),
            )
    }

    /// 纸面内工具栏（44px Arke `h_ctx`，含地址栏 + Quiet 操作 + 凹陷轨道分段视图切换器）。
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
        let hover_bg = palette.wash();

        div()
            .h(px(44.0))
            .w_full()
            .px(px(S_12))
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(S_8))
            .border_b_1()
            .border_color(palette.line())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(
                        icon_button(
                            "path-up",
                            LucideIcon::ArrowUp,
                            IconButtonSize::Large,
                            false,
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.active_tab_mut().go_up();
                            cx.notify();
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(H_CTL))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .border_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_2))
                                    .text_size(px(FS_14))
                                    .text_color(palette.text())
                                    .overflow_hidden()
                                    .child(icon(
                                        LucideIcon::ChevronRight,
                                        12.0,
                                        palette.text_subtle(),
                                    ))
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
                                            .gap(px(S_4))
                                            .px(px(S_6))
                                            .py(px(S_2))
                                            .rounded(px(4.0))
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(hover_bg))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.fm.navigate_current(target.clone());
                                                cx.notify();
                                            }))
                                            .child(seg.clone())
                                            .child(icon(
                                                LucideIcon::ChevronRight,
                                                12.0,
                                                palette.text_subtle(),
                                            ))
                                    })),
                            )
                            .child(icon(LucideIcon::ChevronDown, 13.0, palette.text_subtle())),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(S_4))
                    .child(
                        button(
                            "act-paste",
                            "粘贴",
                            Some(LucideIcon::ClipboardPaste),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.record_paste_mock();
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "act-new-folder",
                            "新建文件夹",
                            Some(LucideIcon::FolderPlus),
                            ButtonVariant::Quiet,
                            ButtonSize::Small,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.create_mock_folder(None);
                            cx.notify();
                        })),
                    )
                    .child(div().w(px(1.0)).h(px(16.0)).mx(px(S_4)).bg(palette.line()))
                    .child(
                        icon_button(
                            "act-sort",
                            LucideIcon::ArrowUpDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::SortMenu)),
                            true,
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
                    .child(
                        segmented_track(&palette)
                            .child(self.view_seg(
                                "vw-details",
                                LucideIcon::List,
                                ViewMode::Details,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-compact",
                                LucideIcon::TextAlignJustify,
                                ViewMode::Compact,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-grid",
                                LucideIcon::LayoutGrid,
                                ViewMode::Grid,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-columns",
                                LucideIcon::Columns3,
                                ViewMode::Columns,
                                prefs.view,
                                palette,
                                cx,
                            ))
                            .child(self.view_seg(
                                "vw-tiles",
                                LucideIcon::LayoutList,
                                ViewMode::Tiles,
                                prefs.view,
                                palette,
                                cx,
                            )),
                    )
                    .child(
                        icon_button(
                            "vw-more",
                            LucideIcon::ChevronDown,
                            IconButtonSize::Medium,
                            matches!(self.fm.overlay, Some(FmOverlay::ViewMenu)),
                            true,
                            &palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = match this.fm.overlay {
                                Some(FmOverlay::ViewMenu) => None,
                                _ => Some(FmOverlay::ViewMenu),
                            };
                            cx.notify();
                        })),
                    ),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn view_seg(
        &self,
        id: &'static str,
        glyph: LucideIcon,
        mode: ViewMode,
        current: ViewMode,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        segment_item(id, Some(glyph), None, mode == current, &palette)
            .on_click(cx.listener(move |this, _, _, cx| this.set_view(mode, cx)))
    }

    #[allow(clippy::too_many_arguments)]
    fn render_pane_canvas(
        &self,
        id_prefix: &'static str,
        path: &str,
        entries: &[MockEntry],
        selected: Option<&str>,
        focused: bool,
        is_secondary: bool,
        palette: FmPalette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let prefs = self.fm.prefs_for(path);
        let entity_sel = cx.entity().clone();
        let entity_open = cx.entity().clone();
        let entity_sort = cx.entity().clone();
        let entity_nav = cx.entity().clone();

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
        let on_nav = move |target: String, _: &mut Window, cx: &mut gpui::App| {
            entity_nav.update(cx, |this, cx| {
                this.fm.focused_secondary = is_secondary;
                this.fm.navigate_current(target);
                cx.notify();
            });
        };

        let is_home = path == "主页" && self.fm.search_query.value.trim().is_empty();

        div()
            .id(SharedString::from(format!("canvas-{id_prefix}")))
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .when(self.fm.dual_pane_enabled && focused, |el| {
                el.bg(palette.active_paper_tint())
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.fm.focused_secondary = is_secondary;
                    this.fm.search_focused = false;
                    cx.notify();
                }),
            )
            .when(is_home, |el| {
                el.child(render_home_view(id_prefix, &palette, on_nav))
            })
            .when(!is_home && prefs.view == ViewMode::Details, |el| {
                el.child(render_details_view(
                    id_prefix,
                    entries,
                    &prefs,
                    selected,
                    focused,
                    &palette,
                    on_select.clone(),
                    on_open.clone(),
                    on_sort,
                ))
            })
            .when(!is_home && prefs.view != ViewMode::Details, |el| {
                el.child(render_alt_view(
                    id_prefix, prefs.view, entries, selected, focused, &palette, on_select, on_open,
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
            .h(px(28.0))
            .w_full()
            .px(px(S_16))
            .border_t_1()
            .border_color(palette.line())
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .text_size(px(FS_12))
            .text_color(palette.text_subtle())
            .child(hidden_text)
            .when_some(self.fm.toast.clone(), |el, toast| {
                el.child(
                    div()
                        .px(px(S_8))
                        .py(px(S_2))
                        .rounded(px(R_8))
                        .bg(palette.overlay())
                        .shadow(palette.elev_float())
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(div().text_color(palette.text()).child(toast.message))
                        .when(toast.can_undo, |el| {
                            el.child(
                                button(
                                    "toast-undo-btn",
                                    "撤销",
                                    Some(LucideIcon::Undo2),
                                    ButtonVariant::Subtle,
                                    ButtonSize::Small,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.fm.undo_last();
                                        cx.notify();
                                    },
                                )),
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
            FmOverlay::HostSortMenu { host } => {
                let current_mode = self.fm.host_sort_mode(*host);
                let host = *host;
                menu_surface(216.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .child(format!("{} · 项目排序", host.label())),
                    )
                    .children(
                        [ProjectSortMode::Recent, ProjectSortMode::Manual]
                            .into_iter()
                            .map(|mode| {
                                menu_row(
                                    format!("host-sort-opt-{}", mode.label()),
                                    mode.label(),
                                    Some(match mode {
                                        ProjectSortMode::Recent => LucideIcon::ArrowUpDown,
                                        ProjectSortMode::Manual => LucideIcon::GripVertical,
                                    }),
                                    current_mode == mode,
                                    None,
                                    &palette,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.fm.set_host_sort_mode(host, mode);
                                        this.fm.overlay = None;
                                        cx.notify();
                                    },
                                ))
                            }),
                    )
                    .into_any_element()
            }
            FmOverlay::ProjectMenu { project_id } => {
                let pid = *project_id;
                let proj = self.fm.host_project_by_id(pid).cloned();
                let (pinned_local, pinned_global, proj_name) = proj
                    .map(|p| (p.pinned_local, p.pinned_global, p.name))
                    .unwrap_or((false, false, String::new()));
                menu_surface(224.0, &palette)
                    .child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_subtle())
                            .truncate()
                            .child(proj_name.clone()),
                    )
                    .child(
                        menu_row(
                            "pm-pin-local",
                            if pinned_local {
                                "取消项目置顶"
                            } else {
                                "置顶到项目顶部"
                            },
                            Some(LucideIcon::Pin),
                            pinned_local,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_pin_local(pid);
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-pin-global",
                            if pinned_global {
                                "从常用取消置顶"
                            } else {
                                "全局置顶到常用"
                            },
                            Some(LucideIcon::Star),
                            pinned_global,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.toggle_project_pin_global(pid);
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-rename",
                            "重命名",
                            Some(LucideIcon::Pencil),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            let mut input = TextFieldState::new("输入新的项目名称");
                            input.value = proj_name.clone();
                            this.fm.overlay = Some(FmOverlay::RenameProjectModal {
                                project_id: pid,
                                input,
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-archive",
                            "归档",
                            Some(LucideIcon::Archive),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.archive_host_project(pid);
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        menu_row(
                            "pm-delete",
                            "删除",
                            Some(LucideIcon::Trash),
                            false,
                            None,
                            &palette,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.delete_host_project(pid);
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .into_any_element()
            }
            FmOverlay::AddProjectModal { host, input } => dialog_surface(DIALOG_W, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(format!("打开项目 · {}", host.label())),
                )
                .child(input.render_box(&palette, true))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "ap-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "ap-ok",
                                "添加项目",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::AddProjectModal { host, input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.add_host_project(host, input.value);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::RenameProjectModal { input, .. } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("重命名项目"),
                )
                .child(input.render_box(&palette, true))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "rp-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "rp-ok",
                                "保存",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::RenameProjectModal { project_id, input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.rename_host_project(project_id, input.value);
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::SortMenu => menu_surface(216.0, &palette)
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
                        menu_row(
                            format!("sort-opt-{}", f.label()),
                            format!("按{}排序", f.label()),
                            None,
                            active,
                            None,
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
            FmOverlay::ViewMenu => menu_surface(216.0, &palette)
                .children(
                    [
                        (ViewMode::Details, LucideIcon::List),
                        (ViewMode::Compact, LucideIcon::TextAlignJustify),
                        (ViewMode::Grid, LucideIcon::LayoutGrid),
                        (ViewMode::Columns, LucideIcon::Columns3),
                        (ViewMode::Tiles, LucideIcon::LayoutList),
                    ]
                    .into_iter()
                    .map(|(m, glyph)| {
                        menu_row(
                            format!("vm-{}", m.label()),
                            m.label(),
                            Some(glyph),
                            prefs.view == m,
                            None,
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
            FmOverlay::SearchOptions => menu_surface(256.0, &palette)
                .child(
                    div()
                        .px(px(S_8))
                        .py(px(S_4))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text_subtle())
                        .child("搜索选项"),
                )
                .child(
                    menu_row(
                        "so-sub",
                        "包含所有子位置",
                        Some(if self.fm.search_include_subfolders {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_include_subfolders,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_include_subfolders = !this.fm.search_include_subfolders;
                        cx.notify();
                    })),
                )
                .child(
                    menu_row(
                        "so-dir",
                        "仅显示文件夹",
                        Some(if self.fm.search_folders_only {
                            LucideIcon::SquareCheck
                        } else {
                            LucideIcon::Square
                        }),
                        self.fm.search_folders_only,
                        None,
                        &palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.search_folders_only = !this.fm.search_folders_only;
                        cx.notify();
                    })),
                )
                .into_any_element(),
            FmOverlay::CommandPalette { input, selected } => {
                let candidates = self.fm.palette_candidates(&input.value);
                let is_cmd = input.value.trim_start().starts_with('>');
                dialog_surface(DIALOG_W_WIDE, &palette)
                    .p(px(S_12))
                    .gap(px(S_8))
                    .child(input.render_box(&palette, true))
                    .child(div().flex().flex_col().gap(px(S_2)).children(
                        candidates.into_iter().enumerate().map(|(i, item)| {
                            let target = item.target.clone();
                            let active = i == *selected;
                            menu_row(
                                format!("pal-item-{i}"),
                                item.label,
                                Some(if is_cmd {
                                    LucideIcon::Settings
                                } else {
                                    LucideIcon::FolderCode
                                }),
                                active,
                                Some(item.hint),
                                &palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.run_palette_target(target.clone(), cx);
                                },
                            ))
                        }),
                    ))
                    .child(
                        div()
                            .pt(px(S_4))
                            .border_t_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("输入 > 切换命令模式")
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(keycap("Enter", &palette))
                                    .child("打开")
                                    .child(keycap("Esc", &palette))
                                    .child("关闭"),
                            ),
                    )
                    .into_any_element()
            }
            FmOverlay::QuickPreview { entry } => dialog_surface(DIALOG_W, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("快速预览 · {}", entry.name)),
                        )
                        .child(
                            icon_button(
                                "qp-close",
                                LucideIcon::X,
                                IconButtonSize::Compact,
                                false,
                                true,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .py(px(S_20))
                        .rounded(px(R_8))
                        .bg(palette.surface())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(render_entry_icon(entry, &palette, 64.0)),
                )
                .child(
                    div()
                        .text_size(px(FS_14))
                        .text_color(palette.text_muted())
                        .child(entry.summary.clone()),
                )
                .into_any_element(),
            FmOverlay::NewFolderModal { input } => dialog_surface(380.0, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .text_size(px(FS_15))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("新建文件夹"),
                )
                .child(input.render_box(&palette, true))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(S_8))
                        .child(
                            button(
                                "nf-cancel",
                                "取消",
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        )
                        .child(
                            button(
                                "nf-ok",
                                "创建",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Regular,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(FmOverlay::NewFolderModal { input }) =
                                    this.fm.overlay.take()
                                {
                                    this.fm.create_mock_folder(Some(input.value));
                                    cx.notify();
                                }
                            })),
                        ),
                )
                .into_any_element(),
            FmOverlay::SettingsModal => dialog_surface(DIALOG_W_WIDE, &palette)
                .p(px(S_20))
                .gap(px(S_16))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_15))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("设置 · 外观与侧栏布局"),
                        )
                        .child(
                            button(
                                "st-close",
                                "完成",
                                None,
                                ButtonVariant::Primary,
                                ButtonSize::Small,
                                &palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.fm.overlay = None;
                                cx.notify();
                            })),
                        ),
                )
                .child(
                    div()
                        .p(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(S_2))
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .child("界面主题"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child("Arke 三套配色方案（Dark / Gray / Light）"),
                                ),
                        )
                        .child(
                            segmented_track(&palette).children(ArkeTheme::ALL.into_iter().map(
                                |t| {
                                    segment_item(
                                        format!("theme-opt-{}", t.label()),
                                        match t {
                                            ArkeTheme::Light => Some(LucideIcon::Sun),
                                            _ => Some(LucideIcon::Moon),
                                        },
                                        Some(t.label()),
                                        self.theme == t,
                                        &palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.set_arke_theme(t, cx);
                                        },
                                    ))
                                },
                            )),
                        ),
                )
                .child(
                    div()
                        .p(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(S_2))
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .child("显示隐藏项目"),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child("快捷键 Ctrl+H 随时切换"),
                                ),
                        )
                        .child(
                            switch("st-hidden-switch", self.fm.show_hidden, &palette).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.fm.show_hidden = !this.fm.show_hidden;
                                    cx.notify();
                                }),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_6))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text_subtle())
                                .child("侧栏区块（显示 / 隐藏 / 上下重排）"),
                        )
                        .children(self.fm.sidebar_sections.iter().enumerate().map(|(i, sec)| {
                            div()
                                .px(px(S_12))
                                .py(px(S_6))
                                .rounded(px(R_8))
                                .bg(palette.card())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(FS_14))
                                        .text_color(palette.text())
                                        .child(sec.id.label()),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(
                                            icon_button(
                                                format!("sec-up-{i}"),
                                                LucideIcon::ChevronUp,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.fm.move_sidebar_section(i, -1);
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            icon_button(
                                                format!("sec-dn-{i}"),
                                                LucideIcon::ChevronDown,
                                                IconButtonSize::Compact,
                                                false,
                                                true,
                                                &palette,
                                            )
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.fm.move_sidebar_section(i, 1);
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .child(
                                            switch(format!("sec-vis-{i}"), sec.visible, &palette)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if let Some(s) =
                                                        this.fm.sidebar_sections.get_mut(i)
                                                    {
                                                        s.visible = !s.visible;
                                                    }
                                                    cx.notify();
                                                })),
                                        ),
                                )
                        })),
                )
                .into_any_element(),
        };

        let is_palette = matches!(overlay, FmOverlay::CommandPalette { .. });
        Some(
            div()
                .id("overlay-backdrop")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .flex_col()
                .items_center()
                .when(is_palette, |el| el.justify_start().pt(px(96.0)))
                .when(!is_palette, |el| el.justify_center())
                .bg(if is_palette {
                    palette.scrim()
                } else {
                    palette.veil()
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.fm.overlay = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .rounded(px(R_12))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(content),
                ),
        )
    }
}

impl Render for ArcPiShell {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = FmPalette::for_arke_theme(self.theme);

        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .ui_font()
            .text_size(px(FS_14))
            .bg(palette.frame())
            .text_color(palette.text())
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
            .on_action(cx.listener(|this, _: &OpenPalette, _, cx| {
                this.open_palette(false, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, _, cx| {
                this.open_palette(true, cx);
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
                    .min_h_0()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .when(self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar_rail(palette, cx))
                    })
                    .when(!self.fm.sidebar_collapsed, |el| {
                        el.child(self.render_sidebar(palette, cx))
                    })
                    .child(self.render_workspace(palette, cx)),
            )
            .when_some(self.render_overlay(palette, cx), |el, ov| el.child(ov))
    }
}
