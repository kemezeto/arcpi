//! 常用会话固定（Arke 风格 3 列瓷砖 + 顶部会话标签拖拽/右键固定到常用 + 磨砂拖拽幽灵）。

use arcpi_contract::SessionId;
use gpui::{
    div, prelude::*, px, rgb, svg, AnyElement, Context, MouseButton, Render, Rgba, SharedString,
    Window,
};
use serde::{Deserialize, Serialize};

use crate::fm_state::FmOverlay;
use crate::icons::agent_icon_path;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, R_8, S_4, S_8, TILE_H, TILE_ICON};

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

fn agent_tint(agent: &str) -> Rgba {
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

/// 渲染 Arke 风格 3 列「常用」会话瓷砖（高 56px，居中 Agent 图标 + 单行截断标题）。
pub fn render_fav_session_tile(
    item: &PinnedFavoriteSession,
    is_active: bool,
    palette: FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let hover_bg = palette.wash();
    let tip = format!("{} · {} · {}", item.title, item.project_name, item.agent);
    let icon_color = if is_active {
        palette.signal()
    } else {
        agent_tint(&item.agent)
    };
    let chat_key_click = item.chat_key.clone();
    let chat_key_menu = item.chat_key.clone();
    let project_name = item.project_name.clone();
    let title_click = item.title.clone();
    let agent_click = item.agent.clone();
    let db_sid = item.db_session_id.clone();

    div()
        .id(SharedString::from(format!("fav-sess-{}", item.chat_key)))
        .tooltip(move |_window, cx| crate::components::tooltip_view(cx, tip.clone(), palette))
        .flex_1()
        .min_w_0()
        .h(px(TILE_H))
        .rounded(px(R_8))
        .px(px(S_4))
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
                .size(px(TILE_ICON))
                .flex_none()
                .text_color(icon_color),
        )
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
                .child(item.title.clone()),
        )
        .into_any_element()
}
