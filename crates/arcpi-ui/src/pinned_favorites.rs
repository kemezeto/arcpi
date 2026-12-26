//! 常用会话固定（Arke 风格 3 列瓷砖 + 顶部会话标签拖拽/右键固定到常用 + 磨砂拖拽幽灵）。

use arcpi_contract::SessionId;
use gpui::{
    div, prelude::*, px, rgb, svg, AnyElement, Context, MouseButton, Render, Rgba, SharedString,
    Window,
};
use serde::{Deserialize, Serialize};

use crate::components::icon;
use crate::fm_state::FmOverlay;
use crate::glide_fill::{FocusGlide, GlideLook};
use crate::icons::{agent_icon_path, LucideIcon};
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, R_8, S_2, S_4, S_8};

/// 单个常用瓷砖名称的最小可用宽度（px，1:1 对齐 Arke `TILE_NAME_MIN`）。
const TILE_NAME_MIN: f32 = 56.0;

/// 响应式常用瓷砖网格布局（1:1 对齐 Arke `TileLayout`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FavTileLayout {
    per_row: usize,
}

impl FavTileLayout {
    pub(crate) const fn per_row(self) -> usize {
        self.per_row
    }

    /// 3 列及以内采用大号瓷砖（56px 高、20px 图标）。
    pub(crate) const fn large(self) -> bool {
        self.per_row <= 3
    }

    pub(crate) const fn tile_height(self) -> f32 {
        if self.large() {
            56.0
        } else {
            48.0
        }
    }

    pub(crate) const fn icon_size(self) -> f32 {
        if self.large() {
            20.0
        } else {
            18.0
        }
    }

    pub(crate) const fn inner_gap(self) -> f32 {
        if self.large() {
            S_4
        } else {
            S_2
        }
    }
}

const fn last_row_fill(count: usize, per_row: usize) -> usize {
    match count % per_row {
        0 => 12,
        left => left * 12 / per_row,
    }
}

fn tile_text_width(list_w: f32, per_row: usize) -> f32 {
    let n = per_row as f32;
    let tile = (list_w - S_4 * (n - 1.0)) / n;
    tile - S_4 * 2.0
}

/// 根据侧栏实际可用宽度 `list_w` 与瓷砖总数 `count` 动态计算每行列数（2 / 3 / 4）。
pub(crate) fn split_fav_tiles(list_w: f32, count: usize) -> FavTileLayout {
    let per_row = match [4, 3]
        .into_iter()
        .find(|&n| tile_text_width(list_w, n) >= TILE_NAME_MIN)
    {
        Some(4) if last_row_fill(count, 3) > last_row_fill(count, 4) => 3,
        Some(n) => n,
        None => 2,
    };
    FavTileLayout { per_row }
}

fn fav_here_look(palette: FmPalette) -> GlideLook {
    GlideLook {
        fill: palette.here_fill(),
        line: Some(palette.here_line()),
        radius: R_8,
    }
}

fn fav_here_layer(palette: FmPalette) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(px(R_8))
        .bg(palette.here_fill())
        .border_1()
        .border_color(palette.here_line())
        .into_any_element()
}

/// 持久化到 `ui_state` 的常用会话条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinnedFavoriteSession {
    pub chat_key: String,
    pub title: String,
    pub agent: String,
    pub project_name: String,
    #[serde(default)]
    pub db_session_id: Option<String>,
}

/// 顶部会话标签拖拽载荷（可拖入左侧栏「常用」区块固定）。
#[derive(Clone, Debug)]
pub(crate) struct DraggedTopTab {
    pub chat_key: String,
    pub title: String,
    pub agent: String,
    pub project_name: String,
    pub db_session_id: Option<String>,
}

impl DraggedTopTab {
    pub(crate) fn from_pinned(item: PinnedFavoriteSession) -> Self {
        Self {
            chat_key: item.chat_key,
            title: item.title,
            agent: item.agent,
            project_name: item.project_name,
            db_session_id: item.db_session_id,
        }
    }

    pub(crate) fn to_pinned(&self) -> PinnedFavoriteSession {
        PinnedFavoriteSession {
            chat_key: self.chat_key.clone(),
            title: self.title.clone(),
            agent: self.agent.clone(),
            project_name: self.project_name.clone(),
            db_session_id: self.db_session_id.clone(),
        }
    }
}

/// 拖拽顶部会话标签时的浮动磨砂胶囊幽灵（对齐 Arke 拖拽手感）。
pub(crate) struct DragTopTabGhost {
    title: SharedString,
    agent: String,
}

impl DragTopTabGhost {
    pub(crate) fn from_dragged(dragged: &DraggedTopTab) -> Self {
        Self {
            title: dragged.title.clone().into(),
            agent: dragged.agent.clone(),
        }
    }
}

pub(crate) fn agent_tint(agent: &str) -> Rgba {
    let lower = agent.to_lowercase();
    if lower.contains("claude") {
        rgb(0xd97757)
    } else if lower.contains("pi") {
        rgb(0xa78bfa)
    } else {
        rgb(0x8b95a5)
    }
}

impl Render for DragTopTabGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let color = agent_tint(&self.agent);
        div()
            .max_w(px(220.0))
            .px(px(S_8 + 2.0))
            .py(px(S_4))
            .rounded(px(R_8))
            .bg(rgb(0x222326))
            .border_1()
            .border_color(color.alpha(0.75))
            .flex()
            .items_center()
            .gap(px(6.0))
            .child(
                svg()
                    .path(agent_icon_path(&self.agent))
                    .size(px(13.0))
                    .flex_none()
                    .text_color(color),
            )
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(FS_12))
                    .text_color(rgb(0xe5e7eb))
                    .child(self.title.clone()),
            )
    }
}

