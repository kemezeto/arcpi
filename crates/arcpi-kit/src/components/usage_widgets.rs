//! 通用数据可视化与用量看板组件（零业务依赖，可复用于独立页、设置页与摘要卡片）。

use gpui::{div, prelude::*, px, relative, AnyElement, Rgba, SharedString};

use crate::components::{badge, badge_tinted, empty_state, linear_progress_colored, BadgeTone};
use crate::icons::LucideIcon;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FS_14, FS_24, FW_STRONG, R_12, R_4, R_8, R_FULL,
    S_12, S_16, S_2, S_4, S_6, S_8,
};

/// 归一化构成比例数组（保证非零分项有最小可见占比且总和不超过 `1.0`）。
pub fn normalize_segment_ratios(values: &[u64]) -> Vec<f32> {
    let total: u64 = values.iter().copied().sum();
    if total == 0 {
        return vec![0.0; values.len()];
    }
    let min_visible = 0.025_f32;
    let total_f = total as f32;
    let mut ratios: Vec<f32> = values
        .iter()
        .map(|&v| {
            if v == 0 {
                0.0
            } else {
                (v as f32 / total_f).max(min_visible)
            }
        })
        .collect();
    let sum: f32 = ratios.iter().sum();
    if sum > 1.0 {
        for r in &mut ratios {
            if *r > 0.0 {
                *r /= sum;
            }
        }
    }
    ratios
}

/// 计算单条进度条的归一化比例 `0.0..=1.0`。
pub fn compute_proportional_ratio(value: f64, max_value: f64) -> f32 {
    if !value.is_finite() || value <= 0.0 || !max_value.is_finite() || max_value <= 0.0 {
        return 0.0;
    }
    (value / max_value).clamp(0.0, 1.0) as f32
}

/// 计算趋势图 Y 轴三条参考刻度 `(max, mid, 0.0)`。
pub fn compute_trend_axis_ticks(max_val: f64) -> (f64, f64, f64) {
    let safe_max = if max_val.is_finite() && max_val > 0.0 {
        max_val
    } else {
        1.0
    };
    (safe_max, safe_max * 0.5, 0.0)
}

/// 计算趋势图摘要：`(日均, 活跃天数)`。
pub fn compute_trend_summary(values: &[f64]) -> (f64, usize) {
    let active_days = values.iter().filter(|&&v| v.is_finite() && v > 0.0).count();
    if active_days == 0 {
        return (0.0, 0);
    }
    let sum: f64 = values
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .sum();
    (sum / active_days as f64, active_days)
}

/// Elevated `R_12` 数据看板卡片容器。
pub fn metric_surface_card(palette: &FmPalette) -> gpui::Div {
    div()
        .rounded(px(R_12))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .shadow(palette.elev_1())
}

/// KPI 概览卡片纯展示属性。
pub struct KpiCardProps {
    pub label: SharedString,
    pub value: SharedString,
    pub unit: Option<SharedString>,
    /// 右上角语义胶囊徽章 `(文本, 色调)`。
    pub pill: Option<(SharedString, BadgeTone)>,
    /// 可选内嵌可视化槽位（如构成条或迷你比例条）。
    pub body: Option<AnyElement>,
    pub footer: SharedString,
}

/// 渲染美化后的 KPI 概览卡片（`R_12` + 顶部标签/语义徽章 + `FS_24` 等宽数字 + 底部说明）。
pub fn metric_kpi_card(props: KpiCardProps, palette: &FmPalette) -> AnyElement {
    metric_surface_card(palette)
        .flex_1()
        .min_w(px(192.0))
        .p(px(S_16))
        .flex()
        .flex_col()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_8))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child(props.label),
                        )
                        .when_some(props.pill, |el, (pill_text, tone)| {
                            el.child(badge(pill_text, tone, palette))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(S_4))
                        .child(
                            div()
                                .ui_font()
                                .text_size(px(FS_24))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .truncate()
                                .child(props.value),
                        )
                        .when_some(props.unit, |el, unit| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(unit),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .when_some(props.body, |el, node| el.child(node))
                .child(
                    div()
                        .ui_font()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(props.footer),
                ),
        )
        .into_any_element()
}

