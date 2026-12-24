//! 助手回复 Markdown 富文本渲染器（方案 A：Codex 桌面端风，零新增依赖）。
//!
//! 设计要点：
//! - 搭配外层 `720px` 阅读列宽，正文 `14px / 22.5px`（`1.6×` 行距），柔化正文 `alpha(0.88)` 突出加粗与标题；
//! - 组内紧、组间松的节奏：列表项间 `5px`、段落间 `12px`、标题前 `16–18px` 标题后 `4px`；
//! - 行内代码采用淡蓝/柔灰语义色 + 中等字重，去除全高直角色块避免阴影/割裂感；
//! - 支持嵌套列表、Markdown 表格、带语言标头与真实「复制」按钮及横向滚动的代码块；
//! - `【本次遵守】`/`【证据】`/`【待确认】` 降噪为细分割线后的紧凑无框脚注区，不抢正文视觉。

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Mutex, OnceLock};

use gpui::{
    canvas, div, prelude::*, px, rgb, AnyElement, ClipboardItem, Context, FontStyle, FontWeight,
    HighlightStyle, MouseButton, MouseDownEvent, Rgba, SharedString, StyledText,
};

use crate::components::animated_typing_cursor;
use crate::fm_state::{FmState, ToastNotice};
use crate::shell::ArcPiShell;
use crate::text_selection::ChatTextSelection;
use crate::theme::{
    FmPalette, UiFont as _, FS_12, FS_13, FS_14, FW_STRONG, R_4, R_8, S_12, S_16, S_4, S_6, S_8,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InlineKind {
    Bold,
    Italic,
    Code,
    Math,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InlineRun {
    pub range: Range<usize>,
    pub kind: InlineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListItemKind {
    Bullet,
    Ordered(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub depth: u8,
    pub kind: ListItemKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdBlock {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph {
        text: String,
    },
    List(Vec<ListEntry>),
    Quote {
        text: String,
    },
    CodeBlock {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Rule,
    Math {
        tex: String,
    },
    FooterNotes(Vec<(String, String)>),
}

/// 将常见 LaTeX 记号转换为可读 Unicode 预览，不引入额外公式渲染依赖。
#[allow(clippy::collapsible_if)]
pub(crate) fn latex_to_unicode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let chars: Vec<char> = input.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '\\' {
            // 读取命令名
            let mut j = i + 1;
            let mut cmd = String::new();
            while j < chars.len() && chars[j].is_ascii_alphabetic() {
                cmd.push(chars[j]);
                j += 1;
            }
            if cmd.is_empty() {
                if let Some(&next) = chars.get(j) {
                    match next {
                        ',' | ';' | ':' | '!' | ' ' => {
                            out.push(' ');
                            i = j + 1;
                            continue;
                        }
                        '{' | '}' | '%' | '$' | '#' | '&' | '_' => {
                            out.push(next);
                            i = j + 1;
                            continue;
                        }
                        '\\' => {
                            out.push('\n');
                            i = j + 1;
                            continue;
                        }
                        _ => {
                            out.push(next);
                            i = j + 1;
                            continue;
                        }
                    }
                } else {
                    out.push('\\');
                    i += 1;
                    continue;
                }
            }
            let mapped = match cmd.as_str() {
                "times" => "×",
                "cdot" => "·",
                "pm" => "±",
                "mp" => "∓",
                "le" | "leq" => "≤",
                "ge" | "geq" => "≥",
                "neq" | "ne" => "≠",
                "approx" => "≈",
                "equiv" => "≡",
                "infty" => "∞",
                "sum" => "∑",
                "prod" => "∏",
                "int" => "∫",
                "to" | "rightarrow" => "→",
                "leftarrow" => "←",
                "leftrightarrow" => "↔",
                "Rightarrow" => "⇒",
                "in" => "∈",
                "notin" => "∉",
                "subset" => "⊂",
                "subseteq" => "⊆",
                "cup" => "∪",
                "cap" => "∩",
                "alpha" => "α",
                "beta" => "β",
                "gamma" => "γ",
                "delta" => "δ",
                "epsilon" => "ε",
                "theta" => "θ",
                "lambda" => "λ",
                "mu" => "μ",
                "pi" => "π",
                "rho" => "ρ",
                "sigma" => "σ",
                "tau" => "τ",
                "phi" => "φ",
                "omega" => "ω",
                "Delta" => "Δ",
                "Sigma" => "Σ",
                "Omega" => "Ω",
                "left" | "right" | "big" | "Big" | "bigg" | "Bigg" => "",
                "text" | "mathrm" | "mathbf" | "mathcal" | "operatorname" => "__IDENT__",
                "frac" | "sqrt" => "__PENDING__",
                _ => {
                    out.push('\\');
                    out.push_str(&cmd);
                    i = j;
                    continue;
                }
            };
            if mapped == "__IDENT__" {
                // 透传 {...} 内部文本
                if chars.get(j) == Some(&'{') {
                    if let Some(end) = matching_brace(&chars, j) {
                        let inner: String = chars[j + 1..end].iter().collect();
                        out.push_str(&latex_to_unicode(&inner));
                        i = end + 1;
                        continue;
                    }
                }
                i = j;
                continue;
            }
            if mapped == "__PENDING__" {
                if chars.get(j) == Some(&'{') {
                    if let Some(end1) = matching_brace(&chars, j) {
                        let a: String = chars[j + 1..end1].iter().collect();
                        let a_pretty = latex_to_unicode(&a);
                        if cmd == "sqrt" {
                            out.push_str(&format!("√({a_pretty})"));
                            i = end1 + 1;
                            continue;
                        }
                        let mut k = end1 + 1;
                        while k < chars.len() && chars[k].is_whitespace() {
                            k += 1;
                        }
                        if chars.get(k) == Some(&'{') {
                            if let Some(end2) = matching_brace(&chars, k) {
                                let b: String = chars[k + 1..end2].iter().collect();
                                let b_pretty = latex_to_unicode(&b);
                                out.push_str(&format!("{a_pretty}/{b_pretty}"));
                                i = end2 + 1;
                                continue;
                            }
                        }
                        out.push_str(&a_pretty);
                        i = end1 + 1;
                        continue;
                    }
                }
            }
            if mapped != "__PENDING__" {
                out.push_str(mapped);
            }
            i = j;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.replace("__IDENT__", "")
}

fn matching_brace(chars: &[char], open_idx: usize) -> Option<usize> {
    let mut depth = 0i32;
    for (idx, ch) in chars.iter().enumerate().skip(open_idx) {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(idx);
                }
            }
            _ => {}
        }
    }
    None
}

/// 将行内 `**粗体**`、`*斜体*`、`` `代码` `` 解析为纯文本 + 有序不重叠 UTF-8 高亮区间。
pub fn parse_inline_spans(raw: &str) -> (String, Vec<InlineRun>) {
    let mut out = String::with_capacity(raw.len());
    let mut runs = Vec::new();
    let bytes = raw.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if bytes[i] == b'`' {
            if let Some(rel_end) = raw[i + 1..].find('`') {
                let inner = &raw[i + 1..i + 1 + rel_end];
                if !inner.is_empty() {
                    let start = out.len();
                    out.push_str(inner);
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
        // 行内公式：$...$ 或 \(...\)，避免内部 * _ \ 被后续 Markdown 规则破坏。
        if bytes[i] == b'$' && bytes.get(i + 1) != Some(&b'$') {
            if let Some(rel_end) = raw[i + 1..].find('$') {
                let inner = &raw[i + 1..i + 1 + rel_end];
                if !inner.is_empty()
                    && !inner.starts_with(char::is_whitespace)
                    && !inner.ends_with(char::is_whitespace)
                    && !inner.contains('\n')
                {
                    let start = out.len();
                    out.push_str(&latex_to_unicode(inner));
                    let end = out.len();
                    runs.push(InlineRun {
                        range: start..end,
                        kind: InlineKind::Math,
                    });
                    i = i + 1 + rel_end + 1;
                    continue;
                }
            }
        }
        if bytes[i] == b'\\' && bytes.get(i + 1) == Some(&b'(') {
            if let Some(rel_end) = raw[i + 2..].find("\\)") {
                let inner = &raw[i + 2..i + 2 + rel_end];
                if !inner.is_empty() {
                    let start = out.len();
                    out.push_str(&latex_to_unicode(inner));
                    let end = out.len();
                    runs.push(InlineRun {
                        range: start..end,
                        kind: InlineKind::Math,
                    });
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }
        if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'*') {
            if let Some(rel_end) = raw[i + 2..].find("**") {
                let inner = &raw[i + 2..i + 2 + rel_end];
                if !inner.is_empty() {
                    let start = out.len();
                    if inner.contains('`') {
                        let (sub_plain, sub_runs) = parse_inline_spans(inner);
                        let sub_end = start + sub_plain.len();
                        out.push_str(&sub_plain);
                        let mut cursor = start;
                        for run in sub_runs {
                            let rs = start + run.range.start;
                            let re = start + run.range.end;
                            if rs > cursor {
                                runs.push(InlineRun {
                                    range: cursor..rs,
                                    kind: InlineKind::Bold,
                                });
                            }
                            runs.push(InlineRun {
                                range: rs..re,
                                kind: run.kind,
                            });
                            cursor = re;
                        }
                        if cursor < sub_end {
                            runs.push(InlineRun {
                                range: cursor..sub_end,
                                kind: InlineKind::Bold,
                            });
                        }
                    } else {
                        out.push_str(inner);
                        let end = out.len();
                        runs.push(InlineRun {
                            range: start..end,
                            kind: InlineKind::Bold,
                        });
                    }
                    i = i + 2 + rel_end + 2;
                    continue;
                }
            }
        }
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

fn parse_footer_line(trimmed: &str) -> Option<(String, String)> {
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

fn parse_list_entry(raw_line: &str) -> Option<ListEntry> {
    let leading_spaces = raw_line
        .bytes()
        .take_while(|b| *b == b' ' || *b == b'\t')
        .map(|b| if b == b'\t' { 2usize } else { 1usize })
        .sum::<usize>();
    let depth = (leading_spaces / 2).min(3) as u8;
    let trimmed = raw_line.trim_start();

    if let Some(item) = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .or_else(|| trimmed.strip_prefix("• "))
    {
        return Some(ListEntry {
            depth,
            kind: ListItemKind::Bullet,
            text: item.trim_end().to_owned(),
        });
    }
    if let Some(dot) = trimmed.find(". ") {
        let num = &trimmed[..dot];
        if !num.is_empty() && num.len() <= 3 && num.bytes().all(|b| b.is_ascii_digit()) {
            return Some(ListEntry {
                depth,
                kind: ListItemKind::Ordered(num.to_owned()),
                text: trimmed[dot + 2..].trim_start().trim_end().to_owned(),
            });
        }
    }
    None
}

fn is_table_line(trimmed: &str) -> bool {
    trimmed.starts_with('|') && trimmed.ends_with('|') && trimmed.matches('|').count() >= 3
}

fn is_table_separator(trimmed: &str) -> bool {
    let inner = trimmed.trim_matches('|');
    !inner.is_empty()
        && inner.split('|').all(|cell| {
            let c = cell.trim();
            !c.is_empty() && c.bytes().all(|b| b == b'-' || b == b':' || b == b' ')
        })
}

fn split_table_cells(trimmed: &str) -> Vec<String> {
    trimmed
        .trim_start_matches('|')
        .trim_end_matches('|')
        .split('|')
        .map(|c| c.trim().to_owned())
        .collect()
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

    let lines: Vec<&str> = joined.lines().collect();
    let mut blocks = Vec::new();
    let mut in_code = false;
    let mut code_lang = String::new();
    let mut code_lines: Vec<&str> = Vec::new();
    let mut para_buf: Vec<String> = Vec::new();
    let mut list_buf: Vec<ListEntry> = Vec::new();
    let mut footer_buf: Vec<(String, String)> = Vec::new();

    let flush_para = |blocks: &mut Vec<MdBlock>, buf: &mut Vec<String>| {
        if !buf.is_empty() {
            blocks.push(MdBlock::Paragraph {
                text: buf.join("\n"),
            });
            buf.clear();
        }
    };
    let flush_list = |blocks: &mut Vec<MdBlock>, buf: &mut Vec<ListEntry>| {
        if !buf.is_empty() {
            blocks.push(MdBlock::List(std::mem::take(buf)));
        }
    };
    let flush_footer = |blocks: &mut Vec<MdBlock>, buf: &mut Vec<(String, String)>| {
        if !buf.is_empty() {
            blocks.push(MdBlock::FooterNotes(std::mem::take(buf)));
        }
    };

    let mut i = 0usize;
    while i < lines.len() {
        let raw_line = lines[i];
        let trimmed = raw_line.trim();
        i += 1;

        if let Some(after_fence) = trimmed.strip_prefix("```") {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            flush_footer(&mut blocks, &mut footer_buf);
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
            flush_list(&mut blocks, &mut list_buf);
            flush_footer(&mut blocks, &mut footer_buf);
            continue;
        }
        if let Some(row) = parse_footer_line(trimmed) {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            footer_buf.push(row);
            continue;
        }
        flush_footer(&mut blocks, &mut footer_buf);

        // 独立公式块：$$ ... $$ 或 \[ ... \]
        let math_delim = if trimmed.starts_with("$$") {
            Some(("$$", "$$"))
        } else if trimmed.starts_with("\\[") {
            Some(("\\[", "\\]"))
        } else {
            None
        };
        if let Some((open, close)) = math_delim {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            let rest = trimmed.strip_prefix(open).unwrap_or(trimmed).trim();
            if let Some(inner) = rest.strip_suffix(close) {
                if !inner.trim().is_empty() {
                    blocks.push(MdBlock::Math {
                        tex: inner.trim().to_owned(),
                    });
                    continue;
                }
            }
            let mut parts = Vec::new();
            if !rest.is_empty() {
                parts.push(rest.to_owned());
            }
            while let Some(next_line) = lines.get(i) {
                let next_trimmed = next_line.trim();
                i += 1;
                if let Some(before_close) = next_trimmed.strip_suffix(close) {
                    if !before_close.trim().is_empty() {
                        parts.push(before_close.trim().to_owned());
                    }
                    break;
                }
                parts.push(next_trimmed.to_owned());
            }
            blocks.push(MdBlock::Math {
                tex: parts.join("\n"),
            });
            continue;
        }

        // Markdown 表格：至少有表头行 + 分隔行
        if is_table_line(trimmed)
            && lines
                .get(i)
                .is_some_and(|next| is_table_separator(next.trim()))
        {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            let headers = split_table_cells(trimmed);
            i += 1; // 跳过 | --- | --- |
            let mut rows = Vec::new();
            while let Some(row_line) = lines.get(i) {
                let rt = row_line.trim();
                if !is_table_line(rt) {
                    break;
                }
                rows.push(split_table_cells(rt));
                i += 1;
            }
            blocks.push(MdBlock::Table { headers, rows });
            continue;
        }

        if trimmed == "---" || trimmed == "***" {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            blocks.push(MdBlock::Rule);
            continue;
        }
        if let Some(h) = trimmed
            .strip_prefix("### ")
            .map(|t| (3u8, t))
            .or_else(|| trimmed.strip_prefix("## ").map(|t| (2u8, t)))
            .or_else(|| trimmed.strip_prefix("# ").map(|t| (1u8, t)))
        {
            flush_para(&mut blocks, &mut para_buf);
            flush_list(&mut blocks, &mut list_buf);
            blocks.push(MdBlock::Heading {
                level: h.0,
                text: h.1.trim().to_owned(),
            });
            continue;
        }
        if let Some(entry) = parse_list_entry(raw_line) {
            flush_para(&mut blocks, &mut para_buf);
            list_buf.push(entry);
            continue;
        }
        flush_list(&mut blocks, &mut list_buf);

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
    flush_list(&mut blocks, &mut list_buf);
    flush_footer(&mut blocks, &mut footer_buf);
    blocks
}

fn code_keyword_table(lang: &str) -> &'static [&'static str] {
    match lang {
        "rust" | "rs" => &[
            "fn", "let", "mut", "pub", "struct", "enum", "impl", "trait", "use", "mod", "crate",
            "self", "Self", "super", "match", "if", "else", "for", "while", "loop", "return",
            "break", "continue", "const", "static", "async", "await", "move", "where", "type",
            "ref", "as", "in", "dyn", "unsafe", "extern", "true", "false", "Some", "None", "Ok",
            "Err",
        ],
        "js" | "javascript" | "ts" | "typescript" | "tsx" | "jsx" => &[
            "const",
            "let",
            "var",
            "function",
            "return",
            "if",
            "else",
            "for",
            "while",
            "switch",
            "case",
            "break",
            "continue",
            "import",
            "export",
            "from",
            "default",
            "class",
            "extends",
            "new",
            "this",
            "async",
            "await",
            "try",
            "catch",
            "finally",
            "throw",
            "typeof",
            "instanceof",
            "in",
            "of",
            "null",
            "undefined",
            "true",
            "false",
            "interface",
            "type",
            "enum",
            "implements",
            "public",
            "private",
            "readonly",
        ],
        "python" | "py" => &[
            "def", "class", "import", "from", "as", "return", "if", "elif", "else", "for", "while",
            "in", "not", "and", "or", "is", "None", "True", "False", "try", "except", "finally",
            "raise", "with", "lambda", "yield", "pass", "break", "continue", "global", "nonlocal",
            "async", "await", "match", "case",
        ],
        "json" => &["true", "false", "null"],
        "bash" | "sh" | "shell" | "zsh" => &[
            "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "case", "esac", "while",
            "until", "function", "return", "export", "local", "readonly", "echo", "cd", "pwd",
            "exit", "source", "alias", "unset", "set",
        ],
        "sql" => &[
            "select", "SELECT", "from", "FROM", "where", "WHERE", "insert", "INSERT", "update",
            "UPDATE", "delete", "DELETE", "create", "CREATE", "table", "TABLE", "alter", "ALTER",
            "drop", "DROP", "join", "JOIN", "on", "ON", "group", "GROUP", "by", "BY", "order",
            "ORDER", "having", "HAVING", "limit", "LIMIT", "into", "INTO", "values", "VALUES",
            "null", "NULL", "and", "AND", "or", "OR", "not", "NOT",
        ],
        "go" => &[
            "func",
            "package",
            "import",
            "var",
            "const",
            "type",
            "struct",
            "interface",
            "if",
            "else",
            "for",
            "range",
            "return",
            "go",
            "defer",
            "chan",
            "map",
            "select",
            "case",
            "switch",
            "default",
            "nil",
            "true",
            "false",
        ],
        "c" | "cpp" | "c++" | "java" | "cs" | "csharp" => &[
            "int",
            "void",
            "char",
            "bool",
            "double",
            "float",
            "long",
            "short",
            "unsigned",
            "struct",
            "class",
            "public",
            "private",
            "protected",
            "static",
            "const",
            "return",
            "if",
            "else",
            "for",
            "while",
            "switch",
            "case",
            "break",
            "continue",
            "new",
            "delete",
            "namespace",
            "using",
            "template",
            "typename",
            "auto",
            "true",
            "false",
            "null",
        ],
        _ => &[
            "if", "else", "for", "while", "return", "function", "fn", "let", "const", "def",
            "class", "import", "export", "true", "false", "null", "None",
        ],
    }
}

fn code_highlight_style(kind: u8, palette: &FmPalette) -> HighlightStyle {
    let color = match kind {
        0 => palette.syntax_keyword(),
        1 => palette.syntax_string(),
        2 => palette.syntax_comment(),
        _ => palette.syntax_number(),
    };
    HighlightStyle {
        color: Some(color.into()),
        font_style: if kind == 2 {
            Some(FontStyle::Italic)
        } else {
            None
        },
        ..Default::default()
    }
}

type HighlightKinds = Vec<(Range<usize>, u8)>;
type HighlightCache = Mutex<HashMap<u64, HighlightKinds>>;

fn highlight_cache() -> &'static HighlightCache {
    static CACHE: OnceLock<HighlightCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hash_highlight_input(lang: &str, code: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    lang.hash(&mut hasher);
    code.hash(&mut hasher);
    hasher.finish()
}

fn compute_code_highlight_kinds(lang: &str, code: &str) -> Vec<(Range<usize>, u8)> {
    let lower = lang.trim().to_ascii_lowercase();
    let keywords = code_keyword_table(&lower);
    let hash_comment = matches!(
        lower.as_str(),
        "python" | "py" | "bash" | "sh" | "shell" | "zsh" | "yaml" | "yml" | "toml" | "ruby"
    );
    let slash_comment = !matches!(
        lower.as_str(),
        "python" | "py" | "bash" | "sh" | "shell" | "zsh" | "yaml" | "yml" | "toml" | "ruby"
    );
    let bytes = code.as_bytes();
    let mut spans: Vec<(Range<usize>, u8)> = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            i += 1;
            continue;
        }
        if slash_comment && b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(bytes.len());
            spans.push((start..i, 2));
            continue;
        }
        if slash_comment && b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            spans.push((start..i, 2));
            continue;
        }
        if hash_comment && b == b'#' {
            let start = i;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            spans.push((start..i, 2));
            continue;
        }
        if matches!(b, b'"' | b'\'' | b'`') {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() {
                let cur = bytes[i];
                if cur == b'\\' && i + 1 < bytes.len() {
                    i += 2;
                    continue;
                }
                if cur == quote {
                    i += 1;
                    break;
                }
                if cur == b'\n' && quote != b'`' {
                    break;
                }
                if cur < 0x80 {
                    i += 1;
                } else {
                    let ch = code[i..].chars().next().unwrap_or(' ');
                    i += ch.len_utf8();
                }
            }
            spans.push((start..i, 1));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            i += 1;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'.'
                    || bytes[i] == b'_'
                    || bytes[i] == b'x')
            {
                i += 1;
            }
            spans.push((start..i, 3));
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            i += 1;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &code[start..i];
            if keywords.contains(&word) {
                spans.push((start..i, 0));
            }
            continue;
        }
        if b < 0x80 {
            i += 1;
        } else {
            let ch = code[i..].chars().next().unwrap_or(' ');
            i += ch.len_utf8();
        }
    }
    spans
}

fn cached_code_highlight_kinds(lang: &str, code: &str) -> Vec<(Range<usize>, u8)> {
    let key = hash_highlight_input(lang, code);
    if let Ok(cache) = highlight_cache().lock() {
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
    }
    let spans = compute_code_highlight_kinds(lang, code);
    if let Ok(mut cache) = highlight_cache().lock() {
        if cache.len() >= 512 {
            cache.clear();
        }
        cache.insert(key, spans.clone());
    }
    spans
}

/// 零依赖轻量代码高亮：识别注释、字符串、数字与常见语言关键字，返回有序不重叠字节区间。
pub(crate) fn code_highlight_spans(
    lang: &str,
    code: &str,
    palette: &FmPalette,
) -> Vec<(Range<usize>, HighlightStyle)> {
    cached_code_highlight_kinds(lang, code)
        .into_iter()
        .map(|(range, kind)| (range, code_highlight_style(kind, palette)))
        .collect()
}

fn code_styled_text(code: &str, lang: &str, palette: &FmPalette) -> StyledText {
    let spans = code_highlight_spans(lang, code, palette);
    if spans.is_empty() {
        StyledText::new(code.to_owned())
    } else {
        StyledText::new(code.to_owned()).with_highlights(spans)
    }
}

fn inline_highlight(kind: InlineKind, palette: &FmPalette, selected: bool) -> HighlightStyle {
    let code_fg = palette.inline_code();
    let mut style = match kind {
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
            // GPUI HighlightStyle::background_color 仅支持全行高直角底色，移除以避免正文出现硬边矩形阴影
            color: Some(code_fg.into()),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        },
        InlineKind::Math => HighlightStyle {
            color: Some(palette.text().into()),
            font_style: Some(FontStyle::Italic),
            font_weight: Some(FontWeight::MEDIUM),
            ..Default::default()
        },
    };
    if selected {
        style.background_color = Some(palette.selection().into());
    }
    style
}

fn build_styled_text_selected(
    raw: &str,
    palette: &FmPalette,
    selection: Option<Range<usize>>,
) -> StyledText {
    let (plain, runs) = parse_inline_spans(raw);
    let selection = selection.and_then(|range| {
        let len = plain.len();
        let start = range.start.min(len);
        let end = range.end.min(len);
        (start < end).then_some(start..end)
    });
    if runs.is_empty() && selection.is_none() {
        return StyledText::new(plain);
    }
    let mut boundaries = vec![0usize, plain.len()];
    for run in &runs {
        boundaries.push(run.range.start);
        boundaries.push(run.range.end);
    }
    if let Some(range) = &selection {
        boundaries.push(range.start);
        boundaries.push(range.end);
    }
    boundaries.sort_unstable();
    boundaries.dedup();
    let mut highlights = Vec::new();
    for pair in boundaries.windows(2) {
        let start = pair[0];
        let end = pair[1];
        if start >= end {
            continue;
        }
        let kind = runs
            .iter()
            .find(|run| run.range.start <= start && start < run.range.end)
            .map(|run| run.kind);
        let selected = selection
            .as_ref()
            .is_some_and(|range| start >= range.start && end <= range.end);
        if kind.is_none() && !selected {
            continue;
        }
        let style = match kind {
            Some(kind) => inline_highlight(kind, palette, selected),
            None => HighlightStyle {
                background_color: Some(palette.selection().into()),
                ..Default::default()
            },
        };
        highlights.push((start..end, style));
    }
    if highlights.is_empty() {
        StyledText::new(plain)
    } else {
        StyledText::new(plain).with_highlights(highlights)
    }
}

fn build_styled_text(raw: &str, palette: &FmPalette) -> StyledText {
    build_styled_text_selected(raw, palette, None)
}

#[allow(clippy::too_many_arguments)]
fn selectable_text_block(
    fm: &FmState,
    block_id: &str,
    raw: &str,
    font_size: f32,
    line_height: f32,
    color: Rgba,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let (plain, _) = parse_inline_spans(raw);
    let selection_range = fm
        .chat_text_selection
        .as_ref()
        .filter(|selection| selection.block_id == block_id)
        .map(ChatTextSelection::range);
    let styled = build_styled_text_selected(raw, palette, selection_range);
    let probe = fm.text_block_probe(block_id);
    let probe_paint = probe.clone();
    let probe_down = probe;
    let id_down = block_id.to_owned();
    let plain_down = plain;
    div()
        .relative()
        .w_full()
        .min_w_0()
        .text_size(px(font_size))
        .line_height(px(line_height))
        .text_color(color)
        .child(
            canvas(
                move |bounds, _w, _cx| {
                    let left = f32::from(bounds.origin.x);
                    let top = f32::from(bounds.origin.y);
                    let width = f32::from(bounds.size.width);
                    let height = f32::from(bounds.size.height);
                    probe_paint.set(Some([left, top, width, height]));
                },
                |_bounds, (), _w, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &MouseDownEvent, window, cx| {
                let Some(rect) = probe_down.get() else {
                    return;
                };
                let mut selection = ChatTextSelection {
                    block_id: id_down.clone(),
                    text: plain_down.clone(),
                    anchor: 0,
                    focus: 0,
                    dragging: true,
                    rect,
                    font_size,
                    line_height,
                };
                let byte = selection.byte_at_point(
                    window,
                    f32::from(ev.position.x),
                    f32::from(ev.position.y),
                );
                selection.anchor = byte;
                selection.focus = byte;
                this.fm.chat_text_selection = Some(selection);
                cx.stop_propagation();
                cx.notify();
            }),
        )
        .child(styled)
        .into_any_element()
}

fn footer_tag_color(tag: &str, palette: &FmPalette) -> gpui::Rgba {
    let dark = palette.is_dark;
    match tag {
        "本次遵守" => {
            if dark {
                rgb(0x6ee7b7)
            } else {
                rgb(0x0f6b47)
            }
        }
        "证据" => {
            if dark {
                rgb(0x7cc4fa)
            } else {
                rgb(0x1d5fa7)
            }
        }
        "待确认" => {
            if dark {
                rgb(0xfbbf6b)
            } else {
                rgb(0x9a5b13)
            }
        }
        _ => palette.text_subtle(),
    }
}

/// 关闭“流式 Markdown 排版”时的纯文本降级渲染。
pub fn render_assistant_plain(
    id_prefix: String,
    parts: &[(bool, String)],
    show_reply_dot: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let _ = cx;
    let text = parts
        .iter()
        .map(|(is_code, text)| {
            if *is_code {
                format!("```\n{text}\n```")
            } else {
                text.clone()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut root = div()
        .w_full()
        .min_w_0()
        .text_size(px(FS_14))
        .line_height(px(22.5))
        .text_color(palette.text().alpha(0.88))
        .child(text);
    if show_reply_dot {
        root = root.child(animated_typing_cursor(
            SharedString::from(format!("{id_prefix}-plain-dot")),
            16.0,
            palette.text().alpha(0.6),
        ));
    }
    root.into_any_element()
}

fn markdown_cache() -> &'static Mutex<HashMap<u64, Vec<MdBlock>>> {
    static CACHE: OnceLock<Mutex<HashMap<u64, Vec<MdBlock>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn hash_markdown_parts(parts: &[(bool, String)]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    parts.len().hash(&mut hasher);
    for (is_code, text) in parts {
        is_code.hash(&mut hasher);
        text.hash(&mut hasher);
    }
    hasher.finish()
}

fn cached_markdown_blocks(parts: &[(bool, String)]) -> Vec<MdBlock> {
    let key = hash_markdown_parts(parts);
    if let Ok(cache) = markdown_cache().lock() {
        if let Some(found) = cache.get(&key) {
            return found.clone();
        }
    }
    let blocks = parse_markdown_blocks(parts);
    if let Ok(mut cache) = markdown_cache().lock() {
        if cache.len() >= 400 {
            cache.clear();
        }
        cache.insert(key, blocks.clone());
    }
    blocks
}

/// 从设置页注入的 Markdown 排版偏好。
#[derive(Debug, Clone)]
pub struct MarkdownPrefs {
    pub font_scale: f32,
    pub code_wrap: bool,
    pub code_collapse: bool,
    pub copied_id: Option<String>,
}

impl Default for MarkdownPrefs {
    fn default() -> Self {
        Self {
            font_scale: 1.0,
            code_wrap: false,
            code_collapse: true,
            copied_id: None,
        }
    }
}

/// 方案 A（Codex 桌面端风）：克制字号、柔化正文、组内紧组间松、真实表格、可复制代码块与安静脚注。
pub fn render_assistant_markdown(
    fm: &FmState,
    id_prefix: String,
    parts: &[(bool, String)],
    show_reply_dot: bool,
    prefs: &MarkdownPrefs,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let blocks = cached_markdown_blocks(parts);
    let body_fg = palette.text().alpha(0.88);
    let heading_fg = palette.text();
    let total_blocks = blocks.len();

    let mut container = div().w_full().min_w_0().flex().flex_col();

    for (bi, block) in blocks.into_iter().enumerate() {
        let is_first = bi == 0;
        let is_last = bi + 1 == total_blocks;
        let bottom_gap = if is_last {
            0.0
        } else {
            match &block {
                MdBlock::Heading { .. } => 6.0,
                MdBlock::Paragraph { .. } => 11.0,
                MdBlock::List(_) => 10.0,
                MdBlock::CodeBlock { .. } | MdBlock::Table { .. } => 11.0,
                MdBlock::Quote { .. } => 10.0,
                MdBlock::Rule => 10.0,
                MdBlock::Math { .. } => 11.0,
                MdBlock::FooterNotes(_) => 6.0,
            }
        };

        let elem = match block {
            MdBlock::Heading { level, text } => {
                let (sz, lh, top_pad) = match level {
                    1 => (18.0, 26.0, if is_first { 0.0 } else { 18.0 }),
                    2 => (16.0, 24.0, if is_first { 0.0 } else { 16.0 }),
                    _ => (14.5, 22.0, if is_first { 0.0 } else { 12.0 }),
                };
                div()
                    .w_full()
                    .min_w_0()
                    .pt(px(top_pad))
                    .pb(px(bottom_gap))
                    .text_size(px(sz))
                    .line_height(px(lh))
                    .font_weight(FW_STRONG)
                    .text_color(heading_fg)
                    .child(selectable_text_block(
                        fm,
                        &format!("{id_prefix}-h{bi}"),
                        &text,
                        sz,
                        lh,
                        heading_fg,
                        palette,
                        cx,
                    ))
                    .into_any_element()
            }
            MdBlock::Paragraph { text } => div()
                .w_full()
                .min_w_0()
                .pb(px(bottom_gap))
                .text_size(px(FS_14))
                .line_height(px(22.5))
                .text_color(body_fg)
                .child(selectable_text_block(
                    fm,
                    &format!("{id_prefix}-p{bi}"),
                    &text,
                    FS_14,
                    22.5,
                    body_fg,
                    palette,
                    cx,
                ))
                .into_any_element(),
            MdBlock::List(items) => div()
                .w_full()
                .min_w_0()
                .pb(px(bottom_gap))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .children(items.into_iter().enumerate().map(|(li, entry)| {
                    let indent = 6.0 + f32::from(entry.depth) * 18.0;
                    let marker = match entry.kind {
                        ListItemKind::Bullet => {
                            let dot = div().size(px(4.5)).rounded_full();
                            let dot = if entry.depth == 0 {
                                dot.bg(palette.text_subtle())
                            } else {
                                dot.border_1().border_color(palette.text_subtle())
                            };
                            div().pt(px(9.0)).flex_none().child(dot).into_any_element()
                        }
                        ListItemKind::Ordered(num) => div()
                            .flex_none()
                            .min_w(px(18.0))
                            .text_size(px(FS_13))
                            .line_height(px(22.0))
                            .text_color(palette.text_subtle())
                            .child(format!("{num}."))
                            .into_any_element(),
                    };
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(px(indent))
                        .flex()
                        .items_start()
                        .gap(px(S_8))
                        .child(marker)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(FS_14))
                                .line_height(px(22.0))
                                .text_color(body_fg)
                                .child(selectable_text_block(
                                    fm,
                                    &format!("{id_prefix}-l{bi}-{li}"),
                                    &entry.text,
                                    FS_14,
                                    22.0,
                                    body_fg,
                                    palette,
                                    cx,
                                )),
                        )
                }))
                .into_any_element(),
            MdBlock::Quote { text } => div()
                .w_full()
                .min_w_0()
                .pb(px(bottom_gap))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .pl(px(S_12))
                        .py(px(2.0))
                        .border_l_2()
                        .border_color(palette.line_strong())
                        .text_size(px(FS_14))
                        .line_height(px(22.0))
                        .text_color(palette.text_muted())
                        .child(selectable_text_block(
                            fm,
                            &format!("{id_prefix}-q{bi}"),
                            &text,
                            FS_14,
                            22.0,
                            palette.text_muted(),
                            palette,
                            cx,
                        )),
                )
                .into_any_element(),
            MdBlock::Math { tex } => {
                let pretty = latex_to_unicode(&tex);
                let copy_text = pretty.clone();
                let copy_key = format!("{id_prefix}-math-copy-{bi}");
                let copy_id = SharedString::from(copy_key.clone());
                let is_copied = prefs.copied_id.as_deref() == Some(copy_key.as_str());
                div()
                    .w_full()
                    .min_w_0()
                    .pb(px(bottom_gap))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .px(px(S_12))
                            .py(px(S_8))
                            .rounded(px(R_8))
                            .bg(palette.wash())
                            .border_1()
                            .border_color(palette.line())
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_8))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .mono_font()
                                    .text_size(px(FS_14))
                                    .line_height(px(22.5))
                                    .text_color(palette.text())
                                    .child(SharedString::from(pretty)),
                            )
                            .child(
                                div()
                                    .id(copy_id)
                                    .flex_none()
                                    .px(px(S_6))
                                    .py(px(2.0))
                                    .rounded(px(R_4))
                                    .text_size(px(FS_12))
                                    .text_color(if is_copied {
                                        palette.success
                                    } else {
                                        palette.text_muted()
                                    })
                                    .cursor_pointer()
                                    .hover(|s| {
                                        s.bg(palette.wash_strong()).text_color(palette.text())
                                    })
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy_text.clone(),
                                        ));
                                        this.fm.settings.copied_feedback =
                                            Some((copy_key.clone(), std::time::Instant::now()));
                                        this.fm.toast = Some(ToastNotice {
                                            message: "已复制公式".to_owned(),
                                            can_undo: false,
                                        });
                                        cx.notify();
                                    }))
                                    .child(if is_copied { "✓ 已复制" } else { "复制" }),
                            ),
                    )
                    .into_any_element()
            }
            MdBlock::CodeBlock { lang, code } => {
                let copy_text = code.clone();
                let copy_key = format!("{id_prefix}-copy-{bi}");
                let copy_id = SharedString::from(copy_key.clone());
                let is_copied = prefs.copied_id.as_deref() == Some(copy_key.as_str());
                let scroll_id = SharedString::from(format!("{id_prefix}-code-{bi}"));
                let lang_label = if lang.is_empty() {
                    "code".to_owned()
                } else {
                    lang
                };
                let line_count = code.lines().count();
                let collapsed = prefs.code_collapse && line_count > 24;
                let display_code = if collapsed {
                    code.lines().take(24).collect::<Vec<_>>().join("\n")
                } else {
                    code.clone()
                };
                let code_fs = (FS_13 * prefs.font_scale).round();
                let code_lh = (20.0 * prefs.font_scale).round();
                div()
                    .w_full()
                    .min_w_0()
                    .pb(px(bottom_gap))
                    .child(
                        div()
                            .w_full()
                            .min_w_0()
                            .rounded(px(10.0))
                            .bg(palette.card())
                            .border_1()
                            .border_color(palette.line())
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .h(px(30.0))
                                    .w_full()
                                    .rounded_t(px(9.0))
                                    .px(px(S_12))
                                    .bg(palette.wash())
                                    .border_b_1()
                                    .border_color(palette.line())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        div()
                                            .mono_font()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(lang_label.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(copy_id)
                                            .px(px(S_6))
                                            .py(px(2.0))
                                            .rounded(px(R_4))
                                            .text_size(px(FS_12))
                                            .text_color(if is_copied {
                                                palette.success
                                            } else {
                                                palette.text_muted()
                                            })
                                            .cursor_pointer()
                                            .hover(|s| {
                                                s.bg(palette.wash_strong())
                                                    .text_color(palette.text())
                                            })
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    copy_text.clone(),
                                                ));
                                                this.fm.settings.copied_feedback = Some((
                                                    copy_key.clone(),
                                                    std::time::Instant::now(),
                                                ));
                                                this.fm.toast = Some(ToastNotice {
                                                    message: "已复制代码".to_owned(),
                                                    can_undo: false,
                                                });
                                                cx.notify();
                                            }))
                                            .child(if is_copied {
                                                "✓ 已复制"
                                            } else {
                                                "复制"
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .id(scroll_id)
                                    .w_full()
                                    .min_w_0()
                                    .rounded_b(px(if collapsed { 0.0 } else { 9.0 }))
                                    .when(!prefs.code_wrap, |el| el.overflow_x_scroll())
                                    .p(px(S_12))
                                    .mono_font()
                                    .text_size(px(code_fs))
                                    .line_height(px(code_lh))
                                    .text_color(palette.text())
                                    .child(code_styled_text(&display_code, &lang_label, palette)),
                            )
                            .when(collapsed, |el| {
                                el.child(
                                    div()
                                        .px(px(S_12))
                                        .py(px(S_6))
                                        .bg(palette.wash())
                                        .border_t_1()
                                        .border_color(palette.line())
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_subtle())
                                        .child(format!(
                                            "已按设置折叠（显示前 24 / 共 {line_count} 行；可在「设置 → 外观」关闭自动折叠）"
                                        )),
                                )
                            }),
                    )
                    .into_any_element()
            }
            MdBlock::Table { headers, rows } => div()
                .w_full()
                .min_w_0()
                .pb(px(bottom_gap))
                .child(
                    div()
                        .w_full()
                        .min_w_0()
                        .rounded(px(R_8))
                        .border_1()
                        .border_color(palette.line())
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .w_full()
                                .rounded_t(px(R_8 - 1.0))
                                .bg(palette.wash())
                                .flex()
                                .children(headers.into_iter().map(|h| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(S_12))
                                        .py(px(S_6))
                                        .text_size(px(FS_13))
                                        .font_weight(FW_STRONG)
                                        .text_color(heading_fg)
                                        .child(build_styled_text(&h, palette))
                                })),
                        )
                        .children(rows.into_iter().map(|row| {
                            div()
                                .w_full()
                                .border_t_1()
                                .border_color(palette.line())
                                .flex()
                                .children(row.into_iter().map(|cell| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .px(px(S_12))
                                        .py(px(S_6))
                                        .text_size(px(FS_13))
                                        .line_height(px(20.0))
                                        .text_color(body_fg)
                                        .child(build_styled_text(&cell, palette))
                                }))
                        })),
                )
                .into_any_element(),
            MdBlock::Rule => div()
                .w_full()
                .pt(px(S_4))
                .pb(px(bottom_gap + S_4))
                .child(div().w_full().h(px(1.0)).bg(palette.line()))
                .into_any_element(),
            // 方案 A：安静无框脚注区（细分割线 + 低饱和色微标签 + 12px 柔灰自动换行正文）
            MdBlock::FooterNotes(rows) => div()
                .w_full()
                .min_w_0()
                .mt(px(if is_first { 0.0 } else { S_16 }))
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
                                .child(build_styled_text(&body, palette)),
                        )
                }))
                .into_any_element(),
        };

        container = container.child(elem);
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
    use super::*;
    use crate::theme::ArkeTheme;

    #[test]
    fn math_blocks_and_inline_formulas_are_parsed_without_markdown_mangling() {
        let blocks = parse_markdown_blocks(&[(
            false,
            "结果 $a * b + \\frac{1}{2}$ 如下：\n\n$$\n\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}\n$$"
                .to_owned(),
        )]);
        assert!(blocks
            .iter()
            .any(|block| matches!(block, MdBlock::Paragraph { text } if text.contains("a * b"))));
        assert!(blocks
            .iter()
            .any(|block| matches!(block, MdBlock::Math { tex } if tex.contains("\\frac"))));
        assert_eq!(
            latex_to_unicode("\\alpha + \\beta \\times \\frac{1}{2}"),
            "α + β × 1/2"
        );
    }

    #[test]
    fn inline_parser_handles_bold_code_italic_and_cjk_safely() {
        let (plain, runs) = parse_inline_spans("已读 `AGENTS.md` 与 **技术栈/边界**，*说明*。");
        assert_eq!(plain, "已读 AGENTS.md 与 技术栈/边界，说明。");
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

        // 加粗内部嵌套行内代码：剥离反引号且区间严格不重叠
        let (nested_plain, nested_runs) = parse_inline_spans("**Network (`arch.py`)**");
        assert_eq!(nested_plain, "Network (arch.py)");
        assert!(!nested_plain.contains('`'));
        assert_eq!(nested_runs.len(), 3);
        let mut np = 0;
        for run in &nested_runs {
            assert!(run.range.start >= np);
            assert!(nested_plain.is_char_boundary(run.range.start));
            assert!(nested_plain.is_char_boundary(run.range.end));
            np = run.range.end;
        }
        assert_eq!(nested_runs[0].kind, InlineKind::Bold);
        assert_eq!(nested_runs[1].kind, InlineKind::Code);
        assert_eq!(&nested_plain[nested_runs[1].range.clone()], "arch.py");
        assert_eq!(nested_runs[2].kind, InlineKind::Bold);
    }

    #[test]
    fn block_parser_groups_nested_lists_tables_code_and_footer_notes() {
        let sample = [
            "你好。已按 `AGENTS.md` 读完：",
            "",
            "- **技术栈**：Rust + GPUI",
            "  - UI 层单向依赖",
            "- **工作树**：9 个修改",
            "",
            "| 项目 | 状态 |",
            "| --- | --- |",
            "| clippy | PASS |",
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
        match &blocks[1] {
            MdBlock::List(items) => {
                assert_eq!(items.len(), 3);
                assert_eq!(items[0].depth, 0);
                assert_eq!(items[1].depth, 1);
                assert_eq!(items[2].depth, 0);
            }
            other => panic!("expected List, got {other:?}"),
        }
        match &blocks[2] {
            MdBlock::Table { headers, rows } => {
                assert_eq!(headers, &["项目", "状态"]);
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0], &["clippy", "PASS"]);
            }
            other => panic!("expected Table, got {other:?}"),
        }
        assert!(matches!(
            &blocks[3],
            MdBlock::CodeBlock { lang, code } if lang == "rust" && code == "fn main() {}"
        ));
        match &blocks[4] {
            MdBlock::FooterNotes(rows) => {
                assert_eq!(rows.len(), 3);
                assert_eq!(rows[0].0, "本次遵守");
                assert_eq!(rows[1].0, "证据");
                assert_eq!(rows[2].0, "待确认");
            }
            other => panic!("expected FooterNotes, got {other:?}"),
        }
    }

    #[test]
    fn zero_dependency_code_highlight_spans_are_valid_and_non_overlapping() {
        let palette = FmPalette::for_arke_theme(ArkeTheme::Dark);
        let code = "fn main() {
    let s = \"hi\"; // note
    let n = 42;
}";
        let spans = code_highlight_spans("rust", code, &palette);
        assert!(!spans.is_empty());
        for pair in spans.windows(2) {
            assert!(pair[0].0.end <= pair[1].0.start, "spans must not overlap");
        }
        for (range, _) in &spans {
            assert!(
                code.get(range.clone()).is_some(),
                "span must align to utf-8"
            );
        }
        let slices: Vec<&str> = spans
            .iter()
            .map(|(range, _)| &code[range.clone()])
            .collect();
        assert!(slices.contains(&"fn"));
        assert!(slices.contains(&"let"));
        assert!(slices
            .iter()
            .any(|s| s.starts_with('"') && s.ends_with('"')));
        assert!(slices.iter().any(|s| s.starts_with("//")));
        assert!(slices.contains(&"42"));
    }
}
