//! 设置页「用量统计」真实看板（借鉴 Kettu `account-usage.ts`，直接汇总当前已加载/落库会话的 Token 与分布）。

use std::collections::BTreeMap;

use gpui::{div, prelude::*, px, AnyElement};

use crate::components::card;
use crate::fm_state::{ChatMessageItem, FmState};
use crate::theme::{
    FmPalette, FS_12, FS_13, FS_14, FS_20, FW_STRONG, R_FULL, S_12, S_16, S_4, S_6,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentUsageRow {
    pub agent: String,
    pub sessions: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageSnapshot {
    pub total_sessions: usize,
    pub total_turns: usize,
    pub total_input_tokens: u64,
    pub total_output_tokens: u64,
    pub by_agent: Vec<AgentUsageRow>,
}

/// 从 `Assistant.meta` 文案中提取 `输入 N / 输出 M token`（兼容历史与实时流式格式）。
pub fn parse_meta_tokens(meta: &str) -> (u64, u64) {
    let parse_after = |label: &str| -> u64 {
        let Some(pos) = meta.find(label) else {
            return 0;
        };
        let rest = &meta[pos + label.len()..];
        let digits: String = rest
            .trim_start()
            .chars()
            .take_while(|c| c.is_ascii_digit())
            .collect();
        digits.parse::<u64>().unwrap_or(0)
    };
    (parse_after("输入"), parse_after("输出"))
}

pub fn format_token_count(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}K", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

/// 汇总当前 `FmState` 中全部会话的真实 Token 与回合数。
pub fn compute_usage_snapshot(fm: &FmState) -> UsageSnapshot {
    let mut snap = UsageSnapshot::default();
    let mut agent_map: BTreeMap<String, AgentUsageRow> = BTreeMap::new();

    for thread in fm.chat_threads.values() {
        snap.total_sessions += 1;
        let agent = if thread.agent_label.trim().is_empty() {
            "Claude Code".to_owned()
        } else {
            thread.agent_label.clone()
        };
        let entry = agent_map
            .entry(agent.clone())
            .or_insert_with(|| AgentUsageRow {
                agent,
                sessions: 0,
                input_tokens: 0,
                output_tokens: 0,
            });
        entry.sessions += 1;

        for item in &thread.items {
            if let ChatMessageItem::Assistant { meta, .. } = item {
                snap.total_turns += 1;
                let (inp, out) = parse_meta_tokens(meta);
                snap.total_input_tokens += inp;
                snap.total_output_tokens += out;
                entry.input_tokens += inp;
                entry.output_tokens += out;
            }
        }
    }

    let mut rows: Vec<AgentUsageRow> = agent_map.into_values().collect();
    rows.sort_by(|a, b| {
        let ta = a.input_tokens + a.output_tokens;
        let tb = b.input_tokens + b.output_tokens;
        tb.cmp(&ta)
    });
    snap.by_agent = rows;
    snap
}

fn stat_tile(label: &str, value: String, palette: &FmPalette) -> AnyElement {
    card(palette)
        .flex_1()
        .min_w(px(140.0))
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_4))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(label.to_owned()),
        )
        .child(
            div()
                .text_size(px(FS_20))
                .font_weight(FW_STRONG)
                .text_color(palette.text())
                .child(value),
        )
        .into_any_element()
}

/// 渲染设置页真实「用量统计」看板。
pub fn render_usage_dashboard(fm: &FmState, palette: &FmPalette) -> AnyElement {
    let snap = compute_usage_snapshot(fm);
    let max_agent_total = snap
        .by_agent
        .iter()
        .map(|r| r.input_tokens + r.output_tokens)
        .max()
        .unwrap_or(1)
        .max(1);

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .w_full()
                .flex()
                .gap(px(S_12))
                .child(stat_tile(
                    "已加载会话",
                    snap.total_sessions.to_string(),
                    palette,
                ))
                .child(stat_tile(
                    "总输入 Token",
                    format_token_count(snap.total_input_tokens),
                    palette,
                ))
                .child(stat_tile(
                    "总输出 Token",
                    format_token_count(snap.total_output_tokens),
                    palette,
                )),
        )
        .child(
            card(palette)
                .w_full()
                .p(px(S_16))
                .flex()
                .flex_col()
                .gap(px(S_12))
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("按 Agent 统计"),
                )
                .when(snap.by_agent.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(FS_13))
                            .text_color(palette.text_subtle())
                            .child("暂无已统计的会话 Token 数据，完成一轮对话后自动汇总。"),
                    )
                })
                .children(snap.by_agent.into_iter().map(|row| {
                    let total = row.input_tokens + row.output_tokens;
                    let ratio = (total as f32 / max_agent_total as f32).clamp(0.0, 1.0);
                    let bar_color = palette.agent_color(&row.agent);
                    div()
                        .w_full()
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(FS_13))
                                .child(
                                    div()
                                        .text_color(palette.text())
                                        .child(format!("{}（{} 会话）", row.agent, row.sessions)),
                                )
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!(
                                            "入 {} / 出 {}",
                                            format_token_count(row.input_tokens),
                                            format_token_count(row.output_tokens)
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.0))
                                .rounded(px(R_FULL))
                                .bg(palette.wash_strong())
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(gpui::relative(ratio))
                                        .rounded(px(R_FULL))
                                        .bg(bar_color),
                                ),
                        )
                })),
        )
        .child(
            div()
                .px(px(S_6))
                .text_size(px(FS_12))
                .text_color(palette.text_subtle())
                .child(format!(
                    "累计已加载 {} 轮助手回复 · 数据来源于本地 SQLite 已持久化会话元数据",
                    snap.total_turns
                )),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::ChatThread;

    #[test]
    fn parses_meta_tokens_and_aggregates_by_agent() {
        assert_eq!(
            parse_meta_tokens("刚刚 · 输入 16204 / 输出 640 token"),
            (16204, 640)
        );
        assert_eq!(parse_meta_tokens("刚刚 · 已完成"), (0, 0));
        assert_eq!(format_token_count(500), "500");
        assert_eq!(format_token_count(16204), "16.2K");
        assert_eq!(format_token_count(2_500_000), "2.50M");

        let mut fm = FmState::new();
        let mut thread = ChatThread::sample_for("hello");
        thread.agent_label = "Claude Code".to_owned();
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![(false, "ok".to_owned())],
            meta: "刚刚 · 输入 120 / 输出 45 token".to_owned(),
            changes: None,
        });
        fm.chat_threads.insert("s1".to_owned(), thread);
        let snap = compute_usage_snapshot(&fm);
        assert_eq!(snap.total_sessions, 1);
        assert_eq!(snap.total_input_tokens, 120);
        assert_eq!(snap.total_output_tokens, 45);
    }
}
