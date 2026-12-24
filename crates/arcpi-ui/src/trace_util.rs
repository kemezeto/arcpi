use crate::fm_state::{ChatMessageItem, ChatThread, TraceGroup, TraceKind};

pub(crate) fn ensure_current_trace_group(thread: &mut ChatThread, next_id: u64) -> &mut TraceGroup {
    let existing_idx = match thread.items.len() {
        0 => None,
        n => {
            let last = n - 1;
            if matches!(thread.items.get(last), Some(ChatMessageItem::Trace(_))) {
                Some(last)
            } else if last > 0
                && matches!(
                    thread.items.get(last),
                    Some(ChatMessageItem::Assistant { .. })
                )
                && matches!(thread.items.get(last - 1), Some(ChatMessageItem::Trace(_)))
            {
                Some(last - 1)
            } else {
                None
            }
        }
    };

    let idx = match existing_idx {
        Some(i) => i,
        None => {
            let insert_idx =
                if matches!(thread.items.last(), Some(ChatMessageItem::Assistant { .. })) {
                    thread.items.len().saturating_sub(1)
                } else {
                    thread.items.len()
                };
            thread.items.insert(
                insert_idx,
                ChatMessageItem::Trace(TraceGroup {
                    id: next_id,
                    summary: "执行中…".to_owned(),
                    expanded: true,
                    steps: Vec::new(),
                }),
            );
            insert_idx
        }
    };
    match &mut thread.items[idx] {
        ChatMessageItem::Trace(group) => group,
        _ => unreachable!("verified Trace index"),
    }
}

pub(crate) fn refresh_trace_summary(group: &mut TraceGroup) {
    let mut thoughts = 0usize;
    let mut reads = 0usize;
    let mut cmds = 0usize;
    let mut edits = 0usize;
    let mut tools = 0usize;
    let mut subagents = 0usize;
    for s in &group.steps {
        match s.kind {
            TraceKind::Thought => thoughts += 1,
            TraceKind::ReadFile => reads += 1,
            TraceKind::RunCommand => cmds += 1,
            TraceKind::EditFile => edits += 1,
            TraceKind::CallTool | TraceKind::SearchFiles | TraceKind::WebFetch => tools += 1,
            TraceKind::Subagent => subagents += 1,
        }
    }
    let mut parts = Vec::new();
    if thoughts > 0 {
        parts.push(format!("思考 {thoughts} 次"));
    }
    if reads > 0 {
        parts.push(format!("读取 {reads} 个文件"));
    }
    if cmds > 0 {
        parts.push(format!("运行 {cmds} 条命令"));
    }
    if edits > 0 {
        parts.push(format!("编辑 {edits} 个文件"));
    }
    if tools > 0 {
        parts.push(format!("调用 {tools} 次工具"));
    }
    if subagents > 0 {
        parts.push(format!("子 Agent {subagents} 个"));
    }
    group.summary = if parts.is_empty() {
        "执行中…".to_owned()
    } else {
        parts.join(" · ")
    };
}

pub(crate) fn map_tool_kind_and_label(name: &str) -> (TraceKind, &'static str) {
    if name.starts_with("mcp__") {
        return (TraceKind::CallTool, "调用 MCP");
    }
    match name {
        "Read" | "read_file" => (TraceKind::ReadFile, "读取了"),
        "Bash" | "PowerShell" | "run_command" => (TraceKind::RunCommand, "运行了"),
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => (TraceKind::EditFile, "编辑了"),
        "Grep" | "Glob" | "LS" => (TraceKind::SearchFiles, "搜索了"),
        "WebFetch" | "WebSearch" => (TraceKind::WebFetch, "联网检索"),
        "Task" | "Agent" => (TraceKind::CallTool, "调用子 Agent"),
        "TodoWrite" | "TodoRead" => (TraceKind::CallTool, "更新计划"),
        "TaskStop" | "KillShell" => (TraceKind::RunCommand, "停止任务"),
        _ => (TraceKind::CallTool, "调用工具"),
    }
}

pub(crate) fn summarize_inline(raw: &str) -> String {
    let flat = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = flat.chars();
    let head: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

/// 轻量提取 JSON 对象中指定字符串字段的值（避免给 `arcpi-ui` 新增 `serde_json` 依赖）。
fn extract_json_string_field(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let start = json.find(&needle)? + needle.len();
    let rest = json[start..].trim_start();
    let after_colon = rest.strip_prefix(':')?.trim_start();
    let mut chars = after_colon.strip_prefix('"')?.chars();
    let mut out = String::new();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next()? {
                'n' => out.push(' '),
                'r' | 't' => out.push(' '),
                other => out.push(other),
            },
            '"' => return Some(out),
            other => out.push(other),
        }
    }
    None
}

pub(crate) fn summarize_tool_input(name: &str, input_json: &str) -> String {
    for key in [
        "file_path",
        "path",
        "command",
        "pattern",
        "url",
        "query",
        "description",
        "subagent_type",
        "prompt",
    ] {
        if let Some(s) = extract_json_string_field(input_json, key) {
            return summarize_inline(&s);
        }
    }
    format!("{name} {}", summarize_inline(input_json))
}

/// 将实时流式耗时格式化为紧凑文本（`0.4s` / `12.3s` / `1m 05s`）。
pub fn format_elapsed(secs: f32) -> String {
    let clamped = secs.max(0.0);
    if clamped < 60.0 {
        format!("{clamped:.1}s")
    } else {
        let total = clamped.floor() as u64;
        let mins = total / 60;
        let rem = total % 60;
        format!("{mins}m {rem:02}s")
    }
}
