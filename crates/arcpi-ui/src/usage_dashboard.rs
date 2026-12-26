//! 用量看板（对齐 Kettu `usage-page.tsx`：支持本机/WSL 多 Agent 日志扫描、API 费用与缓存节省、
//! 每日堆叠趋势柱状图与 按模型/按项目/按 Agent 明细钻取）。

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_core::{estimate_record_cost_usd, timestamp_ms_to_day_key, UsageRecord, UsageScanResult};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::{card, empty_state, icon, linear_progress_colored};
use crate::fm_state::{ChatMessageItem, FmState};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_11, FS_12, FS_13, FS_14, FS_20, FS_24, FW_STRONG, R_4, R_8, R_FULL, S_12, S_16,
    S_2, S_20, S_4, S_6, S_8,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageRange {
    Today,
    Days7,
    #[default]
    Days30,
    All,
}

impl UsageRange {
    pub const ALL: [Self; 4] = [Self::Today, Self::Days7, Self::Days30, Self::All];

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "今天",
            Self::Days7 => "7 天",
            Self::Days30 => "30 天",
            Self::All => "全部",
        }
    }

    fn window_ms(self) -> Option<i64> {
        match self {
            Self::Today => Some(86_400_000),
            Self::Days7 => Some(7 * 86_400_000),
            Self::Days30 => Some(30 * 86_400_000),
            Self::All => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageMetric {
    #[default]
    Tokens,
    Requests,
    Cost,
}

impl UsageMetric {
    pub const ALL: [Self; 3] = [Self::Tokens, Self::Requests, Self::Cost];

    pub fn label(self) -> &'static str {
        match self {
            Self::Tokens => "Token",
            Self::Requests => "请求数",
            Self::Cost => "费用",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageAgentFilter {
    #[default]
    All,
    Claude,
    Codex,
    Pi,
}

impl UsageAgentFilter {
    pub const ALL: [Self; 4] = [Self::All, Self::Claude, Self::Codex, Self::Pi];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "全部",
            Self::Claude => "Claude",
            Self::Codex => "Codex",
            Self::Pi => "Pi",
        }
    }

    fn matches(self, agent: &str) -> bool {
        let lower = agent.to_ascii_lowercase();
        match self {
            Self::All => true,
            Self::Claude => lower.contains("claude"),
            Self::Codex => lower.contains("codex"),
            Self::Pi => lower == "pi" || lower.contains("pi "),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageScope {
    #[default]
    LocalLogs,
    ArcPiOnly,
}

impl UsageScope {
    pub const ALL: [Self; 2] = [Self::LocalLogs, Self::ArcPiOnly];

    pub fn label(self) -> &'static str {
        match self {
            Self::LocalLogs => "本机+WSL日志",
            Self::ArcPiOnly => "仅 ArcPi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UsageBreakdown {
    #[default]
    Model,
    Project,
    Agent,
}

impl UsageBreakdown {
    pub const ALL: [Self; 3] = [Self::Model, Self::Project, Self::Agent];

    pub fn label(self) -> &'static str {
        match self {
            Self::Model => "按模型",
            Self::Project => "按项目",
            Self::Agent => "按 Agent",
        }
    }
}

/// 用量页面交互与后台扫描缓存状态。
#[derive(Debug, Clone, Default)]
pub struct UsageDashboardState {
    pub range: UsageRange,
    pub metric: UsageMetric,
    pub agent: UsageAgentFilter,
    pub scope: UsageScope,
    pub breakdown: UsageBreakdown,
    pub scan_result: Option<UsageScanResult>,
    pub scanning: bool,
}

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

#[derive(Debug, Clone, Default)]
pub struct DayBucket {
    pub day_key: String,
    pub claude_tokens: u64,
    pub codex_tokens: u64,
    pub pi_tokens: u64,
    pub requests: usize,
    pub cost_usd: f64,
}

impl DayBucket {
    pub fn total_tokens(&self) -> u64 {
        self.claude_tokens
            .saturating_add(self.codex_tokens)
            .saturating_add(self.pi_tokens)
    }
}

#[derive(Debug, Clone, Default)]
pub struct BreakdownRow {
    pub label: String,
    pub sublabel: String,
    pub agent_hint: String,
    pub requests: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: Option<f64>,
}

impl BreakdownRow {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }
}

#[derive(Debug, Clone, Default)]
pub struct UsageViewData {
    pub requests: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost_usd: Option<f64>,
    pub cache_saved_usd: f64,
    pub unpriced_tokens: u64,
    pub days: Vec<DayBucket>,
    pub rows: Vec<BreakdownRow>,
    pub used_fallback: bool,
}

impl UsageViewData {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }

    pub fn cache_hit_pct(&self) -> f64 {
        let denom = self
            .input_tokens
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens);
        if denom == 0 {
            0.0
        } else {
            (self.cache_read_tokens as f64 * 100.0) / denom as f64
        }
    }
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

pub fn format_usd(amount: f64) -> String {
    if amount <= 0.0 {
        "$0.00".to_owned()
    } else if amount < 0.01 {
        format!("${amount:.4}")
    } else if amount < 100.0 {
        format!("${amount:.2}")
    } else {
        format!("${amount:.0}")
    }
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn short_project_display(project: &str) -> String {
    project
        .rsplit(['/', '\\'])
        .find(|s| !s.is_empty())
        .unwrap_or(project)
        .to_owned()
}

/// 汇总当前 `FmState` 中全部会话的真实 Token 与回合数（保留供旧调用方与单测使用）。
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
        (b.input_tokens + b.output_tokens).cmp(&(a.input_tokens + a.output_tokens))
    });
    snap.by_agent = rows;
    snap
}

fn records_from_fm(fm: &FmState, now_ms: i64) -> Vec<UsageRecord> {
    let day_key = timestamp_ms_to_day_key(now_ms);
    let mut out = Vec::new();
    for (key, thread) in &fm.chat_threads {
        let agent = if thread.agent_label.trim().is_empty() {
            "Claude Code".to_owned()
        } else {
            thread.agent_label.clone()
        };
        let model = thread
            .telemetry
            .live_model
            .clone()
            .or_else(|| thread.config_model.clone())
            .unwrap_or_default();
        if !thread.telemetry.recent_requests.is_empty() {
            for req in &thread.telemetry.recent_requests {
                out.push(UsageRecord {
                    timestamp_ms: now_ms,
                    day_key: day_key.clone(),
                    agent: agent.clone(),
                    model: model.clone(),
                    project: key.clone(),
                    input_tokens: req.input_tokens,
                    output_tokens: req.output_tokens,
                    cache_read_tokens: req.cache_read_tokens,
                    cache_write_tokens: req.cache_creation_tokens,
                });
            }
        } else {
            for item in &thread.items {
                if let ChatMessageItem::Assistant { meta, .. } = item {
                    let (inp, out_t) = parse_meta_tokens(meta);
                    if inp > 0 || out_t > 0 {
                        out.push(UsageRecord {
                            timestamp_ms: now_ms,
                            day_key: day_key.clone(),
                            agent: agent.clone(),
                            model: model.clone(),
                            project: key.clone(),
                            input_tokens: inp,
                            output_tokens: out_t,
                            cache_read_tokens: 0,
                            cache_write_tokens: 0,
                        });
                    }
                }
            }
        }
    }
    out
}

/// 聚合当前筛选条件下的 KPI、每日趋势柱状图与维度明细。
pub fn aggregate_usage_view(
    fm: &FmState,
    state: &UsageDashboardState,
    now_ms: i64,
) -> UsageViewData {
    let mut used_fallback = false;
    let source_records: Vec<UsageRecord> = match state.scope {
        UsageScope::LocalLogs => {
            if let Some(scan) = &state.scan_result {
                if !scan.records.is_empty() {
                    scan.records.clone()
                } else {
                    used_fallback = true;
                    records_from_fm(fm, now_ms)
                }
            } else {
                used_fallback = true;
                records_from_fm(fm, now_ms)
            }
        }
        UsageScope::ArcPiOnly => records_from_fm(fm, now_ms),
    };

    let today_key = timestamp_ms_to_day_key(now_ms);
    let cutoff_ms = state.range.window_ms().map(|w| now_ms - w);
    let mut view = UsageViewData {
        used_fallback,
        ..UsageViewData::default()
    };
    let mut day_map: BTreeMap<String, DayBucket> = BTreeMap::new();
    let mut row_map: BTreeMap<String, BreakdownRow> = BTreeMap::new();
    let mut total_cost = 0.0_f64;
    let mut has_any_price = false;

    for rec in source_records {
        if !state.agent.matches(&rec.agent) {
            continue;
        }
        if state.range == UsageRange::Today {
            if rec.day_key != today_key {
                continue;
            }
        } else if let Some(cut) = cutoff_ms {
            if rec.timestamp_ms < cut {
                continue;
            }
        }

        let (cost_opt, saved) = estimate_record_cost_usd(
            &rec.model,
            rec.input_tokens,
            rec.output_tokens,
            rec.cache_read_tokens,
            rec.cache_write_tokens,
        );
        view.requests += 1;
        view.input_tokens = view.input_tokens.saturating_add(rec.input_tokens);
        view.output_tokens = view.output_tokens.saturating_add(rec.output_tokens);
        view.cache_read_tokens = view.cache_read_tokens.saturating_add(rec.cache_read_tokens);
        view.cache_write_tokens = view
            .cache_write_tokens
            .saturating_add(rec.cache_write_tokens);
        view.cache_saved_usd += saved;
        if let Some(c) = cost_opt {
            total_cost += c;
            has_any_price = true;
        } else {
            view.unpriced_tokens = view.unpriced_tokens.saturating_add(rec.total_tokens());
        }

        let day = day_map
            .entry(rec.day_key.clone())
            .or_insert_with(|| DayBucket {
                day_key: rec.day_key.clone(),
                ..DayBucket::default()
            });
        let lower_agent = rec.agent.to_ascii_lowercase();
        let rec_total = rec.total_tokens();
        if lower_agent.contains("codex") {
            day.codex_tokens = day.codex_tokens.saturating_add(rec_total);
        } else if lower_agent.contains("pi") {
            day.pi_tokens = day.pi_tokens.saturating_add(rec_total);
        } else {
            day.claude_tokens = day.claude_tokens.saturating_add(rec_total);
        }
        day.requests += 1;
        day.cost_usd += cost_opt.unwrap_or(0.0);

        let (row_key, row_label, row_sub) = match state.breakdown {
            UsageBreakdown::Model => {
                let m = if rec.model.trim().is_empty() {
                    "未记录模型".to_owned()
                } else {
                    rec.model.clone()
                };
                (format!("{}::{m}", rec.agent), m, rec.agent.clone())
            }
            UsageBreakdown::Project => {
                let p = if rec.project.trim().is_empty() {
                    "未关联项目".to_owned()
                } else {
                    rec.project.clone()
                };
                let short = short_project_display(&p);
                (p.clone(), short, p)
            }
            UsageBreakdown::Agent => (rec.agent.clone(), rec.agent.clone(), "会话日志".to_owned()),
        };
        let row = row_map.entry(row_key).or_insert_with(|| BreakdownRow {
            label: row_label,
            sublabel: row_sub,
            agent_hint: rec.agent.clone(),
            ..BreakdownRow::default()
        });
        row.requests += 1;
        row.input_tokens = row.input_tokens.saturating_add(rec.input_tokens);
        row.output_tokens = row.output_tokens.saturating_add(rec.output_tokens);
        row.cache_read_tokens = row.cache_read_tokens.saturating_add(rec.cache_read_tokens);
        row.cache_write_tokens = row
            .cache_write_tokens
            .saturating_add(rec.cache_write_tokens);
        if let Some(c) = cost_opt {
            row.cost_usd = Some(row.cost_usd.unwrap_or(0.0) + c);
        }
    }

    view.cost_usd = has_any_price.then_some(total_cost);
    let mut days: Vec<DayBucket> = day_map.into_values().collect();
    if days.len() > 30 {
        let drop_n = days.len() - 30;
        days.drain(0..drop_n);
    }
    view.days = days;

    let mut rows: Vec<BreakdownRow> = row_map.into_values().collect();
    rows.sort_by(|a, b| match state.metric {
        UsageMetric::Tokens => b.total_tokens().cmp(&a.total_tokens()),
        UsageMetric::Requests => b.requests.cmp(&a.requests),
        UsageMetric::Cost => b
            .cost_usd
            .unwrap_or(-1.0)
            .partial_cmp(&a.cost_usd.unwrap_or(-1.0))
            .unwrap_or(std::cmp::Ordering::Equal),
    });
    view.rows = rows;
    view
}

fn kpi_card(
    label: &str,
    value: String,
    foot: String,
    extra: Option<AnyElement>,
    palette: &FmPalette,
) -> AnyElement {
    card(palette)
        .flex_1()
        .min_w(px(150.0))
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_6))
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
        .when_some(extra, |el, node| el.child(node))
        .child(
            div()
                .text_size(px(FS_11))
                .text_color(palette.text_subtle())
                .truncate()
                .child(foot),
        )
        .into_any_element()
}