/// 常用项目瓷砖渲染参数。
pub(crate) struct FavProjectTile {
    pub id: String,
    pub label: String,
    pub target_path: String,
    pub icon_color: Rgba,
    pub is_active: bool,
}

/// 渲染 Arke 风格响应式「常用」项目瓷砖（静止轻量卡片 + 激活态 2D 焦点滑行）。
pub(crate) fn render_fav_project_tile(
    tile: FavProjectTile,
    layout: FavTileLayout,
    glide: &FocusGlide,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let FavProjectTile {
        id,
        label,
        target_path,
        icon_color,
        is_active,
    } = tile;
    let nav_target = target_path;
    let wash_strong = palette.wash_strong();
    let text_hi = palette.text();

    div()
        .id(SharedString::from(id))
        .relative()
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .h(px(layout.tile_height()))
        .rounded(px(R_8))
        .px(px(S_2))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(layout.inner_gap()))
        .cursor_pointer()
        .when(is_active, |el| {
            el.when(!glide.moving(), |d| d.child(fav_here_layer(palette)))
                .child(glide.mark(fav_here_look(palette)))
                .text_color(palette.text())
        })
        .when(!is_active, |el| {
            el.bg(palette.card())
                .border_1()
                .border_color(palette.line())
                .text_color(palette.text_muted())
                .hover(move |s| s.bg(wash_strong).text_color(text_hi))
        })
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if *hovered {
                this.sidebar_glide.clear();
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fm.navigate_current(nav_target.clone());
            cx.notify();
        }))
        .child(icon(
            LucideIcon::Folders,
            layout.icon_size(),
            if is_active {
                palette.signal()
            } else {
                icon_color
            },
        ))
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_center()
                .truncate()
                .text_size(px(FS_12))
                .child(label),
        )
        .into_any_element()
}

/// 渲染 Arke 风格响应式「常用」会话瓷砖（静止轻量卡片 + 激活态 2D 焦点滑行）。
pub(crate) fn render_fav_session_tile(
    item: &PinnedFavoriteSession,
    is_active: bool,
    layout: FavTileLayout,
    glide: &FocusGlide,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tip = format!("{} · {} · {}", item.title, item.project_name, item.agent);
    let icon_color = if is_active {
        palette.signal()
    } else {
        agent_tint(&item.agent)
    };
    let wash_strong = palette.wash_strong();
    let text_hi = palette.text();
    let chat_key_click = item.chat_key.clone();
    let chat_key_menu = item.chat_key.clone();
    let project_name = item.project_name.clone();
    let title_click = item.title.clone();
    let agent_click = item.agent.clone();
    let db_sid = item.db_session_id.clone();

    div()
        .id(SharedString::from(format!("fav-sess-{}", item.chat_key)))
        .relative()
        .tooltip(move |_window, cx| crate::components::tooltip_view(cx, tip.clone(), palette))
        .flex_1()
        .min_w_0()
        .overflow_hidden()
        .h(px(layout.tile_height()))
        .rounded(px(R_8))
        .px(px(S_4))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(layout.inner_gap()))
        .cursor_pointer()
        .when(is_active, |el| {
            el.when(!glide.moving(), |d| d.child(fav_here_layer(palette)))
                .child(glide.mark(fav_here_look(palette)))
                .text_color(palette.text())
        })
        .when(!is_active, |el| {
            el.bg(palette.card())
                .border_1()
                .border_color(palette.line())
                .text_color(palette.text_muted())
                .hover(move |s| s.bg(wash_strong).text_color(text_hi))
        })
        .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
            if *hovered {
                this.sidebar_glide.clear();
                cx.notify();
            }
        }))
        .on_click(cx.listener(move |this, _, _, cx| {
            if let Some(raw_sid) = db_sid.as_deref().filter(|s| !s.trim().is_empty()) {
                let sid = SessionId::from_raw(raw_sid);
                this.open_persisted_session(&project_name, &title_click, &agent_click, &sid, cx);
            } else {
                this.open_chat_key(&chat_key_click, cx);
            }
            cx.notify();
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let pos = ev.position;
                this.fm.menu_anchor = Some((f32::from(pos.x), f32::from(pos.y)));
                this.fm.overlay = Some(FmOverlay::FavoriteSessionMenu {
                    chat_key: chat_key_menu.clone(),
                });
                cx.notify();
            }),
        )
        .child(
            svg()
                .path(agent_icon_path(&item.agent))
                .size(px(layout.icon_size()))
                .flex_none()
                .text_color(icon_color),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .text_center()
                .truncate()
                .text_size(px(FS_12))
                .child(item.title.clone()),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fav_tile_layout_adapts_columns_to_sidebar_width() {
        let per_row = |w: f32, count: usize| split_fav_tiles(w, count).per_row();
        // 默认侧栏可用宽度（约 228px）：3 列大号瓷砖
        assert_eq!(per_row(228.0, 6), 3);
        assert_eq!(per_row(228.0, 8), 3);
        assert!(split_fav_tiles(228.0, 6).large());
        // 拉宽侧栏（>= 268px）：4 列放得下时优先填满末行
        assert_eq!(per_row(284.0, 8), 4);
        assert!(!split_fav_tiles(284.0, 8).large());
        assert_eq!(per_row(284.0, 6), 3);
        assert_eq!(per_row(364.0, 7), 4);
        assert_eq!(per_row(364.0, 9), 3);
        assert_eq!(per_row(364.0, 12), 4);
        // 拉窄侧栏：回落 2 列
        assert_eq!(per_row(170.0, 8), 2);
        assert!(split_fav_tiles(170.0, 8).large());
    }
}
