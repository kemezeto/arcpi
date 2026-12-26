//! 助手回复富文本渲染器（基于 `gpui_component::text::TextView`）：
//! 常规 Markdown 合并为单个 `TextView::markdown`，原生支持跨段落/列表/表格选择与复制、
//! 流式逐词平滑淡入与代码块右上角复制按钮；块级公式与【本次遵守/证据/待确认】脚注
//! 复用 ArcPi 现有视觉组件。

use gpui::{div, prelude::*, px, AnyElement, ClipboardItem, Context, FontWeight, SharedString};
use gpui_component::text::TextView;

use crate::components::{animated_typing_cursor, icon};
use crate::fm_state::ToastNotice;
use crate::icons::LucideIcon;
use crate::markdown_view::{footer_tag_color, latex_to_unicode, parse_footer_line, MarkdownPrefs};
use crate::right_panel::with_tooltip;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_12, FS_14, R_4, S_12, S_16, S_4, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RichMdSegment {
    Markdown(String),
    Math(String),
    FooterNotes(Vec<(String, String)>),
}

/// 预处理行内数学公式（`$...$` 与 `\(...\)`），跳过行内反引号代码段。
pub(crate) fn preprocess_inline_math(line: &str) -> String {
    let bytes = line.as_bytes();
    let mut out = String::with_capacity(line.len());
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            let mut ticks = 1usize;
            while bytes.get(i + ticks) == Some(&b'`') {
                ticks += 1;
            }
            let fence = &line[i..i + ticks];
            if let Some(rel_end) = line[i + ticks..].find(fence) {
                let end = i + ticks + rel_end + ticks;
                out.push_str(&line[i..end]);
                i = end;
                continue;
            }
            out.push_str(fence);
            i += ticks;
            continue;
        }
        if bytes[i] == b'$' && bytes.get(i + 1) != Some(&b'$') {
            if let Some(rel_end) = line[i + 1..].find('$') {
                let inner = &line[i + 1..i + 1 + rel_end];
                if !inner.is_empty()
                    && !inner.starts_with(char::is_whitespace)
                    && !inner.ends_with(char::is_whitespace)
                    && !inner.contains('\n')
                {
                    out.push_str(&latex_to_unicode(inner));
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'(') {
            if let Some(rel_end) = line[i + 2..].find("\\)") {
                let inner = &line[i + 2..i + 2 + rel_end];
                if !inner.is_empty() {
                    out.push_str(&latex_to_unicode(inner));
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }
        if let Some(ch) = line[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// 将助手回复切分为连续的 Markdown 段、块级公式段与紧凑脚注段。
pub(crate) fn split_rich_markdown_segments(parts: &[(bool, String)]) -> Vec<RichMdSegment> {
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

    let mut segments = Vec::new();
    let mut md_lines: Vec<String> = Vec::new();
    let mut footer_buf: Vec<(String, String)> = Vec::new();
    let mut in_code_fence = false;
    let mut math_delim: Option<&'static str> = None;
    let mut math_lines: Vec<String> = Vec::new();

    let flush_md = |segments: &mut Vec<RichMdSegment>, buf: &mut Vec<String>| {
        if !buf.is_empty() {
            let text = buf.join("\n");
            if !text.trim().is_empty() {
                segments.push(RichMdSegment::Markdown(text));
            }
            buf.clear();
        }
    };
    let flush_footer = |segments: &mut Vec<RichMdSegment>, buf: &mut Vec<(String, String)>| {
        if !buf.is_empty() {
            segments.push(RichMdSegment::FooterNotes(std::mem::take(buf)));
        }
    };

    for raw_line in joined.lines() {
        let trimmed = raw_line.trim();

        if let Some(close) = math_delim {
            if trimmed == close {
                segments.push(RichMdSegment::Math(math_lines.join("\n")));
                math_lines.clear();
                math_delim = None;
            } else if let Some(inner) = trimmed.strip_suffix(close) {
                if !inner.trim().is_empty() {
                    math_lines.push(inner.trim().to_owned());
                }
                segments.push(RichMdSegment::Math(math_lines.join("\n")));
                math_lines.clear();
                math_delim = None;
            } else {
                math_lines.push(raw_line.to_owned());
            }
            continue;
        }

        if trimmed.starts_with("```") {
            flush_footer(&mut segments, &mut footer_buf);
            in_code_fence = !in_code_fence;
            md_lines.push(raw_line.to_owned());
            continue;
        }

        if in_code_fence {
            md_lines.push(raw_line.to_owned());
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("$$") {
            if let Some(inner) = rest.strip_suffix("$$") {
                flush_md(&mut segments, &mut md_lines);
                flush_footer(&mut segments, &mut footer_buf);
                segments.push(RichMdSegment::Math(inner.trim().to_owned()));
            } else {
                flush_md(&mut segments, &mut md_lines);
                flush_footer(&mut segments, &mut footer_buf);
                math_delim = Some("$$");
                if !rest.trim().is_empty() {
                    math_lines.push(rest.trim().to_owned());
                }
            }
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("\\[") {
            if let Some(inner) = rest.strip_suffix("\\]") {
                flush_md(&mut segments, &mut md_lines);
                flush_footer(&mut segments, &mut footer_buf);
                segments.push(RichMdSegment::Math(inner.trim().to_owned()));
            } else {
                flush_md(&mut segments, &mut md_lines);
                flush_footer(&mut segments, &mut footer_buf);
                math_delim = Some("\\]");
                if !rest.trim().is_empty() {
                    math_lines.push(rest.trim().to_owned());
                }
            }
            continue;
        }

        if let Some(entry) = parse_footer_line(trimmed) {
            flush_md(&mut segments, &mut md_lines);
            footer_buf.push(entry);
            continue;
        }

        if !footer_buf.is_empty() && trimmed.is_empty() {
            continue;
        }

        flush_footer(&mut segments, &mut footer_buf);
        md_lines.push(preprocess_inline_math(raw_line));
    }

    if !math_lines.is_empty() {
        segments.push(RichMdSegment::Math(math_lines.join("\n")));
    }
    flush_md(&mut segments, &mut md_lines);
    flush_footer(&mut segments, &mut footer_buf);
    segments
}

/// 基于 `gpui_component::text::TextView` 渲染助手回复富文本。
pub fn render_rich_assistant_markdown(
    id_prefix: String,
    parts: &[(bool, String)],
    show_reply_dot: bool,
    prefs: &MarkdownPrefs,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let segments = split_rich_markdown_segments(parts);
    let body_fs = (FS_14 * prefs.font_scale).round();
    let body_lh = (22.5 * prefs.font_scale).round();
    let body_fg = palette.text().alpha(0.88);
    let dark = palette.is_dark;
    let total = segments.len();
    let weak_shell = cx.entity().downgrade();
    let copied_id = prefs.copied_id.clone();

    let mut container = div().w_full().min_w_0().flex().flex_col().gap(px(S_8));

    for (idx, seg) in segments.into_iter().enumerate() {
        let is_first = idx == 0;
        let is_last = idx + 1 == total;
        match seg {
            RichMdSegment::Markdown(md) => {
                let tv_id = SharedString::from(format!("{id_prefix}-tv-{idx}"));
                let action_palette = *palette;
                let action_prefix = id_prefix.clone();
                let action_shell = weak_shell.clone();
                let action_copied = copied_id.clone();
                container = container.child(
                    TextView::markdown(tv_id, md)
                        .selectable(true)
                        .stream_fade(show_reply_dot && is_last)
                        .text_size(px(body_fs))
                        .line_height(px(body_lh))
                        .text_color(body_fg)
                        .code_block_actions(move |block, _, _| {
                            let code = block.code();
                            let lang = block
                                .lang()
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| SharedString::from("code"));
                            let copy_key =
                                format!("{action_prefix}-cb-{idx}-{}-{}", lang, code.len());
                            let is_copied = action_copied.as_deref() == Some(copy_key.as_str());
                            let key = SharedString::from(copy_key.clone());
                            let shell = action_shell.clone();
                            let tip = if is_copied {
                                "已复制"
                            } else {
                                "复制代码"
                            };
                            let glyph = if is_copied {
                                LucideIcon::SquareCheck
                            } else {
                                LucideIcon::Copy
                            };
                            let icon_fg = if is_copied {
                                action_palette.success
                            } else {
                                action_palette.text_muted()
                            };
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_6))
                                .child(
                                    div()
                                        .mono_font()
                                        .text_size(px(FS_12))
                                        .text_color(action_palette.text_subtle())
                                        .child(lang),
                                )
                                .child(with_tooltip(
                                    div()
                                        .id(key)
                                        .size(px(24.0))
                                        .rounded(px(R_4))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(action_palette.wash_strong()))
                                        .on_click(move |_, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                code.to_string(),
                                            ));
                                            let key_for_state = copy_key.clone();
                                            let _ = shell.update(cx, |this, cx| {
                                                this.fm.settings.copied_feedback = Some((
                                                    key_for_state,
                                                    std::time::Instant::now(),
                                                ));
                                                this.fm.toast = Some(ToastNotice {
                                                    message: "已复制代码".to_owned(),
                                                    can_undo: false,
                                                });
                                                cx.notify();
                                            });
                                        })
                                        .child(icon(glyph, 13.0, icon_fg)),
                                    tip,
                                    &action_palette,
                                ))
                        }),
                );
            }
            RichMdSegment::Math(tex) => {
                let copy_text = tex.clone();
                let copy_key = format!("{id_prefix}-math-copy-{idx}");
                let copy_id = SharedString::from(copy_key.clone());
                let is_copied = prefs.copied_id.as_deref() == Some(copy_key.as_str());
                let math_scroll = SharedString::from(format!("{id_prefix}-math-{idx}"));
                let math_bg = if dark {
                    palette.card().alpha(0.8)
                } else {
                    palette.wash()
                };
                container = container.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .rounded(px(10.0))
                        .bg(math_bg)
                        .border_1()
                        .border_color(palette.line())
                        .px(px(S_12))
                        .py(px(S_8))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(S_8))
                        .child(
                            div()
                                .id(math_scroll)
                                .flex_1()
                                .min_w_0()
                                .overflow_x_scroll()
                                .py(px(2.0))
                                .child(crate::math_view::render_math_block(&tex, palette)),
                        )
                        .child(with_tooltip(
                            div()
                                .id(copy_id)
                                .flex_none()
                                .size(px(24.0))
                                .rounded(px(R_4))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(palette.wash_strong()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        copy_text.clone(),
                                    ));
                                    this.fm.settings.copied_feedback =
                                        Some((copy_key.clone(), std::time::Instant::now()));
                                    this.fm.toast = Some(ToastNotice {
                                        message: "已复制 LaTeX 公式源码".to_owned(),
                                        can_undo: false,
                                    });
                                    cx.notify();
                                }))
                                .child(icon(
                                    if is_copied {
                                        LucideIcon::SquareCheck
                                    } else {
                                        LucideIcon::Copy
                                    },
                                    13.0,
                                    if is_copied {
                                        palette.success
                                    } else {
                                        palette.text_muted()
                                    },
                                )),
                            if is_copied {
                                "已复制"
                            } else {
                                "复制 LaTeX 源码"
                            },
                            palette,
                        )),
                );
            }
            RichMdSegment::FooterNotes(rows) => {
                container = container.child(
                    div()
                        .w_full()
                        .min_w_0()
                        .mt(px(if is_first { 0.0 } else { S_16 - S_8 }))
                        .pt(px(S_8))
                        .border_t_1()
                        .border_color(palette.line())
                        .flex()
                        .flex_col()
                        .gap(px(S_4))
                        .children(rows.into_iter().map(|(tag, body)| {
                            let tag_fg = footer_tag_color(&tag, palette);
                            div()
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_start()
                                .gap(px(S_8))
                                .child(
                                    div()
                                        .flex_none()
                                        .min_w(px(52.0))
                                        .text_size(px(FS_12))
                                        .line_height(px(19.0))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tag_fg)
                                        .child(tag),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_size(px(FS_12))
                                        .line_height(px(19.0))
                                        .text_color(palette.text_subtle())
                                        .child(body),
                                )
                        })),
                );
            }
        }
    }

    container
        .when(show_reply_dot, |el| {
            el.child(
                div()
                    .pt(px(S_4))
                    .flex()
                    .items_center()
                    .child(animated_typing_cursor(
                        "live-reply-cursor",
                        15.0,
                        palette.signal(),
                    )),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{preprocess_inline_math, split_rich_markdown_segments, RichMdSegment};

    #[test]
    fn split_rich_markdown_segments_preserves_markdown_math_and_footer() {
        let parts = vec![(
            false,
            "# 标题\n\n普通段落。\n\n```rust\n【证据】not footer\n$$not math$$\n```\n\n$$\na^2 + b^2 = c^2\n$$\n\n【本次遵守】规则 A\n【证据】测试通过\n"
                .to_owned(),
        )];
        let segs = split_rich_markdown_segments(&parts);
        assert_eq!(segs.len(), 3);
        match &segs[0] {
            RichMdSegment::Markdown(md) => {
                assert!(md.contains("# 标题"));
                assert!(md.contains("【证据】not footer"));
                assert!(md.contains("$$not math$$"));
            }
            other => panic!("expected Markdown segment, got {other:?}"),
        }
        assert_eq!(segs[1], RichMdSegment::Math("a^2 + b^2 = c^2".to_owned()));
        assert_eq!(
            segs[2],
            RichMdSegment::FooterNotes(vec![
                ("本次遵守".to_owned(), "规则 A".to_owned()),
                ("证据".to_owned(), "测试通过".to_owned()),
            ])
        );
    }

    #[test]
    fn preprocess_inline_math_skips_inline_code_and_converts_math() {
        let line = "行内 `$x^2$` 保留，而 $x^2$ 与 \\(\\alpha\\) 会转换。";
        let out = preprocess_inline_math(line);
        assert!(out.contains("`$x^2$`"));
        assert!(!out.contains("\\(\\alpha\\)"));
        assert!(out.contains('α'));
    }
}
