use arcpi_contract::AgentEvent;
use serde_json::Value;

pub const MAX_WARNING_SNIPPET_CHARS: usize = 256;

pub fn truncate_snippet(raw: &str) -> String {
    let trimmed = raw.trim();
    let count = trimmed.chars().count();
    if count <= MAX_WARNING_SNIPPET_CHARS {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_WARNING_SNIPPET_CHARS).collect();
    out.push_str("...");
    out
}

pub fn protocol_warning(raw: &str, reason: impl Into<String>) -> AgentEvent {
    AgentEvent::ProtocolWarning {
        raw_snippet: truncate_snippet(raw),
        reason: reason.into(),
    }
}

pub fn parse_json_line(line: &str) -> Result<Value, Box<AgentEvent>> {
    serde_json::from_str::<Value>(line)
        .map_err(|err| Box::new(protocol_warning(line, format!("JSONL 解析失败: {err}"))))
}

/// 提取工具输入中可能自带的局部变更预览（仅针对工具事件自身，无独立 Git 逻辑）。
pub fn extract_inline_diff(input: &Value) -> Option<String> {
    if let Some(patch) = input.get("patch").and_then(Value::as_str) {
        if !patch.trim().is_empty() {
            return Some(patch.to_owned());
        }
    }
    let old = input
        .get("old_string")
        .or_else(|| input.get("old_str"))
        .and_then(Value::as_str);
    let new = input
        .get("new_string")
        .or_else(|| input.get("new_str"))
        .and_then(Value::as_str);
    match (old, new) {
        (Some(o), Some(n)) => {
            let mut lines = Vec::new();
            for l in o.lines() {
                lines.push(format!("- {l}"));
            }
            for l in n.lines() {
                lines.push(format!("+ {l}"));
            }
            if lines.is_empty() {
                None
            } else {
                Some(lines.join("\n"))
            }
        }
        _ => None,
    }
}
