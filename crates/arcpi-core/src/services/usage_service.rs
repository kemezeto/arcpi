//! 本机与 WSL 多 Agent 用量日志扫描与费用估算（对齐 Kettu `agent-host/usage`）。
//!
//! 仅在后台线程调用 [`scan_local_usage`]，零新增第三方依赖（纯标准库 + `serde_json`）。

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// 单条标准化用量记录（1 次 API 请求）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageRecord {
    pub timestamp_ms: i64,
    /// UTC/本地日期键 `"YYYY-MM-DD"`，用于按天聚合趋势。
    pub day_key: String,
    /// `"Claude Code"` / `"Codex"` / `"Pi"`
    pub agent: String,
    pub model: String,
    pub project: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
}

impl UsageRecord {
    pub fn total_tokens(&self) -> u64 {
        self.input_tokens
            .saturating_add(self.output_tokens)
            .saturating_add(self.cache_read_tokens)
            .saturating_add(self.cache_write_tokens)
    }
}

/// 单个 Agent 日志来源扫描状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageLogSourceStatus {
    pub agent: String,
    pub files_scanned: usize,
    pub records_found: usize,
    pub locations: Vec<String>,
}

/// 一次完整后台扫描结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct UsageScanResult {
    pub records: Vec<UsageRecord>,
    pub sources: Vec<UsageLogSourceStatus>,
    pub synced_at_ms: i64,
}

/// 模型单价（USD / 百万 Token）：`(input, output, cache_read, cache_write)`。
fn model_price_per_million(model: &str) -> Option<(f64, f64, f64, f64)> {
    let m = model.trim().to_ascii_lowercase();
    if m.is_empty() {
        return None;
    }
    if m.contains("claude") {
        if m.contains("opus") {
            return Some((5.0, 25.0, 0.5, 6.25));
        }
        if m.contains("haiku") {
            return Some((0.8, 4.0, 0.08, 1.0));
        }
        if m.contains("fable") {
            return Some((8.0, 40.0, 0.8, 10.0));
        }
        // sonnet 或其他 Claude 系列
        return Some((3.0, 15.0, 0.3, 3.75));
    }
    if m.contains("deepseek") {
        return Some((0.28, 0.42, 0.028, 0.28));
    }
    if m.contains("gpt-5") || m.contains("gpt-6") {
        return Some((1.25, 10.0, 0.125, 1.25));
    }
    if m.contains("gpt-4o-mini") || m.contains("o4-mini") || m.contains("o3-mini") {
        return Some((0.15, 0.6, 0.075, 0.15));
    }
    if m.contains("gpt-4o") {
        return Some((2.5, 10.0, 1.25, 2.5));
    }
    if m.contains("o3") {
        return Some((2.0, 8.0, 0.5, 2.0));
    }
    if m.contains("codex") {
        return Some((1.5, 6.0, 0.375, 1.5));
    }
    if m.contains("gemini") {
        if m.contains("flash") {
            return Some((0.15, 0.6, 0.0375, 0.15));
        }
        return Some((1.25, 10.0, 0.3125, 1.25));
    }
    if m.contains("glm") {
        return Some((0.6, 2.2, 0.11, 0.6));
    }
    if m.contains("kimi") {
        return Some((0.6, 2.5, 0.15, 0.6));
    }
    None
}

/// 按内置 API 单价表估算单条记录费用与缓存节省金额（USD）。
/// 未知模型返回 `(None, 0.0)`，避免虚报费用。
pub fn estimate_record_cost_usd(
    model: &str,
    input_tokens: u64,
    output_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
) -> (Option<f64>, f64) {
    let Some((p_in, p_out, p_cr, p_cw)) = model_price_per_million(model) else {
        return (None, 0.0);
    };
    let cost = (input_tokens as f64 * p_in
        + output_tokens as f64 * p_out
        + cache_read_tokens as f64 * p_cr
        + cache_write_tokens as f64 * p_cw)
        / 1_000_000.0;
    let saved = (cache_read_tokens as f64 * (p_in - p_cr).max(0.0)) / 1_000_000.0;
    (Some(cost), saved)
}

