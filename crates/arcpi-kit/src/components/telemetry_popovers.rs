//! 通用会话计量弹窗组件：输出速度卡片与上下文占用卡片（零业务依赖）。

use gpui::{canvas, div, point, prelude::*, px, rgb, AnyElement, PathBuilder, Rgba, SharedString};

use crate::components::circular_progress_ring;
use crate::components::model_picker::popover_badge;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FS_24, FW_STRONG, R_12, R_8, R_FULL, S_12,
    S_2, S_4, S_6, S_8,
};

/// 归一化速度柱平均线高度（`0.0..=1.0`）。
pub fn normalized_avg_ratio(values: &[u8]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    let max_val = values.iter().copied().max().unwrap_or(1).max(1) as f32;
    let avg = values.iter().map(|v| *v as f32).sum::<f32>() / values.len() as f32;
    (avg / max_val).clamp(0.06, 0.94)
}

/// 速度弹窗纯展示属性。
#[derive(Debug, Clone)]
pub struct SpeedPopoverProps {
    pub tok_per_sec: u32,
    /// 最近采样柱高（最多 12 个；空时显示基线占位）。
    pub bars: Vec<u8>,
    pub turn_basis: SharedString,
    pub last_req_label: SharedString,
    pub wait_label: SharedString,
    pub gen_label: SharedString,
    /// 生成时长占总耗时比例 `0.0..=1.0`；无有效耗时时为 `None`。
    pub gen_ratio: Option<f32>,
    pub session_avg_label: SharedString,
}

