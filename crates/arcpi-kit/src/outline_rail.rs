//! 通用左侧大纲导航轨组件（零业务依赖，可复用于长对话、文档与日志视图）。
//!
//! - 双密度自适应（`Full` 34px / `Compact` 22px，窄屏与分屏贴边不挡字）；
//! - 锚定鼠标原地展开间距（`5px` 静息 → `10px` 展开）+ 超长列表均匀分桶；
//! - `150ms` 悬停延迟开窗 + `220ms` 离开防抖收起（杜绝滑过误弹与斜移关窗）；
//! - 悬浮列表接入 `glide_fill::GlideFillState` 共享弹簧滑块高亮。

use std::time::Duration;

use gpui::{
    div, point, prelude::*, px, AnyElement, Context, ScrollEvent, ScrollHandle, SharedString,
    Window,
};

use crate::glide_fill::{render_glide_fill_layer, GlideFillState};
use crate::motion::{fisheye_weight, SpringSpec, SpringValue};
use crate::theme::{FmPalette, FS_13, FS_14, R_8, R_FULL, S_12, S_2, S_6, S_8};

pub const LIST_OPEN_DELAY: Duration = Duration::from_millis(150);
pub const LIST_CLOSE_DELAY: Duration = Duration::from_millis(220);

pub const REST_PITCH: f32 = 8.0;
pub const OPEN_PITCH: f32 = 13.0;
pub const TICK_PITCH: f32 = 10.0;
pub const LIST_ROW_H: f32 = 32.0;

