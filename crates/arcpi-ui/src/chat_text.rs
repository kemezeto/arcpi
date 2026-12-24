//! 对话文本截断与标签辅助逻辑。

use crate::fm_state::{permission_mode_label, ChatThread};

/// 活跃会话右下角模型按钮显示名：优先实时模型目录的 displayName，其次 config/live/launch 原始值。
pub fn active_model_label(thread: &ChatThread, fallback: &str) -> String {
    let raw_model_label = thread
        .launch_model
        .clone()
        .filter(|m| !m.trim().is_empty())
        .or_else(|| thread.config_model.clone())
        .or_else(|| thread.telemetry.live_model.clone())
        .filter(|m| !m.trim().is_empty());
    raw_model_label
        .as_deref()
        .and_then(|model| {
            let catalog = &thread.model_catalog;
            catalog
                .iter()
                .find(|info| info.value.eq_ignore_ascii_case(model))
                .or_else(|| {
                    catalog
                        .iter()
                        .find(|info| info.display_name.eq_ignore_ascii_case(model))
                })
                .or_else(|| {
                    let matches: Vec<_> = catalog
                        .iter()
                        .filter(|info| {
                            info.resolved_model
                                .as_deref()
                                .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
                        })
                        .collect();
                    matches
                        .iter()
                        .copied()
                        .find(|info| {
                            info.resolved_model
                                .as_deref()
                                .is_some_and(|resolved| resolved.eq_ignore_ascii_case(&info.value))
                        })
                        .or_else(|| {
                            matches
                                .iter()
                                .copied()
                                .find(|info| info.value.eq_ignore_ascii_case("default"))
                        })
                        .or_else(|| matches.first().copied())
                })
                .map(|info| {
                    if info.display_name.trim().is_empty() {
                        info.value.clone()
                    } else if !info.value.contains('/')
                        && !info.value.eq_ignore_ascii_case("default")
                        && !info.display_name.eq_ignore_ascii_case(&info.value)
                        && !info
                            .display_name
                            .to_ascii_lowercase()
                            .starts_with(&format!("{} ", info.value.to_ascii_lowercase()))
                    {
                        let mut chars = info.value.chars();
                        let alias = match chars.next() {
                            Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                            None => info.value.clone(),
                        };
                        format!("{alias} · {}", info.display_name)
                    } else {
                        info.display_name.clone()
                    }
                })
        })
        .or_else(|| {
            raw_model_label.map(|model| {
                if model == "default" {
                    "默认模型".to_owned()
                } else {
                    model
                }
            })
        })
        .unwrap_or_else(|| fallback.to_owned())
}

/// 活跃会话权限按钮显示名：优先 CLI 实时回报/config 快照，其次新会话草稿默认。
pub fn active_approval_label(thread: &ChatThread, fallback: &str) -> String {
    thread
        .config_permission
        .or(thread.launch_permission)
        .map(permission_mode_label)
        .unwrap_or(fallback)
        .to_owned()
}

/// 组装会话内切换 Agent 后的首条消息：把继承的历史对话与最近工具调用作为上下文前缀交给新 Agent，
/// 用户界面仍只显示用户输入的本轮原文。
pub fn build_handoff_prompt(
    from_agent: &str,
    to_agent: &str,
    history: &[(String, String)],
    tool_summaries: &[String],
    prompt: &str,
) -> Option<String> {
    const PER_MESSAGE_LIMIT: usize = 4000;
    const TOTAL_LIMIT: usize = 16000;
    const MAX_TOOLS: usize = 10;
    const TOOL_LINE_LIMIT: usize = 160;
    let mut transcript = String::new();
    for (role, content) in history {
        let content = content.trim();
        if content.is_empty() {
            continue;
        }
        let role_label = if role.eq_ignore_ascii_case("user") {
            "用户"
        } else if role.eq_ignore_ascii_case("assistant") {
            "助手"
        } else {
            continue;
        };
        let mut snippet: String = content.chars().take(PER_MESSAGE_LIMIT).collect();
        if content.chars().count() > PER_MESSAGE_LIMIT {
            snippet.push('…');
        }
        transcript.push_str(role_label);
        transcript.push('：');
        transcript.push_str(&snippet);
        transcript.push_str("\n\n");
    }
    if transcript.trim().is_empty() {
        return None;
    }
    if transcript.chars().count() > TOTAL_LIMIT {
        let tail: String = transcript
            .chars()
            .rev()
            .take(TOTAL_LIMIT)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        transcript = tail;
    }
    let mut tools_section = String::new();
    for line in tool_summaries
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .take(MAX_TOOLS)
    {
        let mut snippet: String = line.chars().take(TOOL_LINE_LIMIT).collect();
        if line.chars().count() > TOOL_LINE_LIMIT {
            snippet.push('…');
        }
        tools_section.push_str("- ");
        tools_section.push_str(&snippet);
        tools_section.push('\n');
    }
    let header = if from_agent.eq_ignore_ascii_case(to_agent) {
        "[对话交接] 以下是继承的历史对话，请将其作为上下文继续，不要复述历史，直接回应用户的最新消息。"
            .to_owned()
    } else {
        format!(
            "[对话交接] 本会话已从 {from_agent} 切换到 {to_agent}。以下是继承的历史对话，请将其作为上下文继续，不要复述历史，直接回应用户的最新消息。"
        )
    };
    let mut context = transcript;
    if !tools_section.is_empty() {
        context.push_str("[最近工具调用]\n");
        context.push_str(&tools_section);
        context.push('\n');
    }
    Some(format!("{header}\n\n{context}[当前用户消息]\n{prompt}"))
}