/// 渲染「输出速度」统计弹窗（统一整体口径 + 12 槽柱状图 + 首字等待/生成拆分条 + 会话均速）。
pub fn speed_popover_card(props: SpeedPopoverProps, palette: &FmPalette) -> AnyElement {
    let bar_soft = if palette.is_dark {
        rgb(0x3f546b)
    } else {
        rgb(0xc6d4e3)
    };
    let bar_strong = if palette.is_dark {
        rgb(0x60a5fa)
    } else {
        rgb(0x2f6090)
    };
    let amber = if palette.is_dark {
        rgb(0xd49a4a)
    } else {
        rgb(0xb88435)
    };
    let ref_line_color = palette.text_subtle();
    let chart_h: f32 = 54.0;
    let slot_count = 12usize;
    let bar_count = props.bars.len().min(slot_count);
    let empty_slots = slot_count.saturating_sub(bar_count);
    let max_bar = props.bars.iter().copied().max().unwrap_or(1).max(1) as f32;
    let show_avg_line = bar_count >= 2;
    let avg_ratio = normalized_avg_ratio(&props.bars);
    let bar_samples = &props.bars[props.bars.len().saturating_sub(slot_count)..];
    let gen_bar_w = props
        .gen_ratio
        .map(|r| (276.0_f32 * r.clamp(0.03, 0.97)).max(6.0))
        .unwrap_or(0.0);

    div()
        .w(px(316.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .p(px(16.0))
        .flex()
        .flex_col()
        .gap(px(S_12))
        // 标题行 + 统计口径标签
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("输出速度"),
                )
                .child(popover_badge("含首字等待", palette.text_subtle(), palette)),
        )
        // 主指标与采样依据
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(S_6))
                        .child(
                            div()
                                .ui_font()
                                .text_size(px(FS_24))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(format!("{}", props.tok_per_sec)),
                        )
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .child("tok/s"),
                        ),
                )
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(props.turn_basis),
                ),
        )
        // 12 槽柱状图（凹陷背景衬托，空槽位极细基线，最新采样高亮）
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(chart_h + 14.0))
                        .px(px(10.0))
                        .py(px(S_6))
                        .rounded(px(R_8))
                        .bg(palette.surface())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_end()
                        .gap(px(5.0))
                        .children((0..empty_slots).map(|_| {
                            div()
                                .flex_1()
                                .h(px(2.5))
                                .rounded(px(R_FULL))
                                .bg(palette.line_strong())
                        }))
                        .children(bar_samples.iter().enumerate().map(|(i, h)| {
                            let is_last = i + 1 == bar_samples.len();
                            let bh = ((*h as f32 / max_bar) * chart_h).max(5.0);
                            div()
                                .flex_1()
                                .h(px(bh))
                                .rounded_t(px(3.0))
                                .rounded_b(px(1.0))
                                .bg(if is_last { bar_strong } else { bar_soft })
                        }))
                        .when(show_avg_line, |el| {
                            el.child(
                                canvas(
                                    move |_b, _w, _cx| avg_ratio,
                                    move |bounds, ratio, window, _cx| {
                                        let y = f32::from(bounds.origin.y)
                                            + 6.0
                                            + (f32::from(bounds.size.height) - 12.0)
                                                * (1.0 - ratio);
                                        let mut line = PathBuilder::stroke(px(1.0))
                                            .dash_array(&[px(3.0), px(3.0)]);
                                        line.move_to(point(bounds.origin.x + px(6.0), px(y)));
                                        line.line_to(point(
                                            bounds.origin.x + bounds.size.width - px(6.0),
                                            px(y),
                                        ));
                                        if let Ok(path) = line.build() {
                                            window.paint_path(path, ref_line_color);
                                        }
                                    },
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(format!("最近 {bar_count}/{slot_count} 次有效采样"))
                        .when(show_avg_line, |el| el.child("虚线：本轮均速")),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 最近一次请求（TTFT vs 生成拆分）
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_12))
                        .child(
                            div()
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("最近一次请求"),
                        )
                        .child(
                            div()
                                .ui_font()
                                .text_color(palette.text_subtle())
                                .child(props.last_req_label),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.0))
                        .rounded(px(R_FULL))
                        .overflow_hidden()
                        .bg(palette.wash_strong())
                        .flex()
                        .gap(px(2.0))
                        .when(props.gen_ratio.is_some(), |el| {
                            el.child(div().flex_1().h_full().bg(amber))
                                .child(div().w(px(gen_bar_w)).flex_none().h_full().bg(bar_strong))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(S_6))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(amber))
                                        .child(
                                            div().text_color(palette.text_muted()).child("首字"),
                                        ),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(props.wait_label),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .px(px(10.0))
                                .py(px(S_6))
                                .rounded(px(R_8))
                                .bg(palette.surface())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_12))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_4))
                                        .child(
                                            div().size(px(6.0)).rounded(px(R_FULL)).bg(bar_strong),
                                        )
                                        .child(
                                            div().text_color(palette.text_muted()).child("生成"),
                                        ),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(props.gen_label),
                                ),
                        ),
                ),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 本会话均速与计算口径
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_13))
                        .child(div().text_color(palette.text_muted()).child("本会话均速"))
                        .child(
                            div()
                                .ui_font()
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(props.session_avg_label),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child("口径：输出 token ÷ 总耗时（≥50 tok · ≥0.5s）"),
                ),
        )
        .into_any_element()
}

/// 上下文进度条中的单个分项。
#[derive(Debug, Clone)]
pub struct ContextSegment {
    pub label: &'static str,
    pub color: Rgba,
    /// 占总上下文窗口的百分比 `0.0..=100.0`。
    pub share_pct: f32,
    pub value_label: SharedString,
}

/// 上下文弹窗纯展示属性。
pub struct ContextPopoverProps {
    pub pct: u8,
    pub used_label: SharedString,
    pub model_badge_icon: &'static str,
    pub model_badge_color: Rgba,
    pub model_badge_label: SharedString,
    pub segments: Vec<ContextSegment>,
    pub detail_toggle: AnyElement,
    pub detail_drawer: Option<AnyElement>,
    pub sess_head: SharedString,
    pub sess_in: SharedString,
    pub sess_out: SharedString,
    pub sess_cache: SharedString,
    pub last_head: SharedString,
    pub last_in: SharedString,
    pub last_out: SharedString,
    pub last_cache: SharedString,
    pub footer_row: AnyElement,
}