/// 将大纲条目标题折叠为干净单行（消除换行/制表/多余空白导致的垂直溢出重叠）。
pub fn sanitize_outline_label(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineItem {
    pub label: String,
    pub meta: String,
    pub target_idx: usize,
}

/// 宿主视图实现的最小回调接口（解耦具体业务 Shell）。
pub trait OutlineRailHost: 'static {
    fn outline_state_mut(&mut self) -> &mut OutlineRailState;
    fn on_outline_hover(&mut self, scope: &str, item_idx: Option<usize>, open: bool);
    fn on_outline_select(&mut self, scope: &str, item_idx: usize, target_idx: usize);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RailDensity {
    Full,
    Compact,
}

impl RailDensity {
    pub fn rail_width(self) -> f32 {
        match self {
            Self::Full => 34.0,
            Self::Compact => 22.0,
        }
    }
}

/// 运行期大纲导航轨状态（防抖定时器令牌 + 刻度展开弹簧 + 悬浮列表共享滑块 + 平滑滚动）。
#[derive(Debug, Clone)]
pub struct OutlineRailState {
    pub glide: GlideFillState,
    pub spread: SpringValue,
    pub rail_hovered: bool,
    pub card_hovered: bool,
    pub hover_seq: u64,
    pub card_visible: bool,
    pub scroll_handle: ScrollHandle,
    pub scroll_spring: SpringValue,
}

impl Default for OutlineRailState {
    fn default() -> Self {
        Self::new()
    }
}

impl OutlineRailState {
    pub fn new() -> Self {
        Self {
            glide: GlideFillState::new(),
            spread: SpringValue::new(0.0, SpringSpec::SNAPPY),
            rail_hovered: false,
            card_hovered: false,
            hover_seq: 0,
            card_visible: false,
            scroll_handle: ScrollHandle::new(),
            scroll_spring: SpringValue::new(0.0, SpringSpec::SCROLL),
        }
    }

    /// 立即收起弹框并清理悬停态，同时使所有在途防抖定时器失效。
    pub fn reset_closed(&mut self) {
        self.hover_seq = self.hover_seq.wrapping_add(1);
        self.rail_hovered = false;
        self.card_hovered = false;
        self.card_visible = false;
        self.glide.clear();
        self.spread.snap_to(0.0);
    }

    /// 处理弹框滚轮增量：触控板返回 `Some(next_y)` 直写偏移；鼠标滚轮更新弹簧目标返回 `None`。
    pub fn apply_scroll_delta(&mut self, dy: f32, precise: bool, max_y: f32) -> Option<f32> {
        if max_y <= 0.0 || dy.abs() < 0.01 {
            return None;
        }
        if precise {
            let cur_y = f32::from(self.scroll_handle.offset().y);
            let next_y = (cur_y + dy).clamp(-max_y, 0.0);
            self.scroll_spring.snap_to(next_y);
            return Some(next_y);
        }
        if !self.scroll_spring.is_animating() {
            let cur_y = f32::from(self.scroll_handle.offset().y).clamp(-max_y, 0.0);
            self.scroll_spring.snap_to(cur_y);
        }
        let next_target = (self.scroll_spring.target + dy * 1.15).clamp(-max_y, 0.0);
        self.scroll_spring.set_target(next_target);
        None
    }

    /// 每帧推进弹框平滑滚动弹簧并与 `ScrollHandle` 同步。
    pub fn tick_scroll(&mut self, window: &mut Window) {
        let max_y = f32::from(self.scroll_handle.max_offset().y).max(0.0);
        if max_y <= 0.0 {
            self.scroll_spring.snap_to(0.0);
            return;
        }
        if self.scroll_spring.is_animating() {
            let clamped_target = self.scroll_spring.target.clamp(-max_y, 0.0);
            self.scroll_spring.target = clamped_target;
            let next_y = self.scroll_spring.tick(window).clamp(-max_y, 0.0);
            self.scroll_handle.set_offset(point(px(0.0), px(next_y)));
        } else {
            let cur_y = f32::from(self.scroll_handle.offset().y).clamp(-max_y, 0.0);
            self.scroll_spring.snap_to(cur_y);
        }
    }
}

/// 立即关闭大纲弹框并通知宿主复位悬停状态。
pub fn close_outline_immediately<V: OutlineRailHost>(host: &mut V, scope: &str) {
    host.outline_state_mut().reset_closed();
    host.on_outline_hover(scope, None, false);
}

/// 按视口可用高度计算最多绘制的刻度数（展开总高不超过视口一半）。
pub fn dash_count(messages: usize, viewport_h: f32) -> usize {
    if messages == 0 {
        return 0;
    }
    let fit = ((viewport_h * 0.5 + OPEN_PITCH - 2.0) / OPEN_PITCH).floor() as isize;
    messages.min(fit.max(1) as usize)
}

/// 将消息下标均匀映射到刻度桶下标。
pub fn dash_of(msg_idx: usize, messages: usize, dashes: usize) -> usize {
    if messages == 0 || dashes == 0 {
        return 0;
    }
    if messages <= dashes {
        msg_idx.min(dashes - 1)
    } else {
        ((msg_idx.min(messages - 1) * dashes) / messages).min(dashes - 1)
    }
}

/// 将刻度桶下标反向映射到代表消息下标（居中取代表）。
pub fn message_for_dash(dash_idx: usize, messages: usize, dashes: usize) -> usize {
    if messages == 0 || dashes == 0 {
        return 0;
    }
    if messages <= dashes {
        dash_idx.min(messages - 1)
    } else {
        (((dash_idx.min(dashes - 1) as f32 + 0.5) / dashes as f32) * messages as f32)
            .floor()
            .clamp(0.0, (messages - 1) as f32) as usize
    }
}

/// 围绕 `anchor` 原地展开的刻度纵向中心偏移（静息 `5px`，展开 `10px`）。
pub fn dash_offset(index: usize, dashes: usize, anchor: Option<usize>) -> f32 {
    let rest = |i: usize| (i as f32 - (dashes.saturating_sub(1)) as f32 * 0.5) * REST_PITCH;
    match anchor {
        None => rest(index),
        Some(a) => rest(a) + (index as f32 - a as f32) * OPEN_PITCH,
    }
}

/// 将连续的消息域波峰中心映射到刻度桶坐标系，确保分桶长对话的鱼眼波峰与鼠标严格对齐。
pub fn dash_wave_center(wave_msg_center: f32, total_msgs: usize, dashes: usize) -> f32 {
    if total_msgs == 0 || dashes == 0 {
        return 0.0;
    }
    if total_msgs <= dashes {
        wave_msg_center.clamp(0.0, (dashes - 1) as f32)
    } else {
        ((wave_msg_center / total_msgs as f32) * dashes as f32).clamp(0.0, (dashes - 1) as f32)
    }
}

/// 计算单根刻度线连续平滑长度（按双密度 + 连续高斯鱼眼曲线插值，静息时无残留鼓包）。
pub fn dash_length(
    density: RailDensity,
    spread_t: f32,
    distance: Option<f32>,
    is_active: bool,
) -> f32 {
    let (rest, active_min, open_base, peak) = match density {
        RailDensity::Full => (8.0, 14.0, 9.0, 22.0),
        RailDensity::Compact => (6.0, 11.0, 7.0, 16.0),
    };
    let s = spread_t.clamp(0.0, 1.0);
    let base = rest + (open_base - rest) * s;
    let base = if is_active {
        base.max(active_min)
    } else {
        base
    };
    if let Some(d) = distance {
        let wave = fisheye_weight(d, 1.8);
        base + (peak - base) * wave * s
    } else {
        base
    }
}

/// 触发带 `150ms` 延迟的大纲卡片打开请求（刻度立即丝滑展开，仅弹窗防划过误弹）。
pub fn schedule_outline_open<V: OutlineRailHost>(
    host: &mut V,
    scope: String,
    item_idx: usize,
    cx: &mut Context<V>,
) {
    host.on_outline_hover(&scope, Some(item_idx), true);
    let seq = {
        let state = host.outline_state_mut();
        state.rail_hovered = true;
        state.spread.set_target(1.0);
        state.hover_seq = state.hover_seq.wrapping_add(1);
        if state.card_visible {
            cx.notify();
            return;
        }
        state.hover_seq
    };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(LIST_OPEN_DELAY).await;
        let _ = this.update(cx, |s, cx| {
            let state = s.outline_state_mut();
            if state.hover_seq == seq {
                state.card_visible = true;
                cx.notify();
            }
        });
    })
    .detach();
    cx.notify();
}