/// 构成占比条的单个分项。
#[derive(Debug, Clone)]
pub struct CompositionSegment {
    pub label: SharedString,
    pub value: u64,
    pub value_label: Option<SharedString>,
    pub color: Rgba,
}

/// 渲染纯色带圆角多段比例条（无图例）。
pub fn composition_bar(
    segments: &[CompositionSegment],
    height_px: f32,
    palette: &FmPalette,
) -> AnyElement {
    let values: Vec<u64> = segments.iter().map(|s| s.value).collect();
    let ratios = normalize_segment_ratios(&values);
    div()
        .w_full()
        .h(px(height_px))
        .rounded(px(R_FULL))
        .bg(palette.wash_strong())
        .overflow_hidden()
        .flex()
        .gap(px(1.5))
        .children(
            segments
                .iter()
                .zip(ratios)
                .filter(|(seg, ratio)| seg.value > 0 && *ratio > 0.0)
                .map(|(seg, ratio)| div().h_full().flex_basis(relative(ratio)).bg(seg.color)),
        )
        .into_any_element()
}

/// 渲染 `6px` 圆角多段占比条 + 底部彩点图例。
pub fn composition_bar_with_legend(
    segments: &[CompositionSegment],
    palette: &FmPalette,
) -> AnyElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(composition_bar(segments, 6.0, palette))
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(S_8))
                .gap_y(px(S_2))
                .children(segments.iter().map(|seg| {
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_4))
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(seg.color))
                        .child(seg.label.clone())
                        .when_some(seg.value_label.clone(), |el, val| {
                            el.child(div().ui_font().text_color(palette.text_muted()).child(val))
                        })
                })),
        )
        .into_any_element()
}

/// 趋势图图例项。
#[derive(Debug, Clone)]
pub struct TrendLegendItem {
    pub label: SharedString,
    pub color: Rgba,
}

/// 堆叠柱状图单柱分段（从底向上依次绘制）。
#[derive(Debug, Clone)]
pub struct TrendStackSegment {
    pub value: f64,
    pub color: Rgba,
}

/// 堆叠柱状图单日数据。
#[derive(Debug, Clone)]
pub struct TrendBarDatum {
    pub x_label: SharedString,
    pub total: f64,
    pub tooltip: SharedString,
    pub segments: Vec<TrendStackSegment>,
}

/// 堆叠趋势图卡片属性。
pub struct StackedTrendChartProps {
    pub title: SharedString,
    pub subtitle: Option<SharedString>,
    pub legend: Vec<TrendLegendItem>,
    pub bars: Vec<TrendBarDatum>,
    pub max_tick_label: SharedString,
    pub mid_tick_label: SharedString,
    pub zero_tick_label: SharedString,
    pub footer_items: Vec<(SharedString, SharedString)>,
    pub empty_title: SharedString,
    pub empty_subtitle: SharedString,
}