fn seg_btn(
    id: String,
    label: &'static str,
    active: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
    on_pick: impl Fn(&mut ArcPiShell, &mut Context<ArcPiShell>) + 'static,
) -> AnyElement {
    let wash = palette.wash();
    let text_hi = palette.text();
    let bg = if active {
        palette.here_fill()
    } else {
        palette.clear().into()
    };
    let border = if active {
        palette.here_line()
    } else {
        palette.clear().into()
    };
    div()
        .id(SharedString::from(id))
        .h(px(26.0))
        .px(px(S_8 + 2.0))
        .rounded(px(R_8))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .text_size(px(FS_12))
        .text_color(if active {
            palette.text()
        } else {
            palette.text_muted()
        })
        .cursor_pointer()
        .when(!active, |el| {
            el.hover(move |s| s.bg(wash).text_color(text_hi))
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            on_pick(this, cx);
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn render_token_split_bar(view: &UsageViewData, palette: &FmPalette) -> AnyElement {
    let total = view.total_tokens().max(1) as f32;
    let parts = [
        (view.input_tokens, palette.agent_codex()),
        (view.output_tokens, palette.agent_claude()),
        (view.cache_read_tokens, palette.success),
        (view.cache_write_tokens, palette.agent_pi()),
    ];
    div()
        .w_full()
        .h(px(5.0))
        .rounded(px(R_FULL))
        .bg(palette.wash_strong())
        .overflow_hidden()
        .flex()
        .gap(px(1.0))
        .children(parts.into_iter().filter(|(n, _)| *n > 0).map(|(n, color)| {
            let pct = (n as f32 / total).max(0.02);
            div().h_full().flex_basis(gpui::relative(pct)).bg(color)
        }))
        .into_any_element()
}

fn render_trend_chart(
    view: &UsageViewData,
    metric: UsageMetric,
    palette: &FmPalette,
) -> AnyElement {
    let day_val = |d: &DayBucket| -> f64 {
        match metric {
            UsageMetric::Tokens => d.total_tokens() as f64,
            UsageMetric::Requests => d.requests as f64,
            UsageMetric::Cost => d.cost_usd,
        }
    };
    let max_val = view
        .days
        .iter()
        .map(day_val)
        .fold(0.0_f64, f64::max)
        .max(1.0);
    let chart_h = 128.0_f32;
    let title = match metric {
        UsageMetric::Tokens => "每日 Token 趋势",
        UsageMetric::Requests => "每日请求数趋势",
        UsageMetric::Cost => "每日费用趋势（估算）",
    };

    card(palette)
        .w_full()
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(title),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_12))
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .children(
                            [
                                ("Claude", palette.agent_claude()),
                                ("Codex", palette.agent_codex()),
                                ("Pi", palette.agent_pi()),
                            ]
                            .into_iter()
                            .map(|(name, color)| {
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_4))
                                    .child(div().size(px(7.0)).rounded(px(R_FULL)).bg(color))
                                    .child(name)
                            }),
                        ),
                ),
        )
        .when(view.days.is_empty(), |el| {
            el.child(empty_state(
                Some(LucideIcon::ChartColumn),
                "暂无趋势数据",
                Some("点击「立即同步」读取本机与 WSL 的 Agent 会话日志。".into()),
                palette,
            ))
        })
        .when(!view.days.is_empty(), |el| {
            let show_every = if view.days.len() > 14 { 3 } else { 1 };
            let bar_count = view.days.len();
            let wash = palette.wash();
            el.child(
                div()
                    .w_full()
                    .h(px(chart_h + 22.0))
                    .flex()
                    .items_end()
                    .gap(px(S_4))
                    .children(view.days.iter().enumerate().map(|(idx, d)| {
                        let v = day_val(d);
                        let total_h =
                            ((v / max_val) as f32 * chart_h).max(if v > 0.0 { 4.0 } else { 0.0 });
                        let tok_sum = d.total_tokens().max(1) as f32;
                        let h_c = total_h * (d.claude_tokens as f32 / tok_sum);
                        let h_x = total_h * (d.codex_tokens as f32 / tok_sum);
                        let h_p = total_h * (d.pi_tokens as f32 / tok_sum);
                        let tip = format!(
                            "{}\n总计 {} token · {} 次请求 · 估算 {}\nClaude {} · Codex {} · Pi {}",
                            d.day_key,
                            format_token_count(d.total_tokens()),
                            d.requests,
                            format_usd(d.cost_usd),
                            format_token_count(d.claude_tokens),
                            format_token_count(d.codex_tokens),
                            format_token_count(d.pi_tokens),
                        );
                        let label_short = if idx % show_every == 0 || idx + 1 == bar_count {
                            d.day_key.get(5..).unwrap_or(&d.day_key).to_owned()
                        } else {
                            String::new()
                        };
                        let pal = *palette;
                        div()
                            .id(SharedString::from(format!("usage-day-{idx}")))
                            .tooltip(move |_w, cx| {
                                crate::components::tooltip_view(cx, tip.clone(), pal)
                            })
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .rounded(px(R_4))
                            .hover(move |s| s.bg(wash))
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_end()
                            .gap(px(S_4))
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(28.0))
                                    .h(px(total_h))
                                    .rounded(px(R_4))
                                    .overflow_hidden()
                                    .flex()
                                    .flex_col()
                                    .justify_end()
                                    .when(h_p > 0.5, |s| {
                                        s.child(div().w_full().h(px(h_p)).bg(palette.agent_pi()))
                                    })
                                    .when(h_x > 0.5, |s| {
                                        s.child(div().w_full().h(px(h_x)).bg(palette.agent_codex()))
                                    })
                                    .when(h_c > 0.5, |s| {
                                        s.child(
                                            div().w_full().h(px(h_c)).bg(palette.agent_claude()),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .h(px(14.0))
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .truncate()
                                    .child(label_short),
                            )
                    })),
            )
        })
        .into_any_element()
}

