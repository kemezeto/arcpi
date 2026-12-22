//! 助手回复轻量 Markdown 富文本渲染器（零新增依赖，基于 GPUI 原生 `StyledText` 软换行）。
//!
//! 解决的问题：
//! 1. 中英文混排长行在 flex 容器中被右边缘裁断（改用原生 `StyledText` + `.min_w_0()` 完整软换行）；
//! 2. 原始 `**粗体**` / `` `代码` `` / 列表符号 / 代码块与收尾 `【本次遵守】` `【证据】` `【待确认】` 摘要块样式简陋。

use std::ops::Range;

use gpui::{
    div, prelude::*, px, rgb, AnyElement, FontStyle, FontWeight, HighlightStyle, StyledText,
};

use crate::components::animated_pulse_dot;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FS_15, FW_STRONG, R_4, R_8, S_12, S_4, S_6, S_8,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineKind {
    Bold,
    Italic,
    Code,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRun {
    pub range: Range<usize>,
    pub kind: InlineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading { level: u8, text: String },
    Paragraph { text: String },
    Bullet { text: String },
    Ordered { num: String, text: String },
    Quote { text: String },
    CodeBlock { lang: String, code: String },
    Rule,
    SummaryCard(Vec<(String, String)>),
}

/// 将行内 `**粗体**`、`*斜体*`、`` `代码` `` 解析为纯文本 + 有序不重叠的 UTF-8 字节高亮区间。
/// 未闭合的标记（如流式输出中）原样保留，避免闪烁或吞字。
pub fn parse_inline_spans(raw: &str) -> (String, Vec<InlineRun>) {
    let mut out = String::with_capacity(raw.len());
    let mut runs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        // 行内代码 `...`
        if bytes[i] == b'`' {
            if let Some(rel_end) = raw[i + 1..].find('`') {
                let inner = &raw[i + 1..i + 1 + rel_end];
                if !inner.is_empty() {
                    let start = out.len();
                    out.push(' ');
                    out.push_str(inner);
                    out.push(' ');
                    let end = out.len();
                    runs.push(InlineRun {
                        range: start..end,
                        kind: InlineKind::Code,
                    });
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }
        // 行内粗体 **...**
        if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'*') {
            if let Some(rel_end) = raw[i + 2..].find("**") {
                let inner = &raw[i + 2..i + 2 + rel_end];
                if !inner.is_empty() {
                    let start = out.len();
                    out.push_str(inner);
                    let end = out.len();
                    runs.push(InlineRun {
                        range: start..end,
                        kind: InlineKind::Bold,
                    });
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }
        // 行内斜体 *...*（避免吞掉未闭合 **）
        if bytes[i] == b'*' && bytes.get(i + 1) != Some(&b'*') {
            if let Some(rel_end) = raw[i + 1..].find('*') {
                let inner = &raw[i + 1..i + 1 + rel_end];
                if !inner.is_empty() && !inner.starts_with(' ') && !inner.ends_with(' ') {
                    let start = out.len();
                    out.push_str(inner);
                    let end = out.len();
                    runs.push(InlineRun {
                        range: start..end,
                        kind: InlineKind::Italic,
                    });
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }

        let Some(ch) = raw[i..].chars().next() else {
            break;
        };
        out.push(ch);
        i += ch.len_utf8();
    }

    (out, runs)
}

fn parse_summary_line(trimmed: &str) -> Option<(String, String)> {
    let rest = trimmed.strip_prefix('【')?;
    let end = rest.find('】')?;
    let tag = rest[..end].trim();
    if matches!(
        tag,
        "本次遵守" | "证据" | "待确认" | "结论" | "风险" | "验证"
    ) {
        let body = rest[end + '】'.len_utf8()..].trim();
        return Some((tag.to_owned(), body.to_owned()));
    }
    None
}

fn parse_ordered_prefix(trimmed: &str) -> Option<(&str, &str)> {
    let dot = trimmed.find(". ")?;
    let num = &trimmed[..dot];
    if !num.is_empty() && num.len() <= 3 && num.bytes().all(|b| b.is_ascii_digit()) {
        Some((num, trimmed[dot + 2..].trim_start()))
    } else {
        None
    }
}

/// 将 `ChatMessageItem::Assistant.parts` 解析为结构化 Markdown 块列表。
pub fn parse_markdown_blocks(parts: &[(bool, String)]) -> Vec<MdBlock> {
    let mut joined = String::new();
    for (is_code, seg) in parts {
        if *is_code {
            joined.push('`');
            joined.push_str(seg);
            joined.push('`');
        } else {
            joined.push_str(seg);
        }
    }

    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut summary_buf: Vec<(String, String)> = Vec::new();
    let mut para_buf: Vec<String> = Vec::new();

    let flush_para = |blocks: &mut Vec<MdBlock>, buf: &mut Vec<String>| {
        if !buf.is_empty() {
            blocks.push(MdBlock::Paragraph {
                text: buf.join("\n"),
            });
            buf.clear();
        }
    };
    let flush_summary = |blocks: &mut Vec<MdBlock>, buf: &mut Vec<(String, String)>| {
        if !buf.is_empty() {
            blocks.push(MdBlock::SummaryCard(std::mem::take(buf)));
        }
    };

    for raw_line in joined.lines() {
        let trimmed = raw_line.trim();
        if let Some(after_fence) = trimmed.strip_prefix("```") {
            flush_para(&mut blocks, &mut para_buf);
            flush_summary(&mut blocks, &mut summary_buf);
            if in_code {
                blocks.push(MdBlock::CodeBlock {
                    lang: std::mem::take(&mut code_lang),
                    code: code_lines.join("\n"),
                });
                code_lines.clear();
                in_code = false;
            } else {
                in_code = true;
                code_lang = after_fence.trim().to_owned();
            }
            continue;
        }
        if in_code {
            code_lines.push(raw_line);
            continue;
        }
        if trimmed.is_empty() {
            flush_para(&mut blocks, &mut para_buf);
            flush_summary(&mut blocks, &mut summary_buf);
            continue;
        }
        if let Some(row) = parse_summary_line(trimmed) {
            flush_para(&mut blocks, &mut para_buf);
            summary_buf.push(row);
            continue;
        }
        flush_summary(&mut blocks, &mut summary_buf);

        if trimmed == "---" || trimmed == "***" {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Rule);
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("### ") {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Heading {
                level: 3,
                text: h.trim().to_owned(),
            });
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("## ") {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Heading {
                level: 2,
                text: h.trim().to_owned(),
            });
            continue;
        }
        if let Some(h) = trimmed.strip_prefix("# ") {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Heading {
                level: 1,
                text: h.trim().to_owned(),
            });
            continue;
        }
        if let Some(item) = trimmed
            .strip_prefix("- ")
            .or_else(|| trimmed.strip_prefix("* "))
            .or_else(|| trimmed.strip_prefix("• "))
        {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Bullet {
                text: item.trim().to_owned(),
            });
            continue;
        }
        if let Some((num, item)) = parse_ordered_prefix(trimmed) {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Ordered {
                num: num.to_owned(),
                text: item.to_owned(),
            });
            continue;
        }
        if let Some(q) = trimmed.strip_prefix("> ") {
            flush_para(&mut blocks, &mut para_buf);
            blocks.push(MdBlock::Quote {
                text: q.trim().to_owned(),
            });
            continue;
        }
        para_buf.push(raw_line.trim_end().to_owned());
    }

    if in_code && !code_lines.is_empty() {
        blocks.push(MdBlock::CodeBlock {
            lang: code_lang,
            code: code_lines.join("\n"),
        });
    }
    flush_para(&mut blocks, &mut para_buf);
    flush_summary(&mut blocks, &mut summary_buf);
    blocks
}

fn build_styled_text(raw: &str, palette: &FmPalette) -> StyledText {
    let (plain, runs) = parse_inline_spans(raw);
    if runs.is_empty() {
        return StyledText::new(plain);
    }
    let highlights = runs.into_iter().map(|run| {
        let style = match run.kind {
            InlineKind::Bold => HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                color: Some(palette.text().into()),
                ..Default::default()
            },
            InlineKind::Italic => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
            InlineKind::Code => HighlightStyle {
                color: Some(palette.text().into()),
                background_color: Some(palette.wash_strong().into()),
                font_weight: Some(FontWeight::MEDIUM),
                ..Default::default()
            },
        };
        (run.range, style)
    });
    StyledText::new(plain).with_highlights(highlights)
}

