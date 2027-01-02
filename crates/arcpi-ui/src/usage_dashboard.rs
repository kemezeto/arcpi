//! 用量看板（对齐 Kettu `usage-page.tsx`：支持本机/WSL 多 Agent 日志扫描、API 费用与缓存节省、
//! 每日堆叠趋势柱状图与 按模型/按项目/按 Agent 明细钻取）。

use std::collections::BTreeMap;
use std::hash::{Hash as _, Hasher as _};
use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_core::{estimate_record_cost_usd, timestamp_ms_to_day_key, UsageRecord, UsageScanResult};
use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::{
    breakdown_rank_row, composition_bar, composition_bar_with_legend, compute_proportional_ratio,
    compute_trend_summary, empty_state, icon, metric_kpi_card, metric_surface_card, segment_item,
    segmented_track, BadgeTone, BreakdownRankRowProps, CompositionSegment, KpiCardProps,
};
use crate::fm_state::{ChatMessageItem, FmState};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_12, FS_14, FS_24, FW_STRONG, R_8, R_FULL, S_12, S_16, S_2, S_20, S_4, S_6, S_8,
};
use gpui_component::chart::BarChart;
use gpui_component::table::{DataTable, TableState};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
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
    pub table_state:
        Option<gpui::Entity<TableState<crate::usage_table::UsageBreakdownTableDelegate>>>,
    pub table_sig: u64,
    pub cached_view: std::rc::Rc<std::cell::RefCell<Option<(u64, UsageViewData)>>>,
}