/// 渲染堆叠趋势柱状图卡片（含 Y 轴刻度、3 条水平参考线、悬浮提示与底部摘要）。
pub fn stacked_trend_chart_card(props: StackedTrendChartProps, palette: &FmPalette) -> AnyElement {
    let chart_h = 148.0_f32;
    let axis_w = 48.0_f32;
    let max_val = props
        .bars
        .iter()
        .map(|b| b.total)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let wash = palette.wash();
    let line = palette.line();
    let line_strong = palette.line_strong();

    metric_surface_card(palette)
        .w_full()
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
        // 顶部标题与图例
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child(props.title),
                        )
                        .when_some(props.subtitle, |el, sub| {
                            el.child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .child(sub),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .children(props.legend.into_iter().map(|item| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(div().size(px(7.0)).rounded(px(R_FULL)).bg(item.color))
                                .child(item.label)
                        })),
                ),
        )
        // 空态
        .when(props.bars.is_empty(), |el| {
            el.child(empty_state(
                Some(LucideIcon::ChartColumn),
                props.empty_title,
                Some(props.empty_subtitle),
                palette,
            ))
        })
        // 坐标系与堆叠柱
        .when(!props.bars.is_empty(), |el| {
            let bar_count = props.bars.len();
            let pal = *palette;
            el.child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(S_6))
                    .child(
                        div()
                            .w_full()
                            .h(px(chart_h))
                            .flex()
                            .items_stretch()
                            .gap(px(S_8))
                            // Y 轴刻度列
                            .child(
                                div()
                                    .w(px(axis_w))
                                    .flex_none()
                                    .h_full()
                                    .ui_font()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .flex()
                                    .flex_col()
                                    .justify_between()
                                    .items_end()
                                    .child(props.max_tick_label)
                                    .child(props.mid_tick_label)
                                    .child(props.zero_tick_label),
                            )
                            // 绘图区：3 条参考线 + 堆叠柱
                            .child(
                                div()
                                    .relative()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    // 顶参考线（max）
                                    .child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(1.0))
                                            .bg(line),
                                    )
                                    // 中参考线（50%）
                                    .child(
                                        div()
                                            .absolute()
                                            .top(px(chart_h * 0.5))
                                            .left_0()
                                            .right_0()
                                            .h(px(1.0))
                                            .bg(line),
                                    )
                                    // 底基线（0）
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom_0()
                                            .left_0()
                                            .right_0()
                                            .h(px(1.0))
                                            .bg(line_strong),
                                    )
                                    // 堆叠柱列
                                    .child(
                                        div()
                                            .relative()
                                            .w_full()
                                            .h_full()
                                            .flex()
                                            .items_end()
                                            .gap(px(if bar_count > 20 { S_2 } else { S_4 }))
                                            .children(props.bars.iter().enumerate().map(
                                                |(idx, bar)| {
                                                    let total_h = ((bar.total / max_val) as f32
                                                        * (chart_h - 4.0))
                                                        .max(if bar.total > 0.0 {
                                                            4.0
                                                        } else {
                                                            0.0
                                                        });
                                                    let seg_sum: f64 = bar
                                                        .segments
                                                        .iter()
                                                        .map(|s| s.value.max(0.0))
                                                        .sum();
                                                    let safe_sum = seg_sum.max(1.0);
                                                    let tip = bar.tooltip.clone();
                                                    div()
                                                        .id(SharedString::from(format!(
                                                            "usage-trend-bar-{idx}"
                                                        )))
                                                        .tooltip(move |_w, cx| {
                                                            crate::components::tooltip_view(
                                                                cx,
                                                                tip.clone(),
                                                                pal,
                                                            )
                                                        })
                                                        .flex_1()
                                                        .min_w_0()
                                                        .h_full()
                                                        .rounded_t(px(R_4))
                                                        .hover(move |s| s.bg(wash))
                                                        .flex()
                                                        .flex_col()
                                                        .items_center()
                                                        .justify_end()
                                                        .child(
                                                            div()
                                                                .w_full()
                                                                .max_w(px(30.0))
                                                                .h(px(total_h))
                                                                .rounded_t(px(R_4))
                                                                .overflow_hidden()
                                                                .flex()
                                                                .flex_col()
                                                                .justify_end()
                                                                .children(
                                                                    bar.segments
                                                                        .iter()
                                                                        .rev()
                                                                        .filter(|s| s.value > 0.0)
                                                                        .map(|s| {
                                                                            let sh = (total_h
                                                                                * (s.value
                                                                                    / safe_sum)
                                                                                    as f32)
                                                                                .max(1.0);
                                                                            div()
                                                                                .w_full()
                                                                                .h(px(sh))
                                                                                .bg(s.color)
                                                                        }),
                                                                ),
                                                        )
                                                },
                                            )),
                                    ),
                            ),
                    )
                    // X 轴日期标签行
                    .child(
                        div()
                            .w_full()
                            .pl(px(axis_w + S_8))
                            .flex()
                            .items_center()
                            .gap(px(if bar_count > 20 { S_2 } else { S_4 }))
                            .children(props.bars.iter().map(|bar| {
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h(px(14.0))
                                    .flex()
                                    .justify_center()
                                    .ui_font()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .truncate()
                                    .child(bar.x_label.clone())
                            })),
                    ),
            )
        })
        // 底部摘要条
        .when(!props.footer_items.is_empty(), |el| {
            el.child(div().h(px(1.0)).w_full().bg(palette.line()))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_16))
                        .children(props.footer_items.into_iter().map(|(label, val)| {
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .child(div().text_color(palette.text_subtle()).child(label))
                                .child(
                                    div()
                                        .ui_font()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(val),
                                )
                        })),
                )
        })
        .into_any_element()
}