/// Howard Hinnant civil-from-days 算法：将 Unix 天数转为 `"YYYY-MM-DD"`。
pub fn unix_days_to_day_key(days: i64) -> String {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

/// 将 Unix 毫秒时间戳转换为 `"YYYY-MM-DD"`（UTC+8，贴合国内桌面使用习惯；纯标准库）。
pub fn timestamp_ms_to_day_key(ms: i64) -> String {
    const CST_OFFSET_MS: i64 = 8 * 3600 * 1000;
    let days = (ms + CST_OFFSET_MS).div_euclid(86_400_000);
    unix_days_to_day_key(days)
}

fn days_from_civil(year: i64, month: u64, day: u64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let m = month;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// 解析常见 ISO-8601 UTC 时间戳（如 `2026-12-26T04:15:30.123Z`）为 Unix 毫秒。
pub fn parse_iso_timestamp_ms(raw: &str) -> Option<i64> {
    let s = raw.trim();
    if s.len() < 10 {
        return None;
    }
    let bytes = s.as_bytes();
    if bytes.get(4) != Some(&b'-') || bytes.get(7) != Some(&b'-') {
        return None;
    }
    let year: i64 = s.get(0..4)?.parse().ok()?;
    let month: u64 = s.get(5..7)?.parse().ok()?;
    let day: u64 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let mut secs: i64 = 0;
    let mut millis: i64 = 0;
    if s.len() >= 19 && matches!(bytes.get(10), Some(b'T' | b' ')) {
        let hour: i64 = s.get(11..13)?.parse().ok()?;
        let min: i64 = s.get(14..16)?.parse().ok()?;
        let sec: i64 = s.get(17..19)?.parse().ok()?;
        secs = hour * 3600 + min * 60 + sec;
        let rest = &s[19..];
        if let Some(after_dot) = rest.strip_prefix('.') {
            let digits: String = after_dot
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .take(3)
                .collect();
            if !digits.is_empty() {
                let mut padded = digits;
                while padded.len() < 3 {
                    padded.push('0');
                }
                millis = padded.parse().unwrap_or(0);
            }
        }
    }
    Some((days * 86_400 + secs) * 1000 + millis)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn file_mtime_ms(path: &Path) -> i64 {
    fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(now_ms)
}

fn collect_jsonl_files(root: &Path, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 || !root.is_dir() {
        return;
    }
    let Ok(read) = fs::read_dir(root) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_jsonl_files(&path, max_depth - 1, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jsonl"))
        {
            out.push(path);
        }
    }
}

fn short_project_name(cwd: &str) -> String {
    let trimmed = cwd.trim();
    if trimmed.is_empty() {
        return "未关联项目".to_owned();
    }
    trimmed.to_owned()
}

fn for_each_jsonl_line(path: &Path, mut on_line: impl FnMut(&str)) {
    let Ok(file) = File::open(path) else {
        return;
    };
    let mut reader = BufReader::with_capacity(64 * 1024, file);
    let mut buf = Vec::with_capacity(8 * 1024);
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                let trimmed = line.trim_end_matches(['\r', '\n']);
                if !trimmed.is_empty() {
                    on_line(trimmed);
                }
            }
        }
    }
}