/// 触发带 `220ms` 滞回的大纲卡片关闭请求（方便鼠标斜线移入弹框）。
pub fn schedule_outline_close<V: OutlineRailHost>(
    host: &mut V,
    scope: String,
    cx: &mut Context<V>,
) {
    let seq = {
        let state = host.outline_state_mut();
        state.hover_seq = state.hover_seq.wrapping_add(1);
        state.glide.clear();
        state.hover_seq
    };
    cx.spawn(async move |this, cx| {
        cx.background_executor().timer(LIST_CLOSE_DELAY).await;
        let _ = this.update(cx, |s, cx| {
            let state = s.outline_state_mut();
            if state.hover_seq == seq && !state.rail_hovered && !state.card_hovered {
                state.spread.set_target(0.0);
                state.card_visible = false;
                s.on_outline_hover(&scope, None, false);
                cx.notify();
            }
        });
    })
    .detach();
}

pub struct OutlineRailProps<'a> {
    pub scope: &'a str,
    pub items: Vec<OutlineItem>,
    pub active_idx: usize,
    pub hover_idx: Option<usize>,
    pub open: bool,
    pub wave_center: f32,
    pub spread_t: f32,
    pub open_t: f32,
    pub glide: (f32, f32, f32),
    pub compact: bool,
    pub viewport_h: f32,
    pub hit_counts: Option<&'a [usize]>,
    pub scroll_handle: &'a ScrollHandle,
}

