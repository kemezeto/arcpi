//! 对话文本截断与标签辅助逻辑。

use crate::fm_state::{permission_mode_label, ChatThread};

/// 活跃会话右下角模型按钮显示名：优先实时模型目录的 displayName，其次 config/live/launch 原始值。
pub fn active_model_label(thread: &ChatThread, fallback: &str) -> String {
    let raw_model_label = thread
        .config_model
        .clone()
        .or_else(|| thread.telemetry.live_model.clone())
        .or_else(|| thread.launch_model.clone())
        .filter(|m| !m.trim().is_empty());
    raw_model_label
        .as_deref()
        .and_then(|model| {
            thread
                .model_catalog
                .iter()
                .find(|info| {
                    info.value.eq_ignore_ascii_case(model)
                        || info
                            .resolved_model
                            .as_deref()
                            .is_some_and(|resolved| resolved.eq_ignore_ascii_case(model))
                        || info.display_name.eq_ignore_ascii_case(model)
                })
                .map(|info| {
                    if info.display_name.trim().is_empty() {
                        info.value.clone()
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
