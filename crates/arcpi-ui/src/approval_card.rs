//! 权限审批内联卡片：将原始 JSON 工具参数解析为可读预览，提供克制、清晰的批准/拒绝操作。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};
use serde_json::Value;

use crate::components::icon;
use crate::fm_state::PendingApproval;
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FW_STRONG, R_8, S_12, S_2, S_4, S_6, S_8,
};

/// 审批卡片的可读预览结构。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ApprovalPreview {
    pub action_title: String,
    pub tool_badge: String,
    pub subtitle: Option<String>,
    pub target_line: Option<String>,
    pub body_lines: Vec<String>,
    pub icon: LucideIcon,
    pub raw_pretty: String,
}

fn split_path_badge(path: &str) -> String {
    path.rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or(path)
        .to_owned()
}

fn tool_name_from_summary(summary: &str) -> String {
    summary
        .strip_prefix("请求调用工具 ")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(summary)
        .to_owned()
}

/// 将审批请求中的工具名与原始 JSON 参数解析为面向用户的结构化预览。
pub(crate) fn parse_approval_preview(
    kind_label: &str,
    summary: &str,
    raw_details_json: &str,
) -> ApprovalPreview {
    let tool = tool_name_from_summary(summary);
    let parsed = serde_json::from_str::<Value>(raw_details_json).ok();
    let raw_pretty = match &parsed {
        Some(v) => serde_json::to_string_pretty(v).unwrap_or_else(|_| raw_details_json.to_owned()),
        None => raw_details_json.to_owned(),
    };

    if let Some(Value::Object(map)) = parsed {
        let get_str = |key: &str| map.get(key).and_then(Value::as_str).map(str::to_owned);
        let file_path = get_str("file_path").or_else(|| get_str("path"));

        // Write：写入文件
        if let (Some(path), Some(content)) = (file_path.as_deref(), get_str("content")) {
            let lines: Vec<String> = content.lines().map(str::to_owned).collect();
            return ApprovalPreview {
                action_title: "写入文件".to_owned(),
                tool_badge: split_path_badge(path),
                subtitle: None,
                target_line: Some(path.to_owned()),
                body_lines: lines,
                icon: LucideIcon::FileText,
                raw_pretty,
            };
        }

        // Edit / MultiEdit：编辑文件
        if let Some(path) = file_path.as_deref() {
            if map.contains_key("old_string")
                || map.contains_key("new_string")
                || map.contains_key("edits")
            {
                let mut lines = Vec::new();
                if let Some(old) = get_str("old_string") {
                    for line in old.lines().take(6) {
                        lines.push(format!("- {line}"));
                    }
                }
                if let Some(new) = get_str("new_string") {
                    for line in new.lines().take(6) {
                        lines.push(format!("+ {line}"));
                    }
                }
                if lines.is_empty() {
                    if let Some(edits) = map.get("edits").and_then(Value::as_array) {
                        lines.push(format!("包含 {} 处编辑", edits.len()));
                    }
                }
                return ApprovalPreview {
                    action_title: "编辑文件".to_owned(),
                    tool_badge: split_path_badge(path),
                    subtitle: None,
                    target_line: Some(path.to_owned()),
                    body_lines: lines,
                    icon: LucideIcon::Pencil,
                    raw_pretty,
                };
            }
        }

        // Bash / 命令执行（兼容 Codex 数组形式的 command 与可选 cwd）
        let command_text = match map.get("command") {
            Some(Value::String(s)) => Some(s.clone()),
            Some(Value::Array(items)) => {
                let parts: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
                if parts.is_empty() {
                    None
                } else {
                    Some(parts.join(" "))
                }
            }
            _ => None,
        };
        if let Some(cmd) = command_text {
            let description = get_str("description")
                .or_else(|| get_str("reason"))
                .filter(|s| !s.trim().is_empty());
            let cwd = get_str("cwd").filter(|s| !s.trim().is_empty());
            let mut lines: Vec<String> = cmd.lines().map(str::to_owned).collect();
            if let Some(first) = lines.first_mut() {
                *first = format!("$ {first}");
            }
            return ApprovalPreview {
                action_title: "执行命令".to_owned(),
                tool_badge: if tool.is_empty() {
                    kind_label.to_owned()
                } else {
                    tool
                },
                subtitle: description,
                target_line: cwd,
                body_lines: lines,
                icon: LucideIcon::Terminal,
                raw_pretty,
            };
        }

        // Codex item/fileChange/requestApproval：changes 对象包含待改文件路径
        if let Some(Value::Object(changes)) = map.get("changes") {
            if !changes.is_empty() {
                let lines: Vec<String> = changes.keys().cloned().collect();
                let first = lines
                    .first()
                    .map(|p| split_path_badge(p))
                    .unwrap_or_default();
                let badge = if lines.len() > 1 {
                    format!("{first} 等 {} 个文件", lines.len())
                } else {
                    first
                };
                return ApprovalPreview {
                    action_title: "修改文件".to_owned(),
                    tool_badge: badge,
                    subtitle: get_str("reason").filter(|s| !s.trim().is_empty()),
                    target_line: None,
                    body_lines: lines,
                    icon: LucideIcon::FileText,
                    raw_pretty,
                };
            }
        }

        // 其他工具：简洁 key: value 摘要
        let lines: Vec<String> = map
            .iter()
            .map(|(k, v)| {
                let val_str = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                format!("{k}: {val_str}")
            })
            .collect();
        let glyph = match kind_label {
            "命令执行" => LucideIcon::Terminal,
            "文件修改" => LucideIcon::FileText,
            _ => LucideIcon::Shield,
        };
        return ApprovalPreview {
            action_title: if tool.is_empty() {
                kind_label.to_owned()
            } else {
                format!("调用 {tool}")
            },
            tool_badge: kind_label.to_owned(),
            subtitle: None,
            target_line: file_path,
            body_lines: lines,
            icon: glyph,
            raw_pretty,
        };
    }

    let glyph = match kind_label {
        "命令执行" => LucideIcon::Terminal,
        "文件修改" => LucideIcon::FileText,
        _ => LucideIcon::Shield,
    };
    ApprovalPreview {
        action_title: if summary.trim().is_empty() {
            kind_label.to_owned()
        } else {
            summary.to_owned()
        },
        tool_badge: kind_label.to_owned(),
        subtitle: None,
        target_line: None,
        body_lines: raw_details_json.lines().map(str::to_owned).collect(),
        icon: glyph,
        raw_pretty,
    }
}