/// 渲染通用左侧大纲导航轨与共享滑块悬浮列表。
pub fn render_outline_rail<V: OutlineRailHost>(
    props: OutlineRailProps<'_>,
    palette: &FmPalette,
    cx: &mut Context<V>,
) -> AnyElement {
    let total_msgs = props.items.len();
    if total_msgs == 0 {
        return div().into_any_element();
    }

    let density = if props.compact {
        RailDensity::Compact
    } else {
        RailDensity::Full
    };
    let dashes = dash_count(total_msgs, props.viewport_h.max(360.0));
    let active_msg = props.active_idx.min(total_msgs - 1);
    let active_dash = dash_of(active_msg, total_msgs, dashes);
    let hover_dash = props.hover_idx.map(|m| dash_of(m, total_msgs, dashes));
    let nav_hover_strength = props.open_t.clamp(0.0, 1.0);
    let spread_strength = props.spread_t.clamp(0.0, 1.0);
    let show_card = props.open_t > 0.01;
    let rail_w = density.rail_width();
    let wave_dash = dash_wave_center(props.wave_center, total_msgs, dashes);
    let rail_h = (dashes as f32 * TICK_PITCH + 16.0).max(28.0);
    let scope = props.scope.to_owned();
    let scope_ruler_hov = scope.clone();
    let scope_card_hov = scope.clone();
    let (glide_y, glide_h, glide_a) = props.glide;

    div()
        .id("kit-outline-zone")
        .absolute()
        .left(px(2.0))
        .top(px(28.0))
        .bottom(px(148.0))
        .flex()
        .items_center()
        .gap(px(S_8))
        .child(
            div()
                .id("kit-outline-ruler")
                .relative()
                .w(px(rail_w))
                .h(px(rail_h))
                .pl(px(if props.compact { 3.0 } else { 5.0 }))
                .flex()
                .flex_col()
                .justify_center()
                .occlude()
                .on_hover(cx.listener(move |this: &mut V, hovered: &bool, _, cx| {
                    if *hovered {
                        let state = this.outline_state_mut();
                        state.rail_hovered = true;
                        state.hover_seq = state.hover_seq.wrapping_add(1);
                        state.spread.set_target(1.0);
                        cx.notify();
                    } else {
                        let should_close = {
                            let state = this.outline_state_mut();
                            state.rail_hovered = false;
                            !state.card_hovered
                        };
                        if should_close {
                            schedule_outline_close(this, scope_ruler_hov.clone(), cx);
                        }
                    }
                }))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .children((0..dashes).map(|i| {
                    let dist = (i as f32 - wave_dash).abs();
                    let wave = fisheye_weight(dist, 1.8);
                    let is_active = i == active_dash;
                    let is_hover = hover_dash == Some(i);
                    let mapped_turn = message_for_dash(i, total_msgs, dashes);
                    let hit_count = props
                        .hit_counts
                        .and_then(|hc| hc.get(mapped_turn).copied())
                        .unwrap_or(0);
                    let has_hit = hit_count > 0;
                    let mut w = dash_length(density, spread_strength, Some(dist), is_active);
                    if has_hit && spread_strength < 0.1 {
                        let base_len = dash_length(density, 0.0, None, false);
                        let bonus = (hit_count.min(4) as f32) * 3.0;
                        w = w.max((base_len + 4.0 + bonus).min(24.0));
                    }
                    let h = 1.2
                        + 1.15 * wave * spread_strength
                        + if is_active || has_hit { 0.55 } else { 0.0 };
                    let bar_color =
                        if is_active || (spread_strength > 0.08 && (is_hover || wave > 0.78)) {
                            palette.text()
                        } else if has_hit {
                            palette.signal()
                        } else if spread_strength > 0.1 && wave > 0.35 {
                            palette.text_muted()
                        } else {
                            palette.line_strong()
                        };
                    let target_idx = props
                        .items
                        .get(mapped_turn)
                        .map(|c| c.target_idx)
                        .unwrap_or(0);
                    let scope_hov = scope.clone();
                    let scope_clk = scope.clone();
                    div()
                        .id(SharedString::from(format!("kit-outline-tick-{i}")))
                        .w_full()
                        .h(px(TICK_PITCH))
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .on_hover(cx.listener(move |this: &mut V, hovered: &bool, _, cx| {
                            if *hovered {
                                schedule_outline_open(this, scope_hov.clone(), mapped_turn, cx);
                            }
                        }))
                        .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                            this.on_outline_select(&scope_clk, mapped_turn, target_idx);
                            cx.notify();
                        }))
                        .child(div().w(px(w)).h(px(h)).rounded(px(R_FULL)).bg(bar_color))
                })),
        )
        .when(show_card, |el| {
            let hover_turn = props.hover_idx.map(|t| t.min(total_msgs - 1));
            let card = div()
                .id("kit-outline-card")
                .relative()
                .left(px(-10.0 * (1.0 - nav_hover_strength)))
                .opacity(nav_hover_strength)
                .w(px(300.0))
                .rounded(px(12.0))
                .bg(palette.overlay())
                .border_1()
                .border_color(palette.line_strong())
                .shadow(palette.elev_menu())
                .occlude()
                .on_hover(cx.listener(move |this: &mut V, hovered: &bool, _, cx| {
                    if *hovered {
                        let state = this.outline_state_mut();
                        state.card_hovered = true;
                        state.hover_seq = state.hover_seq.wrapping_add(1);
                        state.card_visible = true;
                        state.spread.set_target(1.0);
                        cx.notify();
                    } else {
                        let should_close = {
                            let state = this.outline_state_mut();
                            state.card_hovered = false;
                            state.glide.clear();
                            !state.rail_hovered
                        };
                        cx.notify();
                        if should_close {
                            schedule_outline_close(this, scope_card_hov.clone(), cx);
                        }
                    }
                }))
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .id("kit-outline-card-scroll")
                        .track_scroll(props.scroll_handle)
                        .relative()
                        .w_full()
                        .max_h(px(380.0))
                        .p(px(S_6))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .on_scroll(cx.listener(
                            |this: &mut V, ev: &ScrollEvent, window: &mut Window, cx| {
                                cx.stop_propagation();
                                let dy = f32::from(ev.delta.pixel_delta(window.line_height()).y);
                                let state = this.outline_state_mut();
                                let max_y = f32::from(state.scroll_handle.max_offset().y).max(0.0);
                                if let Some(next_y) =
                                    state.apply_scroll_delta(dy, ev.delta.precise(), max_y)
                                {
                                    state.scroll_handle.set_offset(point(px(0.0), px(next_y)));
                                    cx.notify();
                                } else if dy.abs() >= 0.01 && max_y > 0.0 {
                                    cx.notify();
                                }
                            },
                        ))
                        .on_hover(cx.listener(|this: &mut V, hovered: &bool, _, cx| {
                            if !*hovered {
                                this.outline_state_mut().glide.clear();
                                cx.notify();
                            }
                        }))
                        .child(render_glide_fill_layer(
                            glide_y,
                            glide_h,
                            glide_a,
                            S_6,
                            palette.wash_strong(),
                        ))
                        .children(props.items.into_iter().enumerate().map(|(idx, item)| {
                            let is_current = idx == active_msg;
                            let highlighted = hover_turn.unwrap_or(active_msg) == idx;
                            let scope_row_hov = scope.clone();
                            let scope_pick = scope.clone();
                            let row_top = S_6 + idx as f32 * (LIST_ROW_H + S_2);
                            let glide_key = format!("kit-outline-row-{idx}");
                            let target_idx = item.target_idx;
                            div()
                                .id(SharedString::from(format!("kit-outline-item-{idx}")))
                                .h(px(LIST_ROW_H))
                                .px(px(S_12))
                                .rounded(px(R_8))
                                .bg(if is_current && glide_a < 0.05 {
                                    palette.wash_strong()
                                } else {
                                    palette.clear().into()
                                })
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_between()
                                .gap(px(S_12))
                                .overflow_hidden()
                                .cursor_pointer()
                                .on_hover(cx.listener(
                                    move |this: &mut V, hovered: &bool, _, cx| {
                                        if *hovered {
                                            this.on_outline_hover(&scope_row_hov, Some(idx), true);
                                            let state = this.outline_state_mut();
                                            state.hover_seq = state.hover_seq.wrapping_add(1);
                                            state.card_visible = true;
                                            state.glide.point_at(
                                                glide_key.clone(),
                                                row_top,
                                                LIST_ROW_H,
                                            );
                                            cx.notify();
                                        }
                                    },
                                ))
                                .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                                    this.on_outline_select(&scope_pick, idx, target_idx);
                                    close_outline_immediately(this, &scope_pick);
                                    cx.notify();
                                }))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_14))
                                        .text_color(if highlighted || is_current {
                                            palette.text()
                                        } else {
                                            palette.text_muted()
                                        })
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(sanitize_outline_label(&item.label)),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_13))
                                        .text_color(palette.text_subtle())
                                        .child(item.meta),
                                )
                        })),
                );
            el.child(card)
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dash_bucketing_stays_within_half_viewport_and_maps_bidirectionally() {
        assert_eq!(dash_count(0, 800.0), 0);
        assert_eq!(dash_count(5, 800.0), 5);
        let capped = dash_count(200, 600.0);
        assert!(capped > 0 && capped <= 31);

        assert_eq!(dash_of(0, 200, capped), 0);
        assert_eq!(dash_of(199, 200, capped), capped - 1);
        assert_eq!(message_for_dash(0, 5, 5), 0);
        assert_eq!(message_for_dash(4, 5, 5), 4);
        assert!(message_for_dash(capped - 1, 200, capped) >= 190);
    }

    #[test]
    fn dash_offset_anchors_hovered_tick_and_lengths_respect_density() {
        let rest_2 = dash_offset(2, 5, None);
        let open_2 = dash_offset(2, 5, Some(2));
        assert!((rest_2 - open_2).abs() < 1e-4);
        assert!((dash_offset(3, 5, Some(2)) - open_2 - OPEN_PITCH).abs() < 1e-4);

        assert!(
            dash_length(RailDensity::Full, 1.0, Some(0.0), false)
                > dash_length(RailDensity::Full, 1.0, Some(0.6), false)
        );
        assert!(
            dash_length(RailDensity::Full, 1.0, Some(0.0), false)
                > dash_length(RailDensity::Compact, 1.0, Some(0.0), false)
        );
        assert_eq!(dash_length(RailDensity::Full, 0.0, None, true), 14.0);
        assert_eq!(dash_length(RailDensity::Compact, 0.0, None, true), 11.0);
        // 静息态（spread_t = 0.0）不允许有任何鱼眼鼓包残留
        assert_eq!(dash_length(RailDensity::Full, 0.0, Some(0.0), false), 8.0);
        assert_eq!(
            dash_length(RailDensity::Compact, 0.0, Some(0.0), false),
            6.0
        );
        // 消息域波峰中心正确映射到刻度桶域
        assert_eq!(dash_wave_center(3.0, 5, 5), 3.0);
        assert!((dash_wave_center(50.0, 100, 20) - 10.0).abs() < 1e-4);
        assert!((dash_wave_center(120.0, 100, 20) - 19.0).abs() < 1e-4);
    }

    #[test]
    fn sanitize_outline_label_collapses_newlines_and_whitespace() {
        assert_eq!(
            sanitize_outline_label("  第一行\r\n  第二行\t\t第三行  "),
            "第一行 第二行 第三行"
        );
        assert_eq!(sanitize_outline_label("单行标题"), "单行标题");
        assert_eq!(sanitize_outline_label(" \n\t "), "");
    }

    #[test]
    fn outline_scroll_delta_clamps_and_reset_closed_clears_state() {
        let mut state = OutlineRailState::new();
        // 内容不足一屏或微小增量不触发滚动
        assert_eq!(state.apply_scroll_delta(-100.0, false, 0.0), None);
        assert_eq!(state.apply_scroll_delta(0.001, true, 200.0), None);

        // 普通鼠标滚轮按 1.15 倍率更新弹簧目标并钳制在 [-max_y, 0]
        assert_eq!(state.apply_scroll_delta(-100.0, false, 200.0), None);
        assert!((state.scroll_spring.target - (-115.0)).abs() < 1e-3);
        assert!(state.scroll_spring.is_animating());
        assert_eq!(state.apply_scroll_delta(-500.0, false, 200.0), None);
        assert_eq!(state.scroll_spring.target, -200.0);

        // 高精度触控板直写钳制值
        assert_eq!(state.apply_scroll_delta(500.0, true, 200.0), Some(0.0));
        assert_eq!(state.scroll_spring.target, 0.0);
        assert_eq!(state.apply_scroll_delta(-250.0, true, 200.0), Some(-200.0));

        // reset_closed 彻底复位悬停/弹框态并使旧定时器 seq 失效
        let prev_seq = state.hover_seq;
        state.rail_hovered = true;
        state.card_hovered = true;
        state.card_visible = true;
        state.spread.set_target(1.0);
        state.reset_closed();
        assert!(state.hover_seq > prev_seq);
        assert!(!state.rail_hovered);
        assert!(!state.card_hovered);
        assert!(!state.card_visible);
        assert_eq!(state.spread.value, 0.0);
    }
}