/// 渲染 Kettu 风格用量统计看板（同时服务于左侧栏独立「用量」页与设置页「用量统计」）。
pub fn render_usage_dashboard(
    fm: &FmState,
    state: &UsageDashboardState,
    palette: &FmPalette,
    standalone: bool,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let now_ms = now_unix_ms();
    let view = aggregate_usage_view(fm, state, now_ms);
    let total_tok = view.total_tokens();
    let avg_tok_per_req = if view.requests > 0 {
        total_tok / view.requests as u64
    } else {
        0
    };
    let max_row_val = view
        .rows
        .iter()
        .map(|r| match state.metric {
            UsageMetric::Tokens => r.total_tokens() as f64,
            UsageMetric::Requests => r.requests as f64,
            UsageMetric::Cost => r.cost_usd.unwrap_or(0.0),
        })
        .fold(0.0_f64, f64::max)
        .max(1.0);

    let sync_status = if state.scanning {
        "正在扫描本机与 WSL 日志…".to_owned()
    } else if let Some(scan) = &state.scan_result {
        let files: usize = scan.sources.iter().map(|s| s.files_scanned).sum();
        format!("已扫描 {files} 个日志文件 · {} 条请求", scan.records.len())
    } else {
        "尚未同步外部日志（当前显示内存会话统计）".to_owned()
    };

    let wash = palette.wash();
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_16))
        // 页头 + 同步状态 + 立即同步
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(S_2))
                        .when(standalone, |el| {
                            el.child(
                                div()
                                    .text_size(px(FS_24))
                                    .font_weight(FW_STRONG)
                                    .text_color(palette.text())
                                    .child("用量"),
                            )
                        })
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(sync_status),
                        ),
                )
                .child(
                    div()
                        .id("usage-sync-btn")
                        .h(px(30.0))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .cursor_pointer()
                        .hover(move |s| s.bg(wash))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.spawn_usage_scan(true, cx);
                        }))
                        .child(icon(LucideIcon::RefreshCw, 13.0, palette.text_muted()))
                        .child(if state.scanning {
                            "同步中…"
                        } else {
                            "立即同步"
                        }),
                ),
        )
        // 筛选工具栏：时间范围 / 统计指标 / Agent / 来源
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
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .gap(px(S_2))
                                .children(UsageRange::ALL.into_iter().map(|r| {
                                    seg_btn(
                                        format!("usage-range-{r:?}"),
                                        r.label(),
                                        state.range == r,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.range = r,
                                    )
                                })),
                        )
                        .child(
                            div()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .gap(px(S_2))
                                .children(UsageMetric::ALL.into_iter().map(|m| {
                                    seg_btn(
                                        format!("usage-metric-{m:?}"),
                                        m.label(),
                                        state.metric == m,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.metric = m,
                                    )
                                })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .gap(px(S_2))
                                .children(UsageAgentFilter::ALL.into_iter().map(|a| {
                                    seg_btn(
                                        format!("usage-agent-{a:?}"),
                                        a.label(),
                                        state.agent == a,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.agent = a,
                                    )
                                })),
                        )
                        .child(
                            div()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .gap(px(S_2))
                                .children(UsageScope::ALL.into_iter().map(|sc| {
                                    seg_btn(
                                        format!("usage-scope-{sc:?}"),
                                        sc.label(),
                                        state.scope == sc,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.scope = sc,
                                    )
                                })),
                        ),
                ),
        )
        // 4 张 KPI 概览卡
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .gap(px(S_12))
                .child(kpi_card(
                    "总 Token",
                    format_token_count(total_tok),
                    format!(
                        "入 {} · 出 {} · 缓读 {} · 缓写 {}",
                        format_token_count(view.input_tokens),
                        format_token_count(view.output_tokens),
                        format_token_count(view.cache_read_tokens),
                        format_token_count(view.cache_write_tokens),
                    ),
                    Some(render_token_split_bar(&view, palette)),
                    palette,
                ))
                .child(kpi_card(
                    "估算费用",
                    view.cost_usd
                        .map(format_usd)
                        .unwrap_or_else(|| "—".to_owned()),
                    if view.unpriced_tokens > 0 {
                        format!(
                            "按 API 价格估算 · 未计价 {}",
                            format_token_count(view.unpriced_tokens)
                        )
                    } else if view.requests > 0 && view.cost_usd.is_some() {
                        format!(
                            "按 API 价格估算 · 均价 {}/次",
                            format_usd(view.cost_usd.unwrap_or(0.0) / view.requests as f64)
                        )
                    } else {
                        "按内置模型单价表估算".to_owned()
                    },
                    None,
                    palette,
                ))
                .child(kpi_card(
                    "来自缓存",
                    format!("{:.1}%", view.cache_hit_pct()),
                    if view.cache_saved_usd > 0.0 {
                        format!("预计节省 {}", format_usd(view.cache_saved_usd))
                    } else {
                        format!(
                            "读 {} · 写 {}",
                            format_token_count(view.cache_read_tokens),
                            format_token_count(view.cache_write_tokens)
                        )
                    },
                    None,
                    palette,
                ))
                .child(kpi_card(
                    "请求数",
                    view.requests.to_string(),
                    format!("平均每次 {} token", format_token_count(avg_tok_per_req)),
                    None,
                    palette,
                )),
        )
        // 每日趋势堆叠柱状图
        .child(render_trend_chart(&view, state.metric, palette))
        // 维度明细卡
        .child(
            card(palette)
                .w_full()
                .p(px(S_16))
                .flex()
                .flex_col()
                .gap(px(S_12))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(FS_14))
                                .font_weight(FW_STRONG)
                                .text_color(palette.text())
                                .child("用量明细"),
                        )
                        .child(
                            div()
                                .p(px(S_2))
                                .rounded(px(R_8))
                                .bg(palette.segment_track())
                                .flex()
                                .gap(px(S_2))
                                .children(UsageBreakdown::ALL.into_iter().map(|b| {
                                    seg_btn(
                                        format!("usage-bd-{b:?}"),
                                        b.label(),
                                        state.breakdown == b,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.breakdown = b,
                                    )
                                })),
                        ),
                )
                .when(view.rows.is_empty(), |el| {
                    el.child(empty_state(
                        Some(LucideIcon::ChartColumn),
                        "当前筛选无用量记录",
                        Some("尝试切换时间范围或点击右上角「立即同步」。".into()),
                        palette,
                    ))
                })
                .children(view.rows.into_iter().take(30).map(|row| {
                    let row_val = match state.metric {
                        UsageMetric::Tokens => row.total_tokens() as f64,
                        UsageMetric::Requests => row.requests as f64,
                        UsageMetric::Cost => row.cost_usd.unwrap_or(0.0),
                    };
                    let ratio = (row_val / max_row_val).clamp(0.0, 1.0) as f32;
                    let bar_color = palette.agent_color(&row.agent_hint);
                    let right_text = format!(
                        "{} · {} 次 · {}",
                        format_token_count(row.total_tokens()),
                        row.requests,
                        row.cost_usd
                            .map(format_usd)
                            .unwrap_or_else(|| "未计价".to_owned())
                    );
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
                                .gap(px(S_8))
                                .text_size(px(FS_13))
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .child(
                                            div()
                                                .text_color(palette.text())
                                                .truncate()
                                                .child(row.label),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_subtle())
                                                .truncate()
                                                .child(row.sublabel),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(right_text),
                                ),
                        )
                        .child(linear_progress_colored(
                            ratio,
                            6.0,
                            palette.wash_strong(),
                            bar_color,
                        ))
                })),
        )
        .when(view.used_fallback, |el| {
            el.child(
                div()
                    .px(px(S_6))
                    .pb(px(S_20))
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child("提示：费用与缓存节省基于内置 API 单价表估算，实际账单以各服务商为准。"),
            )
        })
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

    #[test]
    fn aggregate_usage_view_filters_by_agent_and_computes_cost_and_cache() {
        let fm = FmState::new();
        let now_ms = 1_798_257_600_000_i64;
        let today = timestamp_ms_to_day_key(now_ms);
        let state = UsageDashboardState {
            range: UsageRange::Days30,
            agent: UsageAgentFilter::Claude,
            scope: UsageScope::LocalLogs,
            breakdown: UsageBreakdown::Model,
            scan_result: Some(UsageScanResult {
                records: vec![
                    UsageRecord {
                        timestamp_ms: now_ms - 1000,
                        day_key: today.clone(),
                        agent: "Claude Code".to_owned(),
                        model: "claude-sonnet-4".to_owned(),
                        project: r"E:\proj\a".to_owned(),
                        input_tokens: 1_000_000,
                        output_tokens: 0,
                        cache_read_tokens: 1_000_000,
                        cache_write_tokens: 0,
                    },
                    UsageRecord {
                        timestamp_ms: now_ms - 2000,
                        day_key: today,
                        agent: "Codex".to_owned(),
                        model: "gpt-5-codex".to_owned(),
                        project: r"E:\proj\b".to_owned(),
                        input_tokens: 500_000,
                        output_tokens: 100_000,
                        cache_read_tokens: 0,
                        cache_write_tokens: 0,
                    },
                ],
                sources: vec![],
                synced_at_ms: now_ms,
            }),
            ..UsageDashboardState::default()
        };

        let view = aggregate_usage_view(&fm, &state, now_ms);
        assert_eq!(view.requests, 1);
        assert_eq!(view.total_tokens(), 2_000_000);
        assert!((view.cache_hit_pct() - 50.0).abs() < 1e-3);
        assert!((view.cost_usd.expect("cost") - 3.3).abs() < 1e-6);
        assert!((view.cache_saved_usd - 2.7).abs() < 1e-6);
        assert_eq!(view.rows.len(), 1);
        assert_eq!(view.rows[0].label, "claude-sonnet-4");
    }
}