/// 排行榜明细行属性。
pub struct BreakdownRankRowProps {
    pub rank: usize,
    pub title: SharedString,
    pub subtitle: SharedString,
    pub dot_color: Rgba,
    /// 可选紧凑语义徽章（如缓存命中率）。
    pub note_badge: Option<(SharedString, Rgba)>,
    pub primary_value: SharedString,
    pub aux_value: SharedString,
    /// `0.0..=1.0` 比例条占比。
    pub ratio: f32,
    pub bar_color: Rgba,
}

/// 渲染排名明细行（序号 + 彩点/标题/副标题 + 右对齐主辅数值 + `4px` 比例条）。
pub fn breakdown_rank_row(props: BreakdownRankRowProps, palette: &FmPalette) -> AnyElement {
    let rank_label = format!("{:02}", props.rank);
    let rank_fg = if props.rank <= 3 {
        palette.text_muted()
    } else {
        palette.text_subtle()
    };
    let wash = palette.wash();

    div()
        .w_full()
        .px(px(S_8))
        .py(px(S_6))
        .rounded(px(R_8))
        .hover(move |s| s.bg(wash))
        .flex()
        .items_start()
        .gap(px(S_12))
        // 序号列
        .child(
            div()
                .w(px(22.0))
                .pt(px(2.0))
                .flex_none()
                .ui_font()
                .text_size(px(FS_11))
                .font_weight(FW_STRONG)
                .text_color(rank_fg)
                .child(rank_label),
        )
        // 主内容 + 比例条
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S_6))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_12))
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .size(px(7.0))
                                        .flex_none()
                                        .rounded(px(R_FULL))
                                        .bg(props.dot_color),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(props.title),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .truncate()
                                        .child(props.subtitle),
                                )
                                .when_some(props.note_badge, |el, (text, color)| {
                                    el.child(badge_tinted(text, color))
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .flex()
                                .items_baseline()
                                .gap(px(S_8))
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(props.primary_value),
                                )
                                .child(
                                    div()
                                        .ui_font()
                                        .text_size(px(FS_11))
                                        .text_color(palette.text_subtle())
                                        .child(props.aux_value),
                                ),
                        ),
                )
                .child(linear_progress_colored(
                    props.ratio,
                    4.0,
                    palette.wash_strong(),
                    props.bar_color,
                )),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_segment_ratios_handles_zero_and_tiny_segments() {
        assert_eq!(normalize_segment_ratios(&[0, 0, 0]), vec![0.0, 0.0, 0.0]);
        let r = normalize_segment_ratios(&[1_000, 1, 0, 500]);
        assert!(r[0] > r[3]);
        assert!(r[1] >= 0.02);
        assert_eq!(r[2], 0.0);
        let sum: f32 = r.iter().sum();
        assert!(sum <= 1.0001);
    }

    #[test]
    fn trend_helpers_compute_ticks_summary_and_ratios() {
        assert_eq!(compute_trend_axis_ticks(0.0), (1.0, 0.5, 0.0));
        assert_eq!(compute_trend_axis_ticks(120.0), (120.0, 60.0, 0.0));

        assert_eq!(compute_trend_summary(&[]), (0.0, 0));
        assert_eq!(compute_trend_summary(&[0.0, 0.0]), (0.0, 0));
        let (avg, active) = compute_trend_summary(&[0.0, 10.0, 20.0, 0.0, 30.0]);
        assert_eq!(active, 3);
        assert!((avg - 20.0).abs() < 1e-6);

        assert_eq!(compute_proportional_ratio(0.0, 10.0), 0.0);
        assert_eq!(compute_proportional_ratio(5.0, 0.0), 0.0);
        assert!((compute_proportional_ratio(25.0, 100.0) - 0.25).abs() < 1e-6);
        assert_eq!(compute_proportional_ratio(200.0, 100.0), 1.0);
    }
}
