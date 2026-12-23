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
}
