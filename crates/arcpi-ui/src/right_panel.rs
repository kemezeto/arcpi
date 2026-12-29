use gpui::{canvas, div, prelude::*, px, AnyElement, Context, MouseButton, SharedString, Window};

mod files;
mod launcher;
mod requests;
mod tabs;
mod terminal;
mod terminal_blocks;
pub(crate) mod terminal_canvas;
mod terminal_glyphs;
pub(crate) mod terminal_images;
pub(crate) mod terminal_locate;
pub(crate) mod terminal_pty;
mod web;

pub use files::{render_right_panel_file_menu, render_right_panel_files_menu};
pub use launcher::render_new_tab_menu;
pub use tabs::{render_right_panel_tab_list_menu, render_right_panel_tab_menu};
pub use terminal::{render_terminal_menu, render_terminal_shell_menu};

use requests::render_requests_panel;
use web::render_web_panel;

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
use crate::shell::{ArcPiShell, SidebarRectProbe};
use crate::terminal_text::filter_terminal_output;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_12, R_4, R_8, R_PAPER,
    S_12, S_16, S_2, S_20, S_4, S_6, S_8,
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
        .child(with_tooltip(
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
            "切换终端面板",
            palette,
        ))
        .child(with_tooltip(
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
            "切换文件面板",
            palette,
        ))
        .when(!fm.right_panel.open, |el| {
            el.child(with_tooltip(
                icon_button(
                    format!("{id_prefix}-top-panel"),
                    LucideIcon::PanelRight,
                    IconButtonSize::Medium,
                    false,
                    true,
                    palette,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_right_panel_preserving_tab(cx);
                })),
                "展开右侧工作栏",
                palette,
            ))
        })
}

fn tab_mode_icon(mode: RightPanelMode) -> LucideIcon {
    match mode {
        RightPanelMode::Launcher => LucideIcon::PanelRight,
        RightPanelMode::Files => LucideIcon::Folder,
        RightPanelMode::Apps => LucideIcon::LayoutGrid,
        RightPanelMode::Terminal => LucideIcon::Terminal,
        RightPanelMode::Web => LucideIcon::Globe,
        RightPanelMode::Git => LucideIcon::GitFork,
        RightPanelMode::Artifacts => LucideIcon::Star,
        RightPanelMode::SideChat => LucideIcon::MessageSquare,
        RightPanelMode::Requests => LucideIcon::ChartColumn,
    }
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

/// 为右侧面板图标按钮附加原生 GPUI 悬浮说明。
pub(crate) fn with_tooltip(
    el: gpui::Stateful<gpui::Div>,
    text: &'static str,
    palette: &FmPalette,
) -> gpui::Stateful<gpui::Div> {
    let palette = *palette;
    el.tooltip(move |_window, cx| crate::components::tooltip_view(cx, text, palette))
}

impl ArcPiShell {
    pub(crate) fn right_panel_probe(&self, key: &str) -> SidebarRectProbe {
        self.right_panel_row_probes
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone()
    }

    pub(crate) fn right_panel_probe_canvas(probe: SidebarRectProbe) -> AnyElement {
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

    /// 展开右侧面板并恢复收起前的激活标签（补齐 Git 探测、终端重启与焦点同步）。
    pub(crate) fn open_right_panel_preserving_tab(&mut self, cx: &mut Context<Self>) {
        self.fm.open_right_panel();
        match self.fm.right_panel.active_mode() {
            RightPanelMode::Git => {
                self.spawn_git_probe_if_needed(cx);
            }
            RightPanelMode::Terminal => {
                let pending = self
                    .fm
                    .right_panel
                    .active_tab()
                    .map(|tab| (tab.id, tab.term_auto_started));
                if let Some((tab_id, false)) = pending {
                    self.ensure_right_terminal_started(tab_id, cx);
                }
            }
            _ => {}
        }
        self.fm.right_terminal_focused = self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Terminal;
        cx.notify();
    }

    /// 从启动页或新建标签菜单打开指定右侧模式（统一收口焦点与异步探测）。
    pub(crate) fn open_right_panel_launcher_mode(
        &mut self,
        mode: RightPanelMode,
        cx: &mut Context<Self>,
    ) {
        self.fm.set_right_panel_mode(mode);
        self.right_panel_glide.clear();
        if matches!(self.fm.overlay, Some(FmOverlay::RightPanelNewTabMenu))
            || matches!(self.fm.overlay, Some(FmOverlay::RightPanelTabMenu { .. }))
            || matches!(self.fm.overlay, Some(FmOverlay::RightPanelTabListMenu))
        {
            self.fm.overlay = None;
            self.fm.menu_anchor = None;
        }
        if mode == RightPanelMode::Git {
            self.spawn_git_probe_if_needed(cx);
        }
        if mode == RightPanelMode::Terminal {
            if let Some(tab_id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
                self.ensure_right_terminal_started(tab_id, cx);
            }
        }
        self.fm.right_terminal_focused = mode == RightPanelMode::Terminal;
        cx.notify();
    }

    pub(super) fn right_panel_list_focused(&self) -> bool {
        self.fm.right_panel.open
            && self.fm.right_panel.active_mode() == RightPanelMode::Files
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.list_focused)
    }

    pub(super) fn refresh_active_right_files_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.fm.right_panel.open && self.fm.right_panel.active_mode() == RightPanelMode::Files {
            self.spawn_right_panel_files_refresh(None, cx);
        }
    }
}