pub(crate) fn compute_usage_table_sig(
    fm: &FmState,
    state: &UsageDashboardState,
    is_dark: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    state.range.hash(&mut hasher);
    state.metric.hash(&mut hasher);
    state.agent.hash(&mut hasher);
    state.scope.hash(&mut hasher);
    state.breakdown.hash(&mut hasher);
    is_dark.hash(&mut hasher);
    if let Some(scan) = &state.scan_result {
        true.hash(&mut hasher);
        scan.synced_at_ms.hash(&mut hasher);
        scan.records.len().hash(&mut hasher);
    } else {
        false.hash(&mut hasher);
    }
    fm.chat_threads.len().hash(&mut hasher);
    hasher.finish()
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
    let fallback_records: Vec<UsageRecord>;
    let source_records: &[UsageRecord] = match state.scope {
        UsageScope::LocalLogs => {
            if let Some(scan) = &state.scan_result {
                if !scan.records.is_empty() {
                    &scan.records
                } else {
                    used_fallback = true;
                    fallback_records = records_from_fm(fm, now_ms);
                    &fallback_records
                }
            } else {
                used_fallback = true;
                fallback_records = records_from_fm(fm, now_ms);
                &fallback_records
            }
        }
        UsageScope::ArcPiOnly => {
            fallback_records = records_from_fm(fm, now_ms);
            &fallback_records
        }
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

fn seg_btn(
    id: String,
    label: &'static str,
    active: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
    on_pick: impl Fn(&mut ArcPiShell, &mut Context<ArcPiShell>) + 'static,
) -> AnyElement {
    segment_item(SharedString::from(id), None, Some(label), active, palette)
        .on_click(cx.listener(move |this, _, _, cx| {
            on_pick(this, cx);
            cx.notify();
        }))
        .into_any_element()
}

fn format_axis_value(metric: UsageMetric, value: f64) -> SharedString {
    match metric {
        UsageMetric::Tokens => format_token_count(value.round().max(0.0) as u64).into(),
        UsageMetric::Requests => format!("{:.0}", value.round().max(0.0)).into(),
        UsageMetric::Cost => format_usd(value.max(0.0)).into(),
    }
}

fn render_trend_chart(
    view: &UsageViewData,
    metric: UsageMetric,
    palette: &FmPalette,
) -> AnyElement {
    #[derive(Clone)]
    struct ChartPoint {
        label: SharedString,
        day_key: SharedString,
        value: f64,
        requests: usize,
        cost_usd: f64,
        claude_tokens: u64,
        codex_tokens: u64,
        pi_tokens: u64,
        bar_color: gpui::Rgba,
    }

    let day_val = |d: &DayBucket| -> f64 {
        match metric {
            UsageMetric::Tokens => d.total_tokens() as f64,
            UsageMetric::Requests => d.requests as f64,
            UsageMetric::Cost => d.cost_usd,
        }
    };
    let values: Vec<f64> = view.days.iter().map(day_val).collect();
    let max_raw = values.iter().copied().fold(0.0_f64, f64::max);
    let (daily_avg, active_days) = compute_trend_summary(&values);

    let (title, subtitle, series_name) = match metric {
        UsageMetric::Tokens => (
            "每日 Token 趋势",
            "gpui-kit BarChart · 悬停高亮与动态入场",
            "Token",
        ),
        UsageMetric::Requests => (
            "每日请求数趋势",
            "gpui-kit BarChart · 悬停高亮与动态入场",
            "请求数",
        ),
        UsageMetric::Cost => (
            "每日费用趋势",
            "gpui-kit BarChart · 按内置 API 单价估算",
            "估算费用",
        ),
    };

    let bar_count = view.days.len();
    let tick_stride = if bar_count > 20 {
        4
    } else if bar_count > 12 {
        2
    } else {
        1
    };

    let points: Vec<ChartPoint> = view
        .days
        .iter()
        .map(|d| {
            let short = d.day_key.get(5..).unwrap_or(&d.day_key).to_owned();
            let bar_color = if d.codex_tokens >= d.claude_tokens && d.codex_tokens >= d.pi_tokens {
                palette.agent_codex()
            } else if d.pi_tokens >= d.claude_tokens {
                palette.agent_pi()
            } else {
                palette.agent_claude()
            };
            ChartPoint {
                label: short.into(),
                day_key: d.day_key.clone().into(),
                value: day_val(d),
                requests: d.requests,
                cost_usd: d.cost_usd,
                claude_tokens: d.claude_tokens,
                codex_tokens: d.codex_tokens,
                pi_tokens: d.pi_tokens,
                bar_color,
            }
        })
        .collect();

    let footer_items: Vec<(SharedString, SharedString)> = if view.days.is_empty() {
        Vec::new()
    } else {
        vec![
            ("活跃日均".into(), format_axis_value(metric, daily_avg)),
            ("单日峰值".into(), format_axis_value(metric, max_raw)),
            ("活跃天数".into(), format!("{active_days} 天").into()),
        ]
    };

    let pal = *palette;
    let appear_key = (metric, bar_count, max_raw.to_bits());
    metric_surface_card(palette)
        .w_full()
        .p(px(S_16))
        .flex()
        .flex_col()
        .gap(px(S_12))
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
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(subtitle),
                        ),
                )
                .child(
                    div().flex().items_center().gap(px(S_12)).children(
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
                                .text_size(px(11.0))
                                .text_color(palette.text_subtle())
                                .child(div().size(px(7.0)).rounded(px(R_FULL)).bg(color))
                                .child(name)
                        }),
                    ),
                ),
        )
        .when(points.is_empty(), |el| {
            el.child(empty_state(
                Some(LucideIcon::ChartColumn),
                "暂无趋势数据",
                Some("点击右上角「立即同步」读取本机与 WSL 的 Agent 会话日志。".into()),
                palette,
            ))
        })
        .when(!points.is_empty(), |el| {
            el.child(
                div().w_full().h(px(196.0)).child(
                    BarChart::new(points)
                        .id("usage-gpui-kit-bar-chart")
                        .appear_key(appear_key)
                        .name(series_name)
                        .band(|p| p.label.clone())
                        .value(|p| p.value)
                        .fill_gradient(|p, _, _| {
                            let c: gpui::Hsla = p.bar_color.into();
                            [
                                gpui::linear_color_stop(c.opacity(0.45), 0.0),
                                gpui::linear_color_stop(c, 1.0),
                            ]
                        })
                        .corner_radii(gpui::Corners {
                            top_left: px(4.0),
                            top_right: px(4.0),
                            bottom_left: px(0.0),
                            bottom_right: px(0.0),
                        })
                        .grid(true)
                        .grid_dashed(true)
                        .value_axis(true)
                        .value_tick_count(4)
                        .value_tick_format(move |v| format_axis_value(metric, v))
                        .tick_margin(tick_stride)
                        .tooltip_title(|p| p.day_key.clone())
                        .tooltip_value(move |p, v| {
                            let main = format_axis_value(metric, v);
                            SharedString::from(format!(
                                "{main} · {} 次 · {} · C {} / X {} / P {}",
                                p.requests,
                                format_usd(p.cost_usd),
                                format_token_count(p.claude_tokens),
                                format_token_count(p.codex_tokens),
                                format_token_count(p.pi_tokens),
                            ))
                        })
                        .tooltip_value_color(move |_, _| pal.text()),
                ),
            )
        })
        .when(!footer_items.is_empty(), |el| {
            el.child(div().h(px(1.0)).w_full().bg(palette.line()))
                .child(
                    div()
                        .w_full()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_16))
                        .children(footer_items.into_iter().map(|(label, val)| {
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(S_6))
                                .text_size(px(FS_12))
                                .child(div().text_color(palette.text_subtle()).child(label))
                                .child(
                                    div()
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .child(val),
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
    let view_sig = {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        compute_usage_table_sig(fm, state, palette.is_dark).hash(&mut hasher);
        if state.range != UsageRange::All {
            (now_ms / 60_000).hash(&mut hasher);
        }
        hasher.finish()
    };
    let view = if let Some((sig, cached)) = state.cached_view.borrow().as_ref() {
        if *sig == view_sig {
            cached.clone()
        } else {
            aggregate_usage_view(fm, state, now_ms)
        }
    } else {
        aggregate_usage_view(fm, state, now_ms)
    };
    {
        let mut cache = state.cached_view.borrow_mut();
        if cache.as_ref().is_none_or(|(sig, _)| *sig != view_sig) {
            *cache = Some((view_sig, view.clone()));
        }
    }
    let total_tok = view.total_tokens();
    let avg_tok_per_req = if view.requests > 0 {
        total_tok / view.requests as u64
    } else {
        0
    };
    let active_days = view
        .days
        .iter()
        .filter(|d| d.requests > 0 || d.total_tokens() > 0)
        .count();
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

    let (sync_dot, sync_status) = if state.scanning {
        (palette.signal(), "正在扫描本机与 WSL 日志…".to_owned())
    } else if let Some(scan) = &state.scan_result {
        let files: usize = scan.sources.iter().map(|s| s.files_scanned).sum();
        (
            palette.success,
            format!("已同步 {files} 个日志文件 · {} 条请求", scan.records.len()),
        )
    } else {
        (
            palette.text_subtle(),
            "尚未同步外部日志（当前显示内存会话统计）".to_owned(),
        )
    };

    let token_segments = vec![
        CompositionSegment {
            label: "入".into(),
            value: view.input_tokens,
            value_label: Some(format_token_count(view.input_tokens).into()),
            color: palette.agent_codex(),
        },
        CompositionSegment {
            label: "出".into(),
            value: view.output_tokens,
            value_label: Some(format_token_count(view.output_tokens).into()),
            color: palette.agent_claude(),
        },
        CompositionSegment {
            label: "缓读".into(),
            value: view.cache_read_tokens,
            value_label: Some(format_token_count(view.cache_read_tokens).into()),
            color: palette.success,
        },
        CompositionSegment {
            label: "缓写".into(),
            value: view.cache_write_tokens,
            value_label: Some(format_token_count(view.cache_write_tokens).into()),
            color: palette.agent_pi(),
        },
    ];
    let cache_bar_segments = vec![
        CompositionSegment {
            label: "缓读".into(),
            value: view.cache_read_tokens,
            value_label: None,
            color: palette.success,
        },
        CompositionSegment {
            label: "缓写".into(),
            value: view.cache_write_tokens,
            value_label: None,
            color: palette.agent_pi(),
        },
        CompositionSegment {
            label: "输入".into(),
            value: view.input_tokens,
            value_label: None,
            color: palette.agent_codex(),
        },
    ];

    let wash = palette.wash();
    let line_strong = palette.line_strong();
    let breakdown_total = view.rows.len();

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
                        .items_center()
                        .gap(px(S_12))
                        .when(standalone, |el| {
                            el.child(
                                div()
                                    .size(px(36.0))
                                    .rounded(px(R_8))
                                    .bg(palette.signal_wash())
                                    .border_1()
                                    .border_color(palette.signal_line())
                                    .flex()
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .child(icon(LucideIcon::ChartColumn, 18.0, palette.signal())),
                            )
                        })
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
                                        .flex()
                                        .items_center()
                                        .gap(px(S_6))
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(div().size(px(6.0)).rounded(px(R_FULL)).bg(sync_dot))
                                        .child(sync_status),
                                ),
                        ),
                )
                .child(
                    div()
                        .id("usage-sync-btn")
                        .h(px(32.0))
                        .px(px(S_12))
                        .rounded(px(R_8))
                        .bg(palette.card())
                        .border_1()
                        .border_color(palette.line())
                        .shadow(palette.elev_1())
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(S_6))
                        .text_size(px(FS_12))
                        .font_weight(FW_STRONG)
                        .text_color(if state.scanning {
                            palette.text_subtle()
                        } else {
                            palette.text()
                        })
                        .cursor_pointer()
                        .hover(move |s| s.bg(wash).border_color(line_strong))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.spawn_usage_scan(true, cx);
                        }))
                        .child(icon(
                            LucideIcon::RefreshCw,
                            13.0,
                            if state.scanning {
                                palette.signal()
                            } else {
                                palette.text_muted()
                            },
                        ))
                        .child(if state.scanning {
                            "同步中…"
                        } else {
                            "立即同步"
                        }),
                ),
        )
        // 筛选工具栏：时间范围 / 统计指标 / Agent / 来源（复用 Arke 分段轨道与抬起滑块）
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
                            segmented_track(palette).children(UsageRange::ALL.into_iter().map(
                                |r| {
                                    seg_btn(
                                        format!("usage-range-{r:?}"),
                                        r.label(),
                                        state.range == r,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.range = r,
                                    )
                                },
                            )),
                        )
                        .child(segmented_track(palette).children(
                            UsageMetric::ALL.into_iter().map(|m| {
                                seg_btn(
                                    format!("usage-metric-{m:?}"),
                                    m.label(),
                                    state.metric == m,
                                    palette,
                                    cx,
                                    move |this, _| this.usage_state.metric = m,
                                )
                            }),
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(S_8))
                        .child(segmented_track(palette).children(
                            UsageAgentFilter::ALL.into_iter().map(|a| {
                                seg_btn(
                                    format!("usage-agent-{a:?}"),
                                    a.label(),
                                    state.agent == a,
                                    palette,
                                    cx,
                                    move |this, _| this.usage_state.agent = a,
                                )
                            }),
                        ))
                        .child(
                            segmented_track(palette).children(UsageScope::ALL.into_iter().map(
                                |sc| {
                                    seg_btn(
                                        format!("usage-scope-{sc:?}"),
                                        sc.label(),
                                        state.scope == sc,
                                        palette,
                                        cx,
                                        move |this, _| this.usage_state.scope = sc,
                                    )
                                },
                            )),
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
                .child(metric_kpi_card(
                    KpiCardProps {
                        label: "总 Token".into(),
                        value: format_token_count(total_tok).into(),
                        unit: None,
                        pill: None,
                        body: Some(composition_bar_with_legend(&token_segments, palette)),
                        footer: format!("当前筛选 · {}", state.range.label()).into(),
                    },
                    palette,
                ))
                .child(metric_kpi_card(
                    KpiCardProps {
                        label: "估算费用".into(),
                        value: view
                            .cost_usd
                            .map(format_usd)
                            .unwrap_or_else(|| "—".to_owned())
                            .into(),
                        unit: view.cost_usd.is_some().then(|| "USD".into()),
                        pill: Some(if view.unpriced_tokens > 0 {
                            ("含未计价".into(), BadgeTone::Warning)
                        } else {
                            ("API 估算".into(), BadgeTone::Neutral)
                        }),
                        body: None,
                        footer: if view.unpriced_tokens > 0 {
                            format!("未计价 {}", format_token_count(view.unpriced_tokens)).into()
                        } else if view.requests > 0 && view.cost_usd.is_some() {
                            format!(
                                "平均每次 {}",
                                format_usd(view.cost_usd.unwrap_or(0.0) / view.requests as f64)
                            )
                            .into()
                        } else {
                            "按内置模型单价表估算".into()
                        },
                    },
                    palette,
                ))
                .child(metric_kpi_card(
                    KpiCardProps {
                        label: "来自缓存".into(),
                        value: format!("{:.1}%", view.cache_hit_pct()).into(),
                        unit: None,
                        pill: (view.cache_saved_usd > 0.0).then(|| {
                            (
                                format!("省 {}", format_usd(view.cache_saved_usd)).into(),
                                BadgeTone::Success,
                            )
                        }),
                        body: Some(composition_bar(&cache_bar_segments, 5.0, palette)),
                        footer: format!(
                            "缓读 {} · 缓写 {}",
                            format_token_count(view.cache_read_tokens),
                            format_token_count(view.cache_write_tokens)
                        )
                        .into(),
                    },
                    palette,
                ))
                .child(metric_kpi_card(
                    KpiCardProps {
                        label: "请求数".into(),
                        value: view.requests.to_string().into(),
                        unit: Some("次".into()),
                        pill: (active_days > 0)
                            .then(|| (format!("{active_days} 天活跃").into(), BadgeTone::Accent)),
                        body: None,
                        footer: format!("平均每次 {} token", format_token_count(avg_tok_per_req))
                            .into(),
                    },
                    palette,
                )),
        )
        // 每日趋势堆叠柱状图
        .child(render_trend_chart(&view, state.metric, palette))
        // 维度明细排行卡
        .child(
            metric_surface_card(palette)
                .w_full()
                .p(px(S_16))
                .flex()
                .flex_col()
                .gap(px(S_12))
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
                                        .child("用量明细"),
                                )
                                .when(breakdown_total > 0, |el| {
                                    el.child(
                                        div()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(format!("共 {breakdown_total} 项")),
                                    )
                                }),
                        )
                        .child(segmented_track(palette).children(
                            UsageBreakdown::ALL.into_iter().map(|b| {
                                seg_btn(
                                    format!("usage-bd-{b:?}"),
                                    b.label(),
                                    state.breakdown == b,
                                    palette,
                                    cx,
                                    move |this, _| this.usage_state.breakdown = b,
                                )
                            }),
                        )),
                )
                .when(view.rows.is_empty(), |el| {
                    el.child(empty_state(
                        Some(LucideIcon::ChartColumn),
                        "当前筛选无用量记录",
                        Some("尝试切换时间范围或点击右上角「立即同步」。".into()),
                        palette,
                    ))
                })
                .when(!view.rows.is_empty(), |el| {
                    if let Some(table_state) = &state.table_state {
                        let table_h = ((breakdown_total as f32 * 36.0) + 46.0).clamp(160.0, 420.0);
                        el.child(
                            div()
                                .id("usage-breakdown-table-wrap")
                                .w_full()
                                .h(px(table_h))
                                .min_h_0()
                                .overflow_hidden()
                                .child(DataTable::new(table_state).stripe(true).bordered(true)),
                        )
                    } else {
                        el.child(
                            div().w_full().flex().flex_col().gap(px(S_2)).children(
                                view.rows
                                    .into_iter()
                                    .take(30)
                                    .enumerate()
                                    .map(|(idx, row)| {
                                        let row_total = row.total_tokens();
                                        let row_val = match state.metric {
                                            UsageMetric::Tokens => row_total as f64,
                                            UsageMetric::Requests => row.requests as f64,
                                            UsageMetric::Cost => row.cost_usd.unwrap_or(0.0),
                                        };
                                        let ratio =
                                            compute_proportional_ratio(row_val, max_row_val);
                                        let agent_color = palette.agent_color(&row.agent_hint);
                                        let cache_denom = row
                                            .input_tokens
                                            .saturating_add(row.cache_read_tokens)
                                            .saturating_add(row.cache_write_tokens);
                                        let note_badge = (row.cache_read_tokens > 0
                                            && cache_denom > 0)
                                            .then(|| {
                                                let pct = (row.cache_read_tokens as f64 * 100.0)
                                                    / cache_denom as f64;
                                                (format!("缓 {pct:.0}%").into(), palette.success)
                                            });
                                        let (primary_value, aux_value) = match state.metric {
                                            UsageMetric::Tokens => (
                                                format_token_count(row_total),
                                                format!(
                                                    "{} 次 · {}",
                                                    row.requests,
                                                    row.cost_usd
                                                        .map(format_usd)
                                                        .unwrap_or_else(|| "未计价".to_owned())
                                                ),
                                            ),
                                            UsageMetric::Requests => (
                                                format!("{} 次", row.requests),
                                                format!(
                                                    "{} · {}",
                                                    format_token_count(row_total),
                                                    row.cost_usd
                                                        .map(format_usd)
                                                        .unwrap_or_else(|| "未计价".to_owned())
                                                ),
                                            ),
                                            UsageMetric::Cost => (
                                                row.cost_usd
                                                    .map(format_usd)
                                                    .unwrap_or_else(|| "未计价".to_owned()),
                                                format!(
                                                    "{} · {} 次",
                                                    format_token_count(row_total),
                                                    row.requests
                                                ),
                                            ),
                                        };
                                        breakdown_rank_row(
                                            BreakdownRankRowProps {
                                                rank: idx + 1,
                                                title: row.label.into(),
                                                subtitle: row.sublabel.into(),
                                                dot_color: agent_color,
                                                note_badge,
                                                primary_value: primary_value.into(),
                                                aux_value: aux_value.into(),
                                                ratio,
                                                bar_color: agent_color,
                                            },
                                            palette,
                                        )
                                    }),
                            ),
                        )
                    }
                }),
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