/// 渲染美化后的权限审批内联卡片。
pub(crate) fn render_approval_card(
    tab_key: &str,
    req: &PendingApproval,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let preview = parse_approval_preview(&req.kind_label, &req.summary, &req.raw_details_json);
    let expanded = req.expanded;
    let total_lines = preview.body_lines.len();
    let has_more = total_lines > 3 || preview.raw_pretty.len() > 160;
    let shown_lines: Vec<String> = if expanded {
        preview.body_lines.clone()
    } else {
        preview.body_lines.iter().take(3).cloned().collect()
    };
    let hidden_count = total_lines.saturating_sub(3);

    let req_id_allow = req.external_request_id.clone();
    let req_id_deny = req.external_request_id.clone();
    let req_id_toggle = req.external_request_id.clone();
    let tab_allow = tab_key.to_owned();
    let tab_deny = tab_key.to_owned();
    let tab_toggle = tab_key.to_owned();

    let card_bg = if palette.is_dark {
        palette.card()
    } else {
        palette.overlay()
    };
    let primary_fg = if palette.is_dark {
        palette.frame()
    } else {
        palette.overlay()
    };
    let wash = palette.wash();
    let text_hi = palette.text();

    let has_preview_box = preview.target_line.is_some() || !shown_lines.is_empty();

    div()
        .id(SharedString::from(format!(
            "ac-approval-{}",
            req.external_request_id
        )))
        .w_full()
        .p(px(S_12))
        .rounded(px(14.0))
        .bg(card_bg)
        .border_1()
        .border_color(palette.line())
        .flex()
        .flex_col()
        .gap(px(10.0))
        // 顶行：图标徽章 + 加粗动作标题 + 右侧轻量徽标
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .size(px(24.0))
                                .flex_none()
                                .rounded(px(R_8))
                                .bg(palette.wash())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon(preview.icon, 13.0, palette.text_muted())),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(palette.text())
                                        .truncate()
                                        .child(preview.action_title),
                                )
                                .when_some(preview.subtitle, |el, sub| {
                                    el.child(
                                        div()
                                            .text_size(px(FS_11))
                                            .text_color(palette.text_subtle())
                                            .truncate()
                                            .child(sub),
                                    )
                                }),
                        ),
                )
                .when(!preview.tool_badge.is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .max_w(px(220.0))
                            .px(px(S_8))
                            .py(px(S_2))
                            .rounded(px(6.0))
                            .bg(palette.wash())
                            .text_size(px(FS_11))
                            .text_color(palette.text_muted())
                            .truncate()
                            .child(preview.tool_badge),
                    )
                }),
        )
        // 风险提示条（柔和琥珀底 + 细边）
        .when_some(req.safety_warning.clone(), |el, warn| {
            el.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(6.0))
                    .rounded(px(R_8))
                    .bg(palette.warning.alpha(0.08))
                    .border_1()
                    .border_color(palette.warning.alpha(0.28))
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .child(icon(LucideIcon::Shield, 12.0, palette.warning))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_12))
                            .text_color(palette.warning)
                            .child(warn),
                    ),
            )
        })
        // 内嵌内容预览区（可读路径 + 等宽内容/命令）
        .when(has_preview_box, |el| {
            el.child(
                div()
                    .w_full()
                    .px(px(10.0))
                    .py(px(S_8))
                    .rounded(px(R_8))
                    .bg(palette.frame())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .when_some(preview.target_line, |d, path| {
                        d.child(
                            div()
                                .w_full()
                                .mono_font()
                                .text_size(px(FS_11))
                                .text_color(palette.text_muted())
                                .when(!expanded, |x| x.truncate())
                                .child(path),
                        )
                    })
                    .when(!shown_lines.is_empty(), |d| {
                        d.child(div().w_full().flex().flex_col().gap(px(1.0)).children(
                            shown_lines.into_iter().map(|line| {
                                let color = if line.starts_with("+ ") {
                                    palette.success
                                } else if line.starts_with("- ") {
                                    palette.danger
                                } else {
                                    palette.text()
                                };
                                div()
                                    .w_full()
                                    .mono_font()
                                    .text_size(px(FS_12))
                                    .text_color(color)
                                    .when(!expanded, |x| x.truncate())
                                    .child(line)
                            }),
                        ))
                    })
                    .when(!expanded && hidden_count > 0, |d| {
                        d.child(
                            div()
                                .text_size(px(FS_11))
                                .text_color(palette.text_subtle())
                                .child(format!("… 其余 {hidden_count} 行")),
                        )
                    }),
            )
        })
        // 底栏：左侧展开/收起详情，右侧 拒绝 / 允许一次
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(if has_more || req.expanded {
                    div()
                        .id(SharedString::from(format!(
                            "ac-approval-details-{}",
                            req.external_request_id
                        )))
                        .px(px(S_4))
                        .py(px(S_2))
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .cursor_pointer()
                        .hover(move |s| s.text_color(text_hi).bg(wash))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm
                                .toggle_pending_approval_details(&tab_toggle, &req_id_toggle);
                            cx.notify();
                        }))
                        .child(icon(
                            if expanded {
                                LucideIcon::ChevronUp
                            } else {
                                LucideIcon::ChevronDown
                            },
                            12.0,
                            palette.text_subtle(),
                        ))
                        .child(if expanded {
                            "收起详情"
                        } else {
                            "展开详情"
                        })
                        .into_any_element()
                } else {
                    div().into_any_element()
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_6))
                        .child(
                            div()
                                .id(SharedString::from(format!(
                                    "ac-approve-deny-{}",
                                    req.external_request_id
                                )))
                                .h(px(28.0))
                                .px(px(S_12))
                                .rounded(px(R_8))
                                .border_1()
                                .border_color(palette.line())
                                .text_size(px(FS_12))
                                .text_color(palette.text())
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(move |s| s.bg(wash))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.respond_to_approval(&tab_deny, &req_id_deny, false, cx);
                                }))
                                .child("拒绝"),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!(
                                    "ac-approve-allow-{}",
                                    req.external_request_id
                                )))
                                .h(px(28.0))
                                .px(px(14.0))
                                .rounded(px(R_8))
                                .bg(palette.text())
                                .text_size(px(FS_12))
                                .font_weight(FW_STRONG)
                                .text_color(primary_fg)
                                .flex()
                                .items_center()
                                .cursor_pointer()
                                .hover(|s| s.opacity(0.88))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.respond_to_approval(&tab_allow, &req_id_allow, true, cx);
                                }))
                                .child("允许一次"),
                        ),
                ),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approval_preview_parses_write_bash_and_fallback_cleanly() {
        let write = parse_approval_preview(
            "文件修改",
            "请求调用工具 Write",
            r#"{"file_path":"E:\\bio_inf\\NN_VIZ\\hello.txt","content":"你好，世界\n第二行"}"#,
        );
        assert_eq!(write.action_title, "写入文件");
        assert_eq!(write.tool_badge, "hello.txt");
        assert_eq!(
            write.target_line.as_deref(),
            Some(r"E:\bio_inf\NN_VIZ\hello.txt")
        );
        assert_eq!(write.body_lines, vec!["你好，世界", "第二行"]);

        let bash = parse_approval_preview(
            "命令执行",
            "请求调用工具 Bash",
            r#"{"command":"ls -la","description":"列出当前目录"}"#,
        );
        assert_eq!(bash.action_title, "执行命令");
        assert_eq!(bash.tool_badge, "Bash");
        assert_eq!(bash.subtitle.as_deref(), Some("列出当前目录"));
        assert_eq!(bash.body_lines, vec!["$ ls -la"]);

        let fallback = parse_approval_preview(
            "工具调用",
            "请求调用工具 WebFetch",
            r#"{"url":"https://example.com"}"#,
        );
        assert_eq!(fallback.action_title, "调用 WebFetch");
        assert_eq!(fallback.body_lines, vec!["url: https://example.com"]);

        let codex_cmd = parse_approval_preview(
            "命令执行",
            "执行命令",
            r#"{"command":["pwsh","-Command","ls"],"cwd":"E:\\bio_inf\\arcpi","reason":"查看目录"}"#,
        );
        assert_eq!(codex_cmd.action_title, "执行命令");
        assert_eq!(codex_cmd.subtitle.as_deref(), Some("查看目录"));
        assert_eq!(codex_cmd.target_line.as_deref(), Some(r"E:\bio_inf\arcpi"));
        assert_eq!(codex_cmd.body_lines, vec!["$ pwsh -Command ls"]);

        let codex_files = parse_approval_preview(
            "文件修改",
            "文件变更",
            r#"{"changes":{"src/a.rs":{},"src/b.rs":{}},"reason":"应用补丁"}"#,
        );
        assert_eq!(codex_files.action_title, "修改文件");
        assert_eq!(codex_files.tool_badge, "a.rs 等 2 个文件");
        assert_eq!(codex_files.subtitle.as_deref(), Some("应用补丁"));
        assert_eq!(codex_files.body_lines, vec!["src/a.rs", "src/b.rs"]);
    }
}
