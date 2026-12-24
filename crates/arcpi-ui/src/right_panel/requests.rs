use super::*;
use gpui::ClipboardItem;

fn format_request_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.2}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}K", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

fn format_latency(ms: u64) -> String {
    if ms < 1000 {
        format!("{ms}ms")
    } else {
        format!("{:.2}s", ms as f64 / 1000.0)
    }
}

/// 右侧「请求」标签：实时展示当前会话每次请求的 Token 明细、延迟与费用估算。
pub(super) fn render_requests_panel(
    fm: &FmState,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let tab_key = fm.active_tab().chat_key().to_owned();
    let expanded_id = fm
        .right_panel
        .active_tab()
        .and_then(|tab| tab.requests_expanded.clone());
    let Some(thread) = fm.chat_threads.get(&tab_key) else {
        return div()
            .flex_1()
            .min_h_0()
            .w_full()
            .p(px(S_20))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(S_8))
            .child(icon(LucideIcon::ChartColumn, 24.0, palette.text_subtle()))
            .child(
                div()
                    .text_size(px(FS_13))
                    .text_color(palette.text_subtle())
                    .child("当前没有活跃会话的请求计量"),
            )
            .into_any_element();
    };
    let tel = &thread.telemetry;
    let total_input = tel
        .total_input_tokens
        .saturating_add(tel.total_cache_read)
        .saturating_add(tel.total_cache_creation);
    let cost_label = tel
        .total_cost_microusd
        .map(|micro| format!("≈ US${:.2}", micro as f64 / 1_000_000.0))
        .unwrap_or_else(|| "—".to_owned());
    let summary_text = format!(
        "当前会话请求计量\n最近 {} 次请求\n累计输入 {} · 输出 {} · 缓存读 {} · 缓存写 {}\n估算费用 {}",
        tel.recent_requests.len(),
        format_request_tokens(total_input),
        format_request_tokens(tel.total_output_tokens),
        format_request_tokens(tel.total_cache_read),
        format_request_tokens(tel.total_cache_creation),
        cost_label
    );
    let json_text = serde_json::to_string_pretty(&tel.recent_requests).unwrap_or_default();
    let summary_chip = |label: String, value: String| {
        div()
            .flex_1()
            .min_w_0()
            .p(px(S_8))
            .rounded(px(R_8))
            .bg(palette.wash())
            .flex()
            .flex_col()
            .gap(px(S_2))
            .child(
                div()
                    .text_size(px(FS_11))
                    .text_color(palette.text_subtle())
                    .child(label),
            )
            .child(
                div()
                    .ui_font()
                    .text_size(px(FS_13))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .truncate()
                    .child(value),
            )
    };
    let summary = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_6))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(format!(
                    "当前会话 · 最近 {} 次请求",
                    tel.recent_requests.len()
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(S_4))
                .child(summary_chip(
                    "累计输入".to_owned(),
                    format_request_tokens(total_input),
                ))
                .child(summary_chip(
                    "累计输出".to_owned(),
                    format_request_tokens(tel.total_output_tokens),
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(S_4))
                .child(summary_chip(
                    "缓存读".to_owned(),
                    format_request_tokens(tel.total_cache_read),
                ))
                .child(summary_chip(
                    "缓存写".to_owned(),
                    format_request_tokens(tel.total_cache_creation),
                ))
                .child(summary_chip("估算费用".to_owned(), cost_label.clone())),
        );

    let rows: Vec<AnyElement> = tel
        .recent_requests
        .iter()
        .enumerate()
        .map(|(i, req)| {
            let input_total = req
                .input_tokens
                .saturating_add(req.cache_read_tokens)
                .saturating_add(req.cache_creation_tokens);
            let ts = req
                .timestamp
                .as_deref()
                .and_then(|s| {
                    s.split('T')
                        .nth(1)
                        .map(|t| t.chars().take(8).collect::<String>())
                })
                .or_else(|| req.timestamp.clone())
                .unwrap_or_else(|| format!("#{}", tel.recent_requests.len().saturating_sub(i)));
            let is_expanded = expanded_id.as_deref() == Some(req.request_id.as_str());
            let req_id = req.request_id.clone();
            let latency = req.duration_ms.map(format_latency);
            let first_token = req.first_token_ms.map(format_latency);
            let card_id = SharedString::from(format!("rp-req-card-{i}"));
            let mut card = div()
                .id(card_id)
                .w_full()
                .p(px(S_8))
                .rounded(px(R_8))
                .bg(palette.card())
                .border_1()
                .border_color(if is_expanded {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .flex()
                .flex_col()
                .gap(px(S_2))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                        tab.requests_expanded = if is_expanded {
                            None
                        } else {
                            Some(req_id.clone())
                        };
                    }
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_6))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(S_4))
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .truncate()
                                        .child(
                                            req.model
                                                .clone()
                                                .unwrap_or_else(|| "模型未知".to_owned()),
                                        ),
                                )
                                .when_some(latency.clone(), |el, lat| {
                                    el.child(
                                        div()
                                            .flex_none()
                                            .px(px(S_4))
                                            .py(px(1.0))
                                            .rounded(px(R_4))
                                            .bg(palette.wash())
                                            .text_size(px(FS_11))
                                            .text_color(palette.text_subtle())
                                            .child(lat),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(ts),
                        ),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .ui_font()
                        .child(format!(
                            "入 {} · 缓存 {} · 出 {}",
                            format_request_tokens(input_total),
                            format_request_tokens(req.cache_read_tokens),
                            format_request_tokens(req.output_tokens)
                        )),
                );
            if is_expanded {
                card = card.child(
                    div()
                        .mt(px(S_4))
                        .pt(px(S_6))
                        .border_t_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(format!("请求 ID：{}", req.request_id)),
                        )
                        .child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(format!(
                                    "输入 {} · 缓存读 {} · 缓存写 {} · 输出 {}",
                                    format_request_tokens(req.input_tokens),
                                    format_request_tokens(req.cache_read_tokens),
                                    format_request_tokens(req.cache_creation_tokens),
                                    format_request_tokens(req.output_tokens)
                                )),
                        )
                        .when_some(first_token.clone(), |el, ft| {
                            el.child(
                                div()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child(format!("首字耗时：{ft}")),
                            )
                        })
                        .when(latency.is_none() && first_token.is_none(), |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child("该记录来自历史日志，暂无延迟数据"),
                            )
                        }),
                );
            }
            card.into_any_element()
        })
        .collect();

    div()
        .flex_1()
        .min_h_0()
        .w_full()
        .p(px(S_12))
        .flex()
        .flex_col()
        .gap(px(S_8))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child("汇总当前会话的每次请求 Token、缓存命中与估算费用（来自 Agent 返回的真实 usage）"),
        )
        .child(summary)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_4))
                .child(
                    button(
                        "rp-req-copy-summary",
                        "复制汇总",
                        None,
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(summary_text.clone()));
                        this.fm.toast = Some(ToastNotice {
                            message: "已复制请求汇总".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "rp-req-copy-json",
                        "复制 JSON",
                        None,
                        ButtonVariant::Quiet,
                        ButtonSize::Small,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(json_text.clone()));
                        this.fm.toast = Some(ToastNotice {
                            message: "已复制请求明细 JSON".to_owned(),
                            can_undo: false,
                        });
                        cx.notify();
                    })),
                ),
        )
        .child(
            div()
                .id("rp-requests-list")
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .when(rows.is_empty(), |el| {
                    el.child(
                        div()
                            .p(px(S_12))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .text_size(px(FS_12))
                            .text_color(palette.text_subtle())
                            .child("暂无单次请求记录；完成一次回复后这里会显示明细。"),
                    )
                })
                .children(rows),
        )
        .into_any_element()
}
