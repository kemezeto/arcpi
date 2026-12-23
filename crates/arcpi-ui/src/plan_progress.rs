//! 回合级计划进度提取（Plan Progress）：仅扫描当前回合，遇新用户消息即截断，绝不泄漏上轮计划。

use gpui::{div, prelude::*, px, AnyElement};

use crate::fm_state::{ChatMessageItem, TraceKind};
use crate::theme::{FmPalette, FS_12, R_8, R_FULL, S_12, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanProgressSnapshot {
    pub done: usize,
    pub total: usize,
    pub current: Option<String>,
    pub last_completed: Option<String>,
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(56)
        .collect()
}

fn parse_checklist_lines(text: &str) -> Vec<(bool, bool, String)> {
    // (done, in_progress, label)
    let mut items = Vec::new();
    for raw in text.lines() {
        let t = raw.trim();
        let (done, in_prog, rest) = if let Some(r) = t
            .strip_prefix("- [x] ")
            .or_else(|| t.strip_prefix("- [X] "))
            .or_else(|| t.strip_prefix("* [x] "))
            .or_else(|| t.strip_prefix("* [X] "))
        {
            (true, false, r)
        } else if let Some(r) = t
            .strip_prefix("- [/] ")
            .or_else(|| t.strip_prefix("- [~] "))
            .or_else(|| t.strip_prefix("* [/] "))
        {
            (false, true, r)
        } else if let Some(r) = t
            .strip_prefix("- [ ] ")
            .or_else(|| t.strip_prefix("* [ ] "))
        {
            (false, false, r)
        } else {
            continue;
        };
        let label = first_line(rest);
        if !label.is_empty() {
            items.push((done, in_prog, label));
        }
    }
    items
}

fn parse_todo_json(raw: &str) -> Option<PlanProgressSnapshot> {
    let val: serde_json::Value = serde_json::from_str(raw).ok()?;
    let arr = val
        .get("todos")
        .or_else(|| val.get("plan"))
        .or_else(|| val.get("items"))
        .and_then(|v| v.as_array())?;
    if arr.is_empty() {
        return None;
    }
    let mut done = 0usize;
    let mut current: Option<String> = None;
    let mut last_completed: Option<String> = None;
    let mut total = 0usize;
    for item in arr {
        let status = item
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("pending")
            .to_ascii_lowercase();
        let label = item
            .get("content")
            .or_else(|| item.get("step"))
            .or_else(|| item.get("title"))
            .and_then(|v| v.as_str())
            .map(first_line)
            .unwrap_or_default();
        if label.is_empty() {
            continue;
        }
        total += 1;
        match status.as_str() {
            "completed" | "done" => {
                done += 1;
                last_completed = Some(label);
            }
            "in_progress" | "running" | "active" if current.is_none() => {
                current = Some(label);
            }
            _ => {}
        }
    }
    if total == 0 {
        return None;
    }
    Some(PlanProgressSnapshot {
        done,
        total,
        current,
        last_completed,
    })
}

/// 从消息流尾部逆向扫描当前回合的最新计划；遇到用户消息即停止。
pub fn extract_current_turn_plan(items: &[ChatMessageItem]) -> Option<PlanProgressSnapshot> {
    for item in items.iter().rev() {
        match item {
            ChatMessageItem::User { .. } => return None,
            ChatMessageItem::Trace(group) => {
                for step in group.steps.iter().rev() {
                    if matches!(step.kind, TraceKind::CallTool | TraceKind::Thought) {
                        let lower = step.label.to_ascii_lowercase();
                        if lower.contains("todowrite") || lower.contains("update_plan") {
                            let candidate = step
                                .output_text
                                .as_deref()
                                .or(step.command_text.as_deref())
                                .unwrap_or(&step.detail);
                            if let Some(snap) = parse_todo_json(candidate) {
                                return Some(snap);
                            }
                        }
                    }
                }
            }
            ChatMessageItem::Assistant { parts, .. } => {
                let mut joined = String::new();
                for (_, seg) in parts {
                    joined.push_str(seg);
                }
                let list = parse_checklist_lines(&joined);
                if list.len() >= 2 {
                    let done = list.iter().filter(|(d, _, _)| *d).count();
                    let current = list
                        .iter()
                        .find(|(d, p, _)| !*d && *p)
                        .or_else(|| list.iter().find(|(d, _, _)| !*d))
                        .map(|(_, _, l)| l.clone());
                    let last_completed = list
                        .iter()
                        .rev()
                        .find(|(d, _, _)| *d)
                        .map(|(_, _, l)| l.clone());
                    return Some(PlanProgressSnapshot {
                        done,
                        total: list.len(),
                        current,
                        last_completed,
                    });
                }
            }
        }
    }
    None
}

/// 渲染紧凑单行计划进度条（无计划时不占用任何高度）。
pub fn render_plan_progress_bar(snap: &PlanProgressSnapshot, palette: &FmPalette) -> AnyElement {
    let pct = if snap.total == 0 {
        0.0
    } else {
        (snap.done as f32 / snap.total as f32).clamp(0.0, 1.0)
    };
    let status_text = snap
        .current
        .as_deref()
        .or(snap.last_completed.as_deref())
        .unwrap_or("已同步当前步骤");
    let fill_color = if snap.done >= snap.total && snap.total > 0 {
        palette.success
    } else {
        palette.signal()
    };

    div()
        .w_full()
        .flex()
        .justify_center()
        .pb(px(S_12))
        .child(
            div()
                .w_full()
                .max_w(px(720.0))
                .px(px(S_12))
                .py(px(S_6))
                .rounded(px(R_8))
                .bg(palette.wash())
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .child(format!("计划 {}/{}", snap.done, snap.total)),
                )
                .child(
                    div()
                        .w(px(72.0))
                        .h(px(4.0))
                        .rounded(px(R_FULL))
                        .bg(palette.wash_strong())
                        .overflow_hidden()
                        .flex_none()
                        .child(
                            div()
                                .h_full()
                                .w(px(72.0 * pct))
                                .rounded(px(R_FULL))
                                .bg(fill_color),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(status_text.to_owned()),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{TraceGroup, TraceStep};

    #[test]
    fn plan_progress_stops_at_user_boundary_and_parses_todo_json() {
        let old_turn = ChatMessageItem::Assistant {
            parts: vec![(false, "- [x] old done\n- [ ] old todo".to_owned())],
            meta: String::new(),
            changes: None,
        };
        let user = ChatMessageItem::User {
            text: "new task".to_owned(),
            source: "local".to_owned(),
            timestamp: "now".to_owned(),
        };
        assert!(extract_current_turn_plan(&[old_turn.clone(), user.clone()]).is_none());

        let trace = ChatMessageItem::Trace(TraceGroup {
            id: 1,
            summary: "1 step".to_owned(),
            steps: vec![TraceStep::simple(
                2,
                TraceKind::CallTool,
                "TodoWrite",
                r#"{"todos":[{"content":"Read spec","status":"completed"},{"content":"Write code","status":"in_progress"},{"content":"Run tests","status":"pending"}]}"#,
                Some("0.1s"),
            )],
            expanded: false,
        });
        let snap = extract_current_turn_plan(&[old_turn, user, trace]).unwrap();
        assert_eq!(snap.done, 1);
        assert_eq!(snap.total, 3);
        assert_eq!(snap.current.as_deref(), Some("Write code"));
        assert_eq!(snap.last_completed.as_deref(), Some("Read spec"));
    }

    #[test]
    fn plan_progress_extracts_markdown_checklists() {
        let asst = ChatMessageItem::Assistant {
            parts: vec![(
                false,
                "进度：\n- [x] 拉取代码\n- [/] 实现模块\n- [ ] 运行测试".to_owned(),
            )],
            meta: String::new(),
            changes: None,
        };
        let snap = extract_current_turn_plan(&[asst]).unwrap();
        assert_eq!(snap.done, 1);
        assert_eq!(snap.total, 3);
        assert_eq!(snap.current.as_deref(), Some("实现模块"));
    }
}