/// 扫描单个 Claude Code `.jsonl` 会话日志（按 `message.id` 去重，保留最大 `output_tokens`）。
pub fn parse_claude_log_file(path: &Path, out: &mut Vec<UsageRecord>) {
    let fallback_ms = file_mtime_ms(path);
    let mut by_msg_id: HashMap<String, UsageRecord> = HashMap::new();
    let mut anonymous: Vec<UsageRecord> = Vec::new();
    let mut last_cwd = String::new();

    for_each_jsonl_line(path, |line| {
        if !line.contains("\"usage\"") {
            return;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if let Some(cwd) = val.get("cwd").and_then(Value::as_str) {
            if !cwd.trim().is_empty() {
                last_cwd = cwd.to_owned();
            }
        }
        if val.get("type").and_then(Value::as_str) != Some("assistant") {
            return;
        }
        let Some(msg) = val.get("message") else {
            return;
        };
        let Some(usage) = msg.get("usage") else {
            return;
        };
        let input_tokens = usage
            .get("input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = usage
            .get("output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_read_tokens = usage
            .get("cache_read_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_write_tokens = usage
            .get("cache_creation_input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if input_tokens == 0
            && output_tokens == 0
            && cache_read_tokens == 0
            && cache_write_tokens == 0
        {
            return;
        }
        let timestamp_ms = val
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_timestamp_ms)
            .unwrap_or(fallback_ms);
        let model = msg
            .get("model")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let rec = UsageRecord {
            timestamp_ms,
            day_key: timestamp_ms_to_day_key(timestamp_ms),
            agent: "Claude Code".to_owned(),
            model,
            project: short_project_name(&last_cwd),
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens,
        };
        if let Some(msg_id) = msg
            .get("id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            let replace = by_msg_id
                .get(msg_id)
                .is_none_or(|prev| rec.output_tokens >= prev.output_tokens);
            if replace {
                by_msg_id.insert(msg_id.to_owned(), rec);
            }
        } else {
            anonymous.push(rec);
        }
    });
    out.extend(by_msg_id.into_values());
    out.extend(anonymous);
}

/// 扫描单个 Codex rollout `.jsonl` 日志（按累计高水位计算每次请求增量）。
pub fn parse_codex_log_file(path: &Path, out: &mut Vec<UsageRecord>) {
    let fallback_ms = file_mtime_ms(path);
    let mut cwd = String::new();
    let mut model = String::new();
    let mut prev_total: Option<(u64, u64, u64, u64)> = None;

    for_each_jsonl_line(path, |line| {
        if !(line.contains("session_meta")
            || line.contains("turn_context")
            || line.contains("token_count"))
        {
            return;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        let payload = val.get("payload");
        match event_type {
            "session_meta" => {
                if let Some(p) = payload {
                    if let Some(c) = p.get("cwd").and_then(Value::as_str) {
                        cwd = c.to_owned();
                    }
                    if let Some(m) = p.get("model").and_then(Value::as_str) {
                        model = m.to_owned();
                    }
                }
            }
            "turn_context" => {
                if let Some(p) = payload {
                    if let Some(c) = p.get("cwd").and_then(Value::as_str) {
                        if !c.trim().is_empty() {
                            cwd = c.to_owned();
                        }
                    }
                    if let Some(m) = p.get("model").and_then(Value::as_str) {
                        if !m.trim().is_empty() {
                            model = m.to_owned();
                        }
                    }
                }
            }
            "event_msg" => {
                let Some(p) = payload else {
                    return;
                };
                if p.get("type").and_then(Value::as_str) != Some("token_count") {
                    return;
                }
                let Some(info) = p.get("info") else {
                    return;
                };
                let parse_tuple = |obj: &Value| -> (u64, u64, u64, u64) {
                    let raw_in = obj.get("input_tokens").and_then(Value::as_u64).unwrap_or(0);
                    let cached = obj
                        .get("cached_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let cache_w = obj
                        .get("cache_write_input_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    let out_t = obj
                        .get("output_tokens")
                        .and_then(Value::as_u64)
                        .unwrap_or(0);
                    // Codex input_tokens 包含 cached 部分
                    let uncached_in = raw_in.saturating_sub(cached).saturating_sub(cache_w);
                    (uncached_in, out_t, cached, cache_w)
                };
                let delta = if let Some(total_obj) = info.get("total_token_usage") {
                    let cur = parse_tuple(total_obj);
                    let d = match prev_total {
                        Some(prev) => (
                            cur.0.saturating_sub(prev.0),
                            cur.1.saturating_sub(prev.1),
                            cur.2.saturating_sub(prev.2),
                            cur.3.saturating_sub(prev.3),
                        ),
                        None => cur,
                    };
                    prev_total = Some(cur);
                    d
                } else if let Some(last_obj) = info.get("last_token_usage") {
                    parse_tuple(last_obj)
                } else {
                    return;
                };
                if delta == (0, 0, 0, 0) {
                    return;
                }
                let timestamp_ms = val
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .and_then(parse_iso_timestamp_ms)
                    .unwrap_or(fallback_ms);
                out.push(UsageRecord {
                    timestamp_ms,
                    day_key: timestamp_ms_to_day_key(timestamp_ms),
                    agent: "Codex".to_owned(),
                    model: model.clone(),
                    project: short_project_name(&cwd),
                    input_tokens: delta.0,
                    output_tokens: delta.1,
                    cache_read_tokens: delta.2,
                    cache_write_tokens: delta.3,
                });
            }
            _ => {}
        }
    });
}

/// 扫描单个 Pi `.jsonl` 会话日志。
pub fn parse_pi_log_file(path: &Path, out: &mut Vec<UsageRecord>) {
    let fallback_ms = file_mtime_ms(path);
    let mut cwd = String::new();
    let mut model = String::new();

    for_each_jsonl_line(path, |line| {
        if !(line.contains("\"session\"")
            || line.contains("\"usage\"")
            || line.contains("\"model\""))
        {
            return;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            return;
        };
        if val.get("type").and_then(Value::as_str) == Some("session") {
            if let Some(c) = val.get("cwd").and_then(Value::as_str) {
                cwd = c.to_owned();
            }
            if let Some(m) = val.get("model").and_then(Value::as_str) {
                model = m.to_owned();
            }
            return;
        }
        if let Some(m) = val
            .get("modelId")
            .or_else(|| val.get("model"))
            .and_then(Value::as_str)
        {
            if !m.trim().is_empty() {
                model = m.to_owned();
            }
        }
        let msg = val.get("message");
        let usage = msg
            .and_then(|m| m.get("usage"))
            .or_else(|| val.get("usage"));
        let Some(u) = usage else {
            return;
        };
        let input_tokens = u
            .get("input")
            .or_else(|| u.get("input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = u
            .get("output")
            .or_else(|| u.get("output_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_read_tokens = u
            .get("cacheRead")
            .or_else(|| u.get("cache_read_input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_write_tokens = u
            .get("cacheWrite")
            .or_else(|| u.get("cache_creation_input_tokens"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if input_tokens == 0
            && output_tokens == 0
            && cache_read_tokens == 0
            && cache_write_tokens == 0
        {
            return;
        }
        let msg_model = msg
            .and_then(|m| m.get("model"))
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| model.clone());
        let timestamp_ms = val
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(parse_iso_timestamp_ms)
            .or_else(|| val.get("timestamp").and_then(Value::as_i64))
            .unwrap_or(fallback_ms);
        out.push(UsageRecord {
            timestamp_ms,
            day_key: timestamp_ms_to_day_key(timestamp_ms),
            agent: "Pi".to_owned(),
            model: msg_model,
            project: short_project_name(&cwd),
            input_tokens,
            output_tokens,
            cache_read_tokens,
            cache_write_tokens,
        });
    });
}

fn collect_home_dirs(wsl_distros: &[String]) -> Vec<PathBuf> {
    let mut homes = Vec::new();
    if let Some(p) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let path = PathBuf::from(p);
        if path.is_dir() {
            homes.push(path);
        }
    }
    for distro in wsl_distros {
        let d = distro.trim();
        if d.is_empty() {
            continue;
        }
        let wsl_home = PathBuf::from(format!(r"\\wsl$\{d}\home"));
        if let Ok(entries) = fs::read_dir(&wsl_home) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    homes.push(path);
                }
            }
        }
    }
    homes
}

/// 扫描本机与指定 WSL 发行版中的 Claude Code / Codex / Pi 全部会话日志。
///
/// 该函数执行磁盘 I/O，**必须仅在后台线程调用**。
pub fn scan_local_usage(wsl_distros: &[String]) -> UsageScanResult {
    let homes = collect_home_dirs(wsl_distros);
    let mut records = Vec::new();
    let mut sources = Vec::new();

    // Claude Code
    let mut claude_files = Vec::new();
    let mut claude_locs = Vec::new();
    for home in &homes {
        let dir = home.join(".claude").join("projects");
        if dir.is_dir() {
            claude_locs.push(dir.to_string_lossy().into_owned());
            collect_jsonl_files(&dir, 4, &mut claude_files);
        }
    }
    let before = records.len();
    for file in &claude_files {
        parse_claude_log_file(file, &mut records);
    }
    sources.push(UsageLogSourceStatus {
        agent: "Claude Code".to_owned(),
        files_scanned: claude_files.len(),
        records_found: records.len() - before,
        locations: claude_locs,
    });

    // Codex
    let mut codex_files = Vec::new();
    let mut codex_locs = Vec::new();
    for home in &homes {
        let dir = home.join(".codex").join("sessions");
        if dir.is_dir() {
            codex_locs.push(dir.to_string_lossy().into_owned());
            collect_jsonl_files(&dir, 5, &mut codex_files);
        }
    }
    let before = records.len();
    for file in &codex_files {
        parse_codex_log_file(file, &mut records);
    }
    sources.push(UsageLogSourceStatus {
        agent: "Codex".to_owned(),
        files_scanned: codex_files.len(),
        records_found: records.len() - before,
        locations: codex_locs,
    });

    // Pi
    let mut pi_files = Vec::new();
    let mut pi_locs = Vec::new();
    for home in &homes {
        let dir = home.join(".pi").join("agent").join("sessions");
        if dir.is_dir() {
            pi_locs.push(dir.to_string_lossy().into_owned());
            collect_jsonl_files(&dir, 4, &mut pi_files);
        }
    }
    let before = records.len();
    for file in &pi_files {
        parse_pi_log_file(file, &mut records);
    }
    sources.push(UsageLogSourceStatus {
        agent: "Pi".to_owned(),
        files_scanned: pi_files.len(),
        records_found: records.len() - before,
        locations: pi_locs,
    });

    UsageScanResult {
        records,
        sources,
        synced_at_ms: now_ms(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_codex_and_pi_logs_from_temp_dir() {
        let root = std::env::temp_dir().join(format!("arcpi-usage-test-{}", now_ms()));
        let _ = fs::create_dir_all(&root);

        let claude_file = root.join("claude.jsonl");
        fs::write(
            &claude_file,
            concat!(
                r#"{"type":"assistant","timestamp":"2026-12-26T01:00:00Z","cwd":"E:\\proj\\a","message":{"id":"m1","model":"claude-sonnet-4","usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":500,"cache_creation_input_tokens":50}}}"#,
                "\n",
                r#"{"type":"assistant","timestamp":"2026-12-26T01:00:01Z","cwd":"E:\\proj\\a","message":{"id":"m1","model":"claude-sonnet-4","usage":{"input_tokens":100,"output_tokens":80,"cache_read_input_tokens":500,"cache_creation_input_tokens":50}}}"#,
                "\n"
            ),
        )
        .expect("write claude");
        let mut recs = Vec::new();
        parse_claude_log_file(&claude_file, &mut recs);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].output_tokens, 80);
        assert_eq!(recs[0].cache_read_tokens, 500);
        assert_eq!(recs[0].day_key, "2026-12-26");

        let codex_file = root.join("codex.jsonl");
        fs::write(
            &codex_file,
            concat!(
                r#"{"type":"session_meta","payload":{"cwd":"E:\\proj\\b"}}"#,
                "\n",
                r#"{"type":"turn_context","payload":{"model":"gpt-5-codex"}}"#,
                "\n",
                r#"{"type":"event_msg","timestamp":"2026-12-26T02:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":600,"output_tokens":100}}}}"#,
                "\n",
                r#"{"type":"event_msg","timestamp":"2026-12-26T02:05:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1500,"cached_input_tokens":900,"output_tokens":160}}}}"#,
                "\n"
            ),
        )
        .expect("write codex");
        let mut codex_recs = Vec::new();
        parse_codex_log_file(&codex_file, &mut codex_recs);
        assert_eq!(codex_recs.len(), 2);
        assert_eq!(codex_recs[0].input_tokens, 400);
        assert_eq!(codex_recs[0].cache_read_tokens, 600);
        assert_eq!(codex_recs[1].input_tokens, 200);
        assert_eq!(codex_recs[1].output_tokens, 60);

        let pi_file = root.join("pi.jsonl");
        fs::write(
            &pi_file,
            concat!(
                r#"{"type":"session","cwd":"/home/dev/pi-app","model":"deepseek-chat"}"#,
                "\n",
                r#"{"type":"message","timestamp":"2026-12-26T03:00:00Z","message":{"usage":{"input":300,"output":90,"cacheRead":120,"cacheWrite":0}}}"#,
                "\n"
            ),
        )
        .expect("write pi");
        let mut pi_recs = Vec::new();
        parse_pi_log_file(&pi_file, &mut pi_recs);
        assert_eq!(pi_recs.len(), 1);
        assert_eq!(pi_recs[0].agent, "Pi");
        assert_eq!(pi_recs[0].project, "/home/dev/pi-app");
        assert_eq!(pi_recs[0].cache_read_tokens, 120);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn estimates_model_cost_and_cache_savings() {
        let (cost, saved) = estimate_record_cost_usd("claude-sonnet-4", 1_000_000, 0, 1_000_000, 0);
        assert!((cost.expect("priced") - 3.3).abs() < 1e-6);
        assert!((saved - 2.7).abs() < 1e-6);

        let (unknown, saved_unknown) =
            estimate_record_cost_usd("custom-local-llm", 10_000, 5_000, 0, 0);
        assert!(unknown.is_none());
        assert_eq!(saved_unknown, 0.0);
    }

    #[test]
    fn usage_log_parser_skips_invalid_utf8_line_and_reads_following_records() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "arcpi-usage-utf8-test-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&root).expect("create temp dir");
        let file = root.join("claude_bad_utf8.jsonl");
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"\xff\xfe bad utf8 line\n");
        bytes.extend_from_slice(
            br#"{"type":"assistant","cwd":"E:\\proj","timestamp":"2026-12-26T03:00:00Z","message":{"id":"m1","model":"claude-sonnet-4","usage":{"input_tokens":100,"output_tokens":20}}}"#,
        );
        bytes.push(b'\n');
        fs::write(&file, &bytes).expect("write mixed utf8");

        let mut recs = Vec::new();
        parse_claude_log_file(&file, &mut recs);
        assert_eq!(recs.len(), 1);
        assert_eq!(recs[0].input_tokens, 100);
        assert_eq!(recs[0].output_tokens, 20);
        let _ = fs::remove_dir_all(&root);
    }
}
