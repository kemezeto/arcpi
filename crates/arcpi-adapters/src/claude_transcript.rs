//! 读取 Claude Code 落盘的 `.jsonl` 会话日志（对齐 Kettu `running-total.ts` 与 `model-requests/claude.ts`）。
//!
//! 职责：
//! 1. 根据 `cwd` 与 `external_session_id` 定位 `~/.claude/projects/<encoded>/<id>.jsonl`；
//! 2. 解析末条 `{"type":"cost-state"}` 作为 `--resume` 防双倍计数的基线 `modelUsage`；
//! 3. 按 `message.id` 去重汇总 `assistant` 用量与最近 50 条单次请求明细（最新在前）。

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use arcpi_contract::{ModelUsageSnapshot, RequestMetric, TranscriptTelemetry};
use serde_json::Value;

const MAX_RECENT_REQUESTS: usize = 50;

/// 将 USD 浮点金额转换为整数微美元（1 USD = 1_000_000 micro-USD），便于 `Eq` 与无误差累加。
pub fn usd_to_microusd(usd: f64) -> Option<u64> {
    if !usd.is_finite() || usd < 0.0 {
        return None;
    }
    Some((usd * 1_000_000.0).round() as u64)
}

/// 将项目工作目录编码为 Claude Code `~/.claude/projects/` 下的文件夹名。
pub fn encode_claude_project_folder(cwd: &str) -> String {
    cwd.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '-'
            }
        })
        .collect()
}

fn is_safe_session_id(session_id: &str) -> bool {
    let trimmed = session_id.trim();
    !trimmed.is_empty()
        && trimmed.len() <= 128
        && trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// 解析 `~/.claude/projects` 根目录。
pub fn claude_projects_root() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)?;
    Some(home.join(".claude").join("projects"))
}

