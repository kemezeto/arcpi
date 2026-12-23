//! 引用回复格式化与会话 Markdown 导出（借鉴 Kettu `selection-quote.ts` 与 `conversation-markdown.ts`）。

use crate::fm_state::ChatMessageItem;

/// 将选中或待引用段落格式化为 Markdown blockquote，末尾预留空行便于直接续写。
pub fn format_selection_quote(text: &str) -> String {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let quoted: Vec<String> = trimmed
        .lines()
        .map(|line| {
            let l = line.trim_end();
            if l.is_empty() {
                ">".to_owned()
            } else {
                format!("> {l}")
            }
        })
        .collect();
    format!("{}\n\n", quoted.join("\n"))
}

/// 将引用文本追加到当前输入草稿：空草稿直接使用引用块，否则保留原草稿并换行追加。
pub fn append_selection_quote(draft: &str, selected: &str) -> String {
    let quote = format_selection_quote(selected);
    if quote.is_empty() {
        return draft.to_owned();
    }
    if draft.trim().is_empty() {
        return quote;
    }
    if draft.ends_with('\n') {
        format!("{draft}{quote}")
    } else {
        format!("{draft}\n{quote}")
    }
}

/// 将整段会话导出为干净可读的 Markdown 文档（跳过思考噪声，工具调用压缩为单行摘要）。
pub fn export_thread_markdown(title: &str, agent_label: &str, items: &[ChatMessageItem]) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {title}\n\n"));
    if !agent_label.trim().is_empty() {
        out.push_str(&format!("> Agent：{agent_label}\n\n"));
    }

    for item in items {
        match item {
            ChatMessageItem::User {
                text, timestamp, ..
            } => {
                out.push_str(&format!("## 用户（{timestamp}）\n\n{text}\n\n"));
            }
            ChatMessageItem::Trace(group) => {
                let step_lines: Vec<String> = group
                    .steps
                    .iter()
                    .filter(|s| s.kind != crate::fm_state::TraceKind::Thought)
                    .map(|s| {
                        let d: String = s.detail.chars().take(120).collect();
                        if d.is_empty() {
                            format!("- {} {}", s.label, "").trim_end().to_owned()
                        } else {
                            format!("- {}：`{d}`", s.label)
                        }
                    })
                    .collect();
                if !step_lines.is_empty() {
                    out.push_str(&step_lines.join("\n"));
                    out.push_str("\n\n");
                }
            }
            ChatMessageItem::Assistant { parts, meta, .. } => {
                out.push_str(&format!("## {agent_label}\n\n"));
                for (is_code, seg) in parts {
                    if *is_code {
                        out.push('`');
                        out.push_str(seg);
                        out.push('`');
                    } else {
                        out.push_str(seg);
                    }
                }
                if !meta.trim().is_empty() {
                    out.push_str(&format!("\n\n_{meta}_"));
                }
                out.push_str("\n\n");
            }
        }
    }
    out.trim_end().to_owned() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{TraceGroup, TraceKind, TraceStep};

    #[test]
    fn quote_formatter_wraps_multiline_text_and_handles_blank_lines() {
        assert_eq!(format_selection_quote("   "), "");
        assert_eq!(
            format_selection_quote("第一行\n\n第二行"),
            "> 第一行\n>\n> 第二行\n\n"
        );
    }

    #[test]
    fn selection_quote_appends_to_draft_without_losing_existing_text() {
        assert_eq!(append_selection_quote("", "第一行"), "> 第一行\n\n");
        assert_eq!(
            append_selection_quote("继续", "第一行\n第二行"),
            "继续\n> 第一行\n> 第二行\n\n"
        );
        assert_eq!(append_selection_quote("继续\n", "引用"), "继续\n> 引用\n\n");
        assert_eq!(append_selection_quote("继续", "  "), "继续");
    }

    #[test]
    fn markdown_export_skips_thoughts_and_keeps_tool_summaries() {
        let items = vec![
            ChatMessageItem::User {
                text: "分析架构".to_owned(),
                source: "local".to_owned(),
                timestamp: "10:00".to_owned(),
            },
            ChatMessageItem::Trace(TraceGroup {
                id: 1,
                summary: "2 步".to_owned(),
                expanded: false,
                steps: vec![
                    TraceStep::simple(2, TraceKind::Thought, "思考", "秘密推理", None),
                    TraceStep::simple(3, TraceKind::ReadFile, "读取", "Cargo.toml", None),
                ],
            }),
            ChatMessageItem::Assistant {
                parts: vec![(false, "共有 5 个 crate。".to_owned())],
                meta: "输入 10 / 输出 20 token".to_owned(),
                changes: None,
            },
        ];
        let md = export_thread_markdown("架构分析", "Claude Code", &items);
        assert!(md.contains("# 架构分析"));
        assert!(md.contains("读取：`Cargo.toml`"));
        assert!(!md.contains("秘密推理"));
        assert!(md.contains("共有 5 个 crate。"));
    }
}