fn summary_badge_colors(tag: &str, palette: &FmPalette) -> (gpui::Rgba, gpui::Rgba) {
    let dark = palette.is_dark;
    match tag {
        "本次遵守" => {
            if dark {
                (rgb(0x1b3329), rgb(0x6ee7b7))
            } else {
                (rgb(0xe6f6ee), rgb(0x0f6b47))
            }
        }
        "证据" => {
            if dark {
                (rgb(0x1c2b3d), rgb(0x7cc4fa))
            } else {
                (rgb(0xe8f1fc), rgb(0x1d5fa7))
            }
        }
        "待确认" => {
            if dark {
                (rgb(0x3a2c18), rgb(0xfbbf6b))
            } else {
                (rgb(0xfcf1df), rgb(0x9a5b13))
            }
        }
        _ => (palette.wash_strong(), palette.text_muted()),
    }
}

/// 渲染整段助手回复 Markdown（保证 100% 软换行不截断 + 美化收尾摘要卡）。
pub fn render_assistant_markdown(
    parts: &[(bool, String)],
    show_reply_dot: bool,
    palette: &FmPalette,
) -> AnyElement {
    let blocks = parse_markdown_blocks(parts);

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(S_8))
        .children(blocks.into_iter().map(|block| {
            match block {
                MdBlock::Heading { level, text } => {
                    let sz = match level {
                        1 => 18.0,
                        2 => 16.0,
                        _ => FS_15,
                    };
                    div()
                        .w_full()
                        .min_w_0()
                        .pt(px(S_4))
                        .text_size(px(sz))
                        .line_height(px(sz * 1.45))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child(build_styled_text(&text, palette))
                        .into_any_element()
                }
                MdBlock::Paragraph { text } => div()
                    .w_full()
                    .min_w_0()
                    .text_size(px(FS_15))
                    .line_height(px(23.5))
                    .text_color(palette.text())
                    .child(build_styled_text(&text, palette))
                    .into_any_element(),
                MdBlock::Bullet { text } => div()
                    .w_full()
                    .min_w_0()
                    .pl(px(6.0))
                    .flex()
                    .items_start()
                    .gap(px(S_8))
                    .child(
                        div()
                            .pt(px(9.0))
                            .flex_none()
                            .size(px(5.0))
                            .rounded_full()
                            .bg(palette.text_subtle()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_15))
                            .line_height(px(23.0))
                            .text_color(palette.text())
                            .child(build_styled_text(&text, palette)),
                    )
                    .into_any_element(),
                MdBlock::Ordered { num, text } => div()
                    .w_full()
                    .min_w_0()
                    .pl(px(4.0))
                    .flex()
                    .items_start()
                    .gap(px(S_8))
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(18.0))
                            .text_size(px(FS_14))
                            .line_height(px(23.0))
                            .text_color(palette.text_subtle())
                            .child(format!("{num}.")),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(FS_15))
                            .line_height(px(23.0))
                            .text_color(palette.text())
                            .child(build_styled_text(&text, palette)),
                    )
                    .into_any_element(),
                MdBlock::Quote { text } => div()
                    .w_full()
                    .min_w_0()
                    .pl(px(S_12))
                    .border_l_2()
                    .border_color(palette.line_strong())
                    .text_size(px(FS_14))
                    .line_height(px(22.0))
                    .text_color(palette.text_muted())
                    .child(build_styled_text(&text, palette))
                    .into_any_element(),
                MdBlock::CodeBlock { lang, code } => div()
                    .w_full()
                    .min_w_0()
                    .rounded(px(R_8))
                    .bg(palette.card())
                    .border_1()
                    .border_color(palette.line())
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .when(!lang.is_empty(), |el| {
                        el.child(
                            div()
                                .px(px(S_12))
                                .py(px(S_4))
                                .border_b_1()
                                .border_color(palette.line())
                                .mono_font()
                                .text_size(px(FS_12))
                                .text_color(palette.text_subtle())
                                .child(lang),
                        )
                    })
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .p(px(S_12))
                            .mono_font()
                            .text_size(px(FS_13))
                            .line_height(px(20.0))
                            .text_color(palette.text())
                            .child(code),
                    )
                    .into_any_element(),
                MdBlock::Rule => div()
                    .w_full()
                    .h(px(1.0))
                    .my(px(S_4))
                    .bg(palette.line())
                    .into_any_element(),
                MdBlock::SummaryCard(rows) => div()
                    .w_full()
                    .min_w_0()
                    .mt(px(S_4))
                    .p(px(S_12))
                    .rounded(px(10.0))
                    .bg(palette.card())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .flex_col()
                    .gap(px(S_8))
                    .children(rows.into_iter().map(|(tag, body)| {
                        let (badge_bg, badge_fg) = summary_badge_colors(&tag, palette);
                        div()
                            .w_full()
                            .min_w_0()
                            .flex()
                            .items_start()
                            .gap(px(S_8))
                            .child(
                                div()
                                    .flex_none()
                                    .mt(px(2.0))
                                    .px(px(S_6))
                                    .py(px(2.0))
                                    .rounded(px(R_4))
                                    .bg(badge_bg)
                                    .text_size(px(FS_12))
                                    .font_weight(FW_STRONG)
                                    .text_color(badge_fg)
                                    .child(tag),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(FS_13))
                                    .line_height(px(21.0))
                                    .text_color(palette.text_muted())
                                    .child(build_styled_text(&body, palette)),
                            )
                    }))
                    .into_any_element(),
            }
        }))
        .when(show_reply_dot, |el| {
            el.child(div().pt(px(S_4)).child(animated_pulse_dot(
                "live-reply-cursor-dot",
                7.0,
                palette.signal(),
            )))
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_parser_handles_bold_code_italic_and_cjk_safely() {
        let (plain, runs) = parse_inline_spans("已读 `AGENTS.md` 与 **技术栈/边界**，*说明*。");
        assert!(plain.contains("AGENTS.md"));
        assert!(!plain.contains('`'));
        assert!(!plain.contains("**"));
        assert_eq!(runs.len(), 3);
        let mut prev_end = 0;
        for run in &runs {
            assert!(run.range.start >= prev_end);
            assert!(plain.is_char_boundary(run.range.start));
            assert!(plain.is_char_boundary(run.range.end));
            prev_end = run.range.end;
        }
        assert_eq!(runs[0].kind, InlineKind::Code);
        assert_eq!(runs[1].kind, InlineKind::Bold);
        assert_eq!(runs[2].kind, InlineKind::Italic);

        // 流式未闭合标记不吞字
        let (partial, p_runs) = parse_inline_spans("正在输出 `src/lib");
        assert_eq!(partial, "正在输出 `src/lib");
        assert!(p_runs.is_empty());
    }

    #[test]
    fn block_parser_groups_lists_code_blocks_and_summary_card() {
        let sample = [
            "你好。已按 `AGENTS.md` 读完：",
            "",
            "- **技术栈**：Rust + GPUI",
            "- **工作树**：9 个修改",
            "",
            "```rust",
            "fn main() {}",
            "```",
            "",
            "【本次遵守】R1 先方案后代码",
            "【证据】已读取 `specs/project.md`",
            "【待确认】下一步做什么",
        ]
        .join("\n");

        let blocks = parse_markdown_blocks(&[(false, sample)]);
        assert!(matches!(&blocks[0], MdBlock::Paragraph { .. }));
        assert!(matches!(&blocks[1], MdBlock::Bullet { .. }));
        assert!(matches!(&blocks[2], MdBlock::Bullet { .. }));
        assert!(matches!(
            &blocks[3],
            MdBlock::CodeBlock { lang, code } if lang == "rust" && code == "fn main() {}"
        ));
        match &blocks[4] {
            MdBlock::SummaryCard(rows) => {
                assert_eq!(rows.len(), 3);
                assert_eq!(rows[0].0, "本次遵守");
                assert_eq!(rows[1].0, "证据");
                assert_eq!(rows[2].0, "待确认");
            }
            other => panic!("expected SummaryCard, got {other:?}"),
        }
    }
}