/// 定位某个会话的 `.jsonl` 日志文件（先按编码目录直达，再兜底扫描兄弟目录，严防路径穿越）。
pub fn find_claude_transcript(root: &Path, cwd: &str, session_id: &str) -> Option<PathBuf> {
    if !is_safe_session_id(session_id) || !root.is_dir() {
        return None;
    }
    let file_name = format!("{}.jsonl", session_id.trim());
    let direct = root
        .join(encode_claude_project_folder(cwd.trim()))
        .join(&file_name);
    if direct.is_file() {
        return Some(direct);
    }
    let entries = fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            let candidate = p.join(&file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// 从 `modelUsage` JSON 对象解析各模型累计快照。
pub fn parse_model_usage_map(val: &Value) -> BTreeMap<String, ModelUsageSnapshot> {
    let mut out = BTreeMap::new();
    let Some(obj) = val.as_object() else {
        return out;
    };
    for (model, entry) in obj {
        let input_tokens = entry
            .get("inputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let output_tokens = entry
            .get("outputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_read_tokens = entry
            .get("cacheReadInputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let cache_creation_tokens = entry
            .get("cacheCreationInputTokens")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let context_window = entry
            .get("contextWindow")
            .and_then(Value::as_u64)
            .filter(|w| *w > 0);
        let cost_microusd = entry
            .get("costUSD")
            .and_then(Value::as_f64)
            .and_then(usd_to_microusd);
        out.insert(
            model.clone(),
            ModelUsageSnapshot {
                input_tokens,
                output_tokens,
                cache_read_tokens,
                cache_creation_tokens,
                context_window,
                cost_microusd,
            },
        );
    }
    out
}

/// 计算两组 `modelUsage` 累计快照的增量（对齐 Kettu `spentSince`）。
pub fn spent_since_model_usage(
    now: &BTreeMap<String, ModelUsageSnapshot>,
    before: &BTreeMap<String, ModelUsageSnapshot>,
) -> BTreeMap<String, ModelUsageSnapshot> {
    let mut delta = BTreeMap::new();
    for (model, cur) in now {
        let prev = before.get(model);
        let d = ModelUsageSnapshot {
            input_tokens: cur
                .input_tokens
                .saturating_sub(prev.map_or(0, |p| p.input_tokens)),
            output_tokens: cur
                .output_tokens
                .saturating_sub(prev.map_or(0, |p| p.output_tokens)),
            cache_read_tokens: cur
                .cache_read_tokens
                .saturating_sub(prev.map_or(0, |p| p.cache_read_tokens)),
            cache_creation_tokens: cur
                .cache_creation_tokens
                .saturating_sub(prev.map_or(0, |p| p.cache_creation_tokens)),
            context_window: cur
                .context_window
                .or_else(|| prev.and_then(|p| p.context_window)),
            cost_microusd: match (cur.cost_microusd, prev.and_then(|p| p.cost_microusd)) {
                (Some(c), Some(p)) => Some(c.saturating_sub(p)),
                (Some(c), None) => Some(c),
                _ => None,
            },
        };
        let sum = d.input_tokens + d.output_tokens + d.cache_read_tokens + d.cache_creation_tokens;
        if sum > 0 || d.cost_microusd.is_some_and(|c| c > 0) {
            delta.insert(model.clone(), d);
        }
    }
    delta
}

/// 从 JSONL 读取器解析完整会话计量与最近请求明细（忽略损坏/半截行）。
pub fn parse_claude_transcript_reader(
    reader: impl BufRead,
    session_id: &str,
) -> TranscriptTelemetry {
    let mut cost_state: Option<BTreeMap<String, ModelUsageSnapshot>> = None;
    let mut last_model: Option<String> = None;
    let mut req_order: Vec<String> = Vec::new();
    let mut req_map: HashMap<String, RequestMetric> = HashMap::new();
    let mut fallback_idx = 0usize;

    for line in reader.lines().map_while(Result::ok) {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // 先做子串快筛，避免为无关工具大行分配 JSON 树
        if !trimmed.contains("\"cost-state\"") && !trimmed.contains("\"usage\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        match val.get("type").and_then(Value::as_str) {
            Some("cost-state") => {
                let sid_ok = val
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .is_none_or(|s| s == session_id || session_id.is_empty());
                if sid_ok {
                    if let Some(mu) = val.get("modelUsage") {
                        let parsed = parse_model_usage_map(mu);
                        if !parsed.is_empty() {
                            cost_state = Some(parsed);
                        }
                    }
                }
            }
            Some("assistant") => {
                let Some(msg) = val.get("message") else {
                    continue;
                };
                let Some(usage) = msg.get("usage") else {
                    continue;
                };
                let model = msg
                    .get("model")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("<synthetic>"))
                    .map(str::to_owned);
                if model.is_some() {
                    last_model = model.clone();
                }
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
                let cache_creation_tokens = usage
                    .get("cache_creation_input_tokens")
                    .and_then(Value::as_u64)
                    .unwrap_or(0);
                if input_tokens + output_tokens + cache_read_tokens + cache_creation_tokens == 0 {
                    continue;
                }
                let req_id = msg
                    .get("id")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| {
                        fallback_idx += 1;
                        format!("req-{fallback_idx}")
                    });
                let timestamp = val
                    .get("timestamp")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                if !req_map.contains_key(&req_id) {
                    req_order.push(req_id.clone());
                }
                req_map.insert(
                    req_id.clone(),
                    RequestMetric {
                        request_id: req_id,
                        model,
                        timestamp,
                        input_tokens,
                        output_tokens,
                        cache_read_tokens,
                        cache_creation_tokens,
                        duration_ms: None,
                        first_token_ms: None,
                    },
                );
            }
            _ => {}
        }
    }

    let ordered_reqs: Vec<RequestMetric> = req_order
        .into_iter()
        .filter_map(|id| req_map.remove(&id))
        .collect();

    let mut tel = TranscriptTelemetry {
        last_model: last_model.clone(),
        ..TranscriptTelemetry::default()
    };

    if let Some(last) = ordered_reqs.last() {
        tel.last_input_tokens = last.input_tokens;
        tel.last_output_tokens = last.output_tokens;
        tel.last_cache_read_tokens = last.cache_read_tokens;
        tel.last_cache_creation_tokens = last.cache_creation_tokens;
    }

    if let Some(mu) = cost_state {
        let mut cost_sum = 0u64;
        let mut has_cost = false;
        let mut best_win: Option<(u64, u64)> = None;
        for (model, snap) in &mu {
            tel.total_input_tokens = tel.total_input_tokens.saturating_add(snap.input_tokens);
            tel.total_output_tokens = tel.total_output_tokens.saturating_add(snap.output_tokens);
            tel.total_cache_read_tokens = tel
                .total_cache_read_tokens
                .saturating_add(snap.cache_read_tokens);
            tel.total_cache_creation_tokens = tel
                .total_cache_creation_tokens
                .saturating_add(snap.cache_creation_tokens);
            if let Some(c) = snap.cost_microusd {
                cost_sum = cost_sum.saturating_add(c);
                has_cost = true;
            }
            if let Some(win) = snap.context_window {
                let score = if last_model.as_deref() == Some(model.as_str()) {
                    u64::MAX
                } else {
                    snap.input_tokens + snap.cache_read_tokens + snap.cache_creation_tokens
                };
                if best_win.is_none_or(|(best_s, _)| score > best_s) {
                    best_win = Some((score, win));
                }
            }
        }
        if has_cost {
            tel.total_cost_microusd = Some(cost_sum);
        }
        tel.context_window = best_win.map(|(_, w)| w);
        tel.model_usage = mu;
    } else {
        for r in &ordered_reqs {
            tel.total_input_tokens = tel.total_input_tokens.saturating_add(r.input_tokens);
            tel.total_output_tokens = tel.total_output_tokens.saturating_add(r.output_tokens);
            tel.total_cache_read_tokens = tel
                .total_cache_read_tokens
                .saturating_add(r.cache_read_tokens);
            tel.total_cache_creation_tokens = tel
                .total_cache_creation_tokens
                .saturating_add(r.cache_creation_tokens);
        }
        if last_model
            .as_deref()
            .is_some_and(|m| m.trim().to_ascii_lowercase().ends_with("[1m]"))
        {
            tel.context_window = Some(1_000_000);
        }
    }

    tel.recent_requests = ordered_reqs
        .into_iter()
        .rev()
        .take(MAX_RECENT_REQUESTS)
        .collect();
    tel
}

/// 构造读取 WSL 发行版内 Claude transcript 的 `wsl.exe` 参数（位置参数传递，避免 shell 拼接）。
pub fn build_wsl_transcript_read_args(
    distro: &str,
    posix_cwd: &str,
    session_id: &str,
) -> Option<Vec<String>> {
    if !arcpi_contract::is_safe_wsl_distro_name(distro) || !is_safe_session_id(session_id) {
        return None;
    }
    let encoded = encode_claude_project_folder(posix_cwd.trim());
    let script =
        r#"f="$HOME/.claude/projects/$1/$2.jsonl"; if [ -f "$f" ]; then cat "$f"; else exit 1; fi"#;
    let command = vec![
        "sh".to_owned(),
        "-c".to_owned(),
        script.to_owned(),
        "arcpi-transcript".to_owned(),
        encoded,
        session_id.trim().to_owned(),
    ];
    Some(crate::wsl::wsl_exec_args(distro, None, &command))
}

/// WSL transcript 读取的最长等待时间（超时终止 wsl.exe 并回退为无历史计量）。
const WSL_TRANSCRIPT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

fn wait_child_with_timeout(
    child: &mut std::process::Child,
    timeout: std::time::Duration,
) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) if std::time::Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn read_wsl_transcript(distro: &str, posix_cwd: &str, session_id: &str) -> Option<String> {
    let args = build_wsl_transcript_read_args(distro, posix_cwd, session_id)?;
    let exe = crate::wsl::resolve_wsl_executable();
    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn().ok()?;
    let stdout = child.stdout.take()?;
    let stderr = child.stderr.take()?;
    let stdout_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = BufReader::new(stdout).read_to_end(&mut buf);
        buf
    });
    let stderr_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = BufReader::new(stderr).read_to_end(&mut buf);
        buf
    });
    let status = wait_child_with_timeout(&mut child, WSL_TRANSCRIPT_TIMEOUT)?;
    let stdout = stdout_handle.join().ok()?;
    let _stderr = stderr_handle.join().ok()?;
    if !status.success() || stdout.is_empty() {
        return None;
    }
    let text = crate::wsl::decode_wsl_output(&stdout);
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// 从本机 `~/.claude/projects/` 读取指定会话的真实历史计量（文件不存在或解析失败返回 `None`）。
pub fn read_claude_transcript_telemetry(
    cwd: &str,
    external_session_id: &str,
) -> Option<TranscriptTelemetry> {
    if !is_safe_session_id(external_session_id) {
        return None;
    }
    if let Some((distro, posix_cwd)) = arcpi_contract::wsl_target_for_path(cwd) {
        let text = read_wsl_transcript(&distro, &posix_cwd, external_session_id)?;
        return Some(parse_claude_transcript_reader(
            std::io::Cursor::new(text),
            external_session_id,
        ));
    }
    let root = claude_projects_root()?;
    let path = find_claude_transcript(&root, cwd, external_session_id)?;
    let file = File::open(path).ok()?;
    Some(parse_claude_transcript_reader(
        BufReader::new(file),
        external_session_id,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn encodes_windows_project_path_and_guards_session_id() {
        assert_eq!(
            encode_claude_project_folder(r"E:\bio_inf\NN_VIZ"),
            "E--bio-inf-NN-VIZ"
        );
        assert!(is_safe_session_id("0540f23b-308a-479f-a945-2b5b1b4ec438"));
        assert!(!is_safe_session_id("../secret"));
        assert!(!is_safe_session_id("a/b"));
    }

    #[test]
    fn wsl_transcript_args_use_positional_paths_and_safe_ids() {
        let args = build_wsl_transcript_read_args("Ubuntu-24.04", "/home/dev/app", "sid-1")
            .expect("wsl args");
        assert!(args.windows(2).any(|pair| pair == ["-d", "Ubuntu-24.04"]));
        assert!(args.iter().any(|arg| arg == "arcpi-transcript"));
        assert!(args.iter().any(|arg| arg == "-home-dev-app"));
        assert!(args.iter().any(|arg| arg == "sid-1"));
        assert!(build_wsl_transcript_read_args("../bad", "/home/dev/app", "sid-1").is_none());
        assert!(
            build_wsl_transcript_read_args("Ubuntu-24.04", "/home/dev/app", "../bad").is_none()
        );
    }

    #[test]
    fn wait_child_with_timeout_returns_status_or_kills() {
        #[cfg(windows)]
        let mut quick = Command::new("cmd")
            .args(["/C", "exit", "0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn quick");
        #[cfg(not(windows))]
        let mut quick = Command::new("sh")
            .args(["-c", "exit 0"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn quick");
        let status = wait_child_with_timeout(&mut quick, std::time::Duration::from_secs(3))
            .expect("quick status");
        assert!(status.success());

        #[cfg(windows)]
        let mut slow = Command::new("cmd")
            .args(["/C", "ping", "-n", "30", "127.0.0.1"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn slow");
        #[cfg(not(windows))]
        let mut slow = Command::new("sh")
            .args(["-c", "sleep 30"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn slow");
        let started = std::time::Instant::now();
        assert!(
            wait_child_with_timeout(&mut slow, std::time::Duration::from_millis(100)).is_none()
        );
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
        assert!(slow.try_wait().ok().flatten().is_some());
    }

    #[test]
    fn parses_cost_state_deduplicates_assistant_requests_and_diffs_totals() {
        let jsonl = [
            r#"{"type":"assistant","timestamp":"2026-12-23T01:00:00Z","message":{"id":"msg_1","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":10,"cache_read_input_tokens":2000,"cache_creation_input_tokens":50}}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-23T01:00:02Z","message":{"id":"msg_1","model":"claude-sonnet-4-5","usage":{"input_tokens":100,"output_tokens":80,"cache_read_input_tokens":2000,"cache_creation_input_tokens":50}}}"#,
            r#"{"type":"assistant","timestamp":"2026-12-23T01:01:00Z","message":{"id":"msg_2","model":"claude-sonnet-4-5","usage":{"input_tokens":300,"output_tokens":120,"cache_read_input_tokens":5000,"cache_creation_input_tokens":0}}}"#,
            r#"{"type":"cost-state","sessionId":"sid-1","modelUsage":{"claude-sonnet-4-5":{"inputTokens":400,"outputTokens":200,"cacheReadInputTokens":7000,"cacheCreationInputTokens":50,"contextWindow":200000,"costUSD":0.042}}}"#,
            r#"{"broken-tail-line"#,
        ]
        .join("\n");

        let tel = parse_claude_transcript_reader(Cursor::new(jsonl), "sid-1");
        assert_eq!(tel.last_model.as_deref(), Some("claude-sonnet-4-5"));
        assert_eq!(tel.context_window, Some(200_000));
        assert_eq!(tel.total_input_tokens, 400);
        assert_eq!(tel.total_output_tokens, 200);
        assert_eq!(tel.total_cache_read_tokens, 7_000);
        assert_eq!(tel.total_cost_microusd, Some(42_000));
        assert_eq!(tel.recent_requests.len(), 2);
        // 最新请求在前，msg_1 去重后保留 80 output_tokens
        assert_eq!(tel.recent_requests[0].request_id, "msg_2");
        assert_eq!(tel.recent_requests[1].output_tokens, 80);

        let mut next = tel.model_usage.clone();
        if let Some(s) = next.get_mut("claude-sonnet-4-5") {
            s.input_tokens = 650;
            s.output_tokens = 310;
        }
        let delta = spent_since_model_usage(&next, &tel.model_usage);
        let d = delta.get("claude-sonnet-4-5").expect("delta present");
        assert_eq!(d.input_tokens, 250);
        assert_eq!(d.output_tokens, 110);
    }
}