fn context_summary_box(
    title: &'static str,
    head: SharedString,
    col_in: SharedString,
    col_out: SharedString,
    col_cache: SharedString,
    palette: &FmPalette,
) -> AnyElement {
    div()
        .w_full()
        .p(px(10.0))
        .rounded(px(R_8))
        .bg(palette.surface())
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(FS_13))
                .child(
                    div()
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(title),
                )
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .child(head),
                ),
        )
        .child(
            div()
                .ui_font()
                .flex()
                .items_center()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(div().flex_1().child(col_in))
                .child(div().flex_1().flex().justify_center().child(col_out))
                .child(div().flex_1().flex().justify_end().child(col_cache)),
        )
        .into_any_element()
}

/// 渲染「上下文占用」统计弹窗（等比多段条 + 进度环 + 可展开细分 + 会话/单次汇总）。
pub fn context_popover_card(props: ContextPopoverProps, palette: &FmPalette) -> AnyElement {
    let ring_color = if props.pct >= 90 {
        palette.danger
    } else if props.pct >= 70 {
        palette.warning
    } else {
        palette.signal()
    };
    let inner_bar_w: f32 = 328.0;

    div()
        .w(px(356.0))
        .rounded(px(R_12))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        .overflow_hidden()
        .child(
            div()
                .p(px(14.0))
                .flex()
                .flex_col()
                .gap(px(S_12))
                // 标题 + 当前模型徽章
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("上下文"),
                        )
                        .child(
                            div()
                                .px(px(S_8))
                                .py(px(3.0))
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .border_1()
                                .border_color(palette.line())
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(
                                    gpui::svg()
                                        .path(props.model_badge_icon)
                                        .size(px(12.0))
                                        .flex_none()
                                        .text_color(props.model_badge_color),
                                )
                                .child(
                                    div()
                                        .max_w(px(196.0))
                                        .truncate()
                                        .child(props.model_badge_label),
                                ),
                        ),
                )
                // 与真实 context_window 严格等比的多段占用条（剩余空间保留底轨）
                .child(
                    div()
                        .w_full()
                        .h(px(7.0))
                        .rounded(px(R_FULL))
                        .bg(palette.wash_strong())
                        .overflow_hidden()
                        .flex()
                        .gap(px(1.5))
                        .children(
                            props
                                .segments
                                .iter()
                                .filter(|s| s.share_pct > 0.1)
                                .map(|s| {
                                    let seg_w = ((s.share_pct / 100.0) * inner_bar_w).max(3.0);
                                    div().w(px(seg_w)).flex_none().h_full().bg(s.color)
                                }),
                        ),
                )
                // 进度环 + 占比 + 详情折叠开关
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(FS_13))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(circular_progress_ring(
                                    props.pct,
                                    16.0,
                                    2.0,
                                    palette.line_strong(),
                                    ring_color,
                                ))
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(format!("{}%", props.pct)),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!("· {}", props.used_label)),
                                ),
                        )
                        .child(props.detail_toggle),
                )
                // 可展开细分抽屉
                .when_some(props.detail_drawer, |el, drawer| el.child(drawer))
                // 高占用预警提示
                .when(props.pct >= 70, |el| {
                    el.child(
                        div()
                            .px(px(S_8))
                            .py(px(S_4))
                            .rounded(px(R_8))
                            .bg(ring_color.alpha(0.12))
                            .text_size(px(FS_11))
                            .text_color(ring_color)
                            .child(if props.pct >= 90 {
                                "上下文接近上限，建议立即执行 /compact 压缩"
                            } else {
                                "上下文占用较高，可考虑适时执行 /compact"
                            }),
                    )
                }),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        // 本会话 / 上次请求汇总卡
        .child(
            div()
                .p(px(12.0))
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(context_summary_box(
                    "本会话",
                    props.sess_head,
                    props.sess_in,
                    props.sess_out,
                    props.sess_cache,
                    palette,
                ))
                .child(context_summary_box(
                    "上次请求",
                    props.last_head,
                    props.last_in,
                    props.last_out,
                    props.last_cache,
                    palette,
                )),
        )
        .child(div().h(px(1.0)).w_full().bg(palette.line()))
        .child(props.footer_row)
        .into_any_element()
}