/// 按字符边界截断长回复的多段内容，超出部分以省略号结尾。
pub fn truncate_parts_for_display(
    parts: &[(bool, String)],
    max_chars: usize,
) -> Vec<(bool, String)> {
    let mut remaining = max_chars;
    let mut out = Vec::new();
    for (is_code, text) in parts {
        if remaining == 0 {
            break;
        }
        let count = text.chars().count();
        if count <= remaining {
            out.push((*is_code, text.clone()));
            remaining -= count;
        } else {
            let clipped: String = text.chars().take(remaining).collect();
            out.push((*is_code, format!("{clipped}\n…")));
            remaining = 0;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::AgentModelInfo;

    fn catalog_with_shared_resolution() -> Vec<AgentModelInfo> {
        let entry = |value: &str, display: &str| AgentModelInfo {
            value: value.to_owned(),
            resolved_model: Some("ollama-cloud/deepseek".to_owned()),
            display_name: display.to_owned(),
            description: String::new(),
            supports_effort: true,
            supported_effort_levels: Vec::new(),
            supports_fast_mode: false,
            supports_auto_mode: false,
        };
        vec![
            entry("default", "Default (recommended)"),
            entry("opus", "ollama-cloud/deepseek"),
            entry("ollama-cloud/deepseek", "DeepSeek"),
        ]
    }

    #[test]
    fn active_model_label_prefers_requested_alias_over_shared_resolved_model() {
        let mut thread = ChatThread::sample_for("hi");
        thread.model_catalog = catalog_with_shared_resolution();
        thread.launch_model = Some("opus".to_owned());
        thread.config_model = Some("ollama-cloud/deepseek".to_owned());
        assert_eq!(
            active_model_label(&thread, "fallback"),
            "Opus · ollama-cloud/deepseek"
        );

        thread.launch_model = None;
        assert_eq!(active_model_label(&thread, "fallback"), "DeepSeek");

        thread.config_model = Some("default".to_owned());
        assert_eq!(
            active_model_label(&thread, "fallback"),
            "Default (recommended)"
        );
    }

    #[test]
    fn handoff_prompt_includes_history_tools_and_latest_message() {
        let history = vec![
            ("user".to_owned(), "帮我检查构建".to_owned()),
            ("assistant".to_owned(), "构建已通过".to_owned()),
            ("tool".to_owned(), "ignored".to_owned()),
        ];
        let tools = vec!["Bash(cargo test) [ok]".to_owned()];
        let prompt = build_handoff_prompt("Claude Code", "Codex", &history, &tools, "继续修复测试")
            .expect("handoff prompt");
        assert!(prompt.contains("从 Claude Code 切换到 Codex"));
        assert!(prompt.contains("用户：帮我检查构建"));
        assert!(prompt.contains("助手：构建已通过"));
        assert!(!prompt.contains("ignored"));
        assert!(prompt.contains("[最近工具调用]\n- Bash(cargo test) [ok]"));
        assert!(prompt.ends_with("[当前用户消息]\n继续修复测试"));
        assert!(build_handoff_prompt("Claude Code", "Codex", &[], &[], "hi").is_none());

        let same_agent = build_handoff_prompt("Claude Code", "Claude Code", &history, &[], "继续")
            .expect("same-agent handoff");
        assert!(same_agent.contains("以下是继承的历史对话"));
        assert!(!same_agent.contains("切换到"));
    }
}