/// 聊天右侧拓展面板（多标签页切换/关闭/新建 + 弹簧动画宽度裁剪）。
impl ArcPiShell {
    pub fn render_right_panel(
        &self,
        current_w: Option<f32>,
        fixed_inner_w: Option<f32>,
        git_view: crate::git_panel_ext::GitPanelView<'_>,
        window: &Window,
        palette: &FmPalette,
        cx: &mut Context<ArcPiShell>,
    ) -> impl IntoElement {
        let fm = &self.fm;
        let mode = fm.right_panel.active_mode();
        let body = match mode {
            RightPanelMode::Launcher => self.render_launcher(palette, cx),
            RightPanelMode::Files => self.render_files_browser(window, palette, cx),
            RightPanelMode::Terminal => self.render_terminal_panel(window, palette, cx),
            RightPanelMode::Git => {
                crate::git_panel_ext::render_git_panel(fm, git_view, window, palette, cx)
            }
            RightPanelMode::Web => render_web_panel(fm, window, palette, cx),
            RightPanelMode::Requests => render_requests_panel(fm, palette, cx),
            other => render_placeholder(fm, other, palette),
        };
        let inner = div().h_full().flex().flex_col();
        let inner = match fixed_inner_w {
            Some(w) => inner.w(px(w)),
            None => inner.w_full(),
        };
        let glide = self.right_panel_glide_frame.get();
        let panel = div()
            .relative()
            .h_full()
            .rounded(px(R_PAPER))
            .bg(palette.surface())
            .border_1()
            .border_color(palette.line())
            .overflow_hidden()
            .flex()
            .flex_col();
        let panel = match current_w {
            Some(w) => panel.w(px(w.max(0.0))).flex_none(),
            None => panel.flex_1().min_w_0(),
        };
        panel
            .child(Self::right_panel_probe_canvas(
                self.right_panel_root_probe.clone(),
            ))
            .when(
                matches!(mode, RightPanelMode::Files | RightPanelMode::Git),
                |el| {
                    el.child(crate::glide_fill::render_glide_fill_layer_x(
                        glide.0,
                        glide.1,
                        glide.2,
                        S_8,
                        S_8,
                        palette.wash(),
                    ))
                },
            )
            .child(
                inner
                    .child(self.render_right_panel_header(palette, cx))
                    .child(body),
            )
    }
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
