//! 零依赖的轻量 LaTeX 公式布局渲染：结构解析（分式/根号/上下标/重音）并输出 GPUI 元素。
//! 参考 Kettu/KaTeX 的分式、根号与上下标展示方式，同时提供行内公式的 Unicode 文本扁平化。

use gpui::{div, prelude::*, px, AnyElement, SharedString};

use crate::theme::FmPalette;

#[derive(Debug, Clone)]
enum MathNode {
    Row(Vec<MathNode>),
    Text(String),
    Space(f32),
    Frac {
        num: Box<MathNode>,
        den: Box<MathNode>,
    },
    Sqrt(Box<MathNode>),
    Overline(Box<MathNode>),
    Script {
        base: Box<MathNode>,
        sup: Option<Box<MathNode>>,
        sub: Option<Box<MathNode>>,
    },
}

struct Parser {
    chars: Vec<char>,
    pos: usize,
}

impl Parser {
    fn new(input: &str) -> Self {
        Self {
            chars: input.chars().collect(),
            pos: 0,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn skip_whitespace(&mut self) {
        while self.peek().is_some_and(char::is_whitespace) {
            self.pos += 1;
        }
    }

    fn parse(mut self) -> MathNode {
        self.parse_sequence(None)
    }

    fn parse_sequence(&mut self, stop: Option<char>) -> MathNode {
        let mut row: Vec<MathNode> = Vec::new();
        while let Some(ch) = self.peek() {
            if Some(ch) == stop {
                self.pos += 1;
                break;
            }
            match ch {
                '\\' => self.parse_command(&mut row),
                '{' => {
                    self.pos += 1;
                    let inner = self.parse_sequence(Some('}'));
                    row.push(inner);
                }
                '}' => {
                    self.pos += 1;
                }
                '^' => {
                    self.pos += 1;
                    let script = self.parse_atom();
                    attach_script(&mut row, true, script);
                }
                '_' => {
                    self.pos += 1;
                    let script = self.parse_atom();
                    attach_script(&mut row, false, script);
                }
                '&' => {
                    self.pos += 1;
                }
                c if c.is_whitespace() => {
                    self.pos += 1;
                }
                _ => {
                    let mut text = String::new();
                    while let Some(c) = self.peek() {
                        if c.is_whitespace() || matches!(c, '\\' | '{' | '}' | '^' | '_' | '&') {
                            break;
                        }
                        text.push(c);
                        self.pos += 1;
                    }
                    if !text.is_empty() {
                        row.push(MathNode::Text(text));
                    }
                }
            }
        }
        MathNode::Row(row)
    }

    fn parse_atom(&mut self) -> MathNode {
        self.skip_whitespace();
        let Some(ch) = self.peek() else {
            return MathNode::Row(Vec::new());
        };
        match ch {
            '{' => {
                self.pos += 1;
                self.parse_sequence(Some('}'))
            }
            '\\' => {
                let mut row = Vec::new();
                self.parse_command(&mut row);
                if row.len() == 1 {
                    row.pop().unwrap_or_else(|| MathNode::Row(Vec::new()))
                } else {
                    MathNode::Row(row)
                }
            }
            _ => {
                self.pos += 1;
                MathNode::Text(ch.to_string())
            }
        }
    }

    fn parse_group_text(&mut self) -> String {
        self.skip_whitespace();
        if self.peek() != Some('{') {
            return match self.parse_atom() {
                MathNode::Text(text) => text,
                _ => String::new(),
            };
        }
        self.pos += 1;
        let mut depth = 1i32;
        let mut out = String::new();
        while let Some(ch) = self.peek() {
            self.pos += 1;
            match ch {
                '{' => {
                    depth += 1;
                    out.push(ch);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                    out.push(ch);
                }
                _ => out.push(ch),
            }
        }
        out
    }

    fn parse_command(&mut self, row: &mut Vec<MathNode>) {
        self.pos += 1; // skip '\'
        let Some(ch) = self.peek() else {
            row.push(MathNode::Text("\\".to_owned()));
            return;
        };
        if !ch.is_ascii_alphabetic() {
            self.pos += 1;
            match ch {
                ',' | ';' | ':' | '!' | ' ' => row.push(MathNode::Space(0.22)),
                '\\' => row.push(MathNode::Space(0.45)),
                '{' | '}' | '%' | '$' | '#' | '&' | '_' => row.push(MathNode::Text(ch.to_string())),
                _ => row.push(MathNode::Text(ch.to_string())),
            }
            return;
        }
        let mut cmd = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_alphabetic() {
                cmd.push(c);
                self.pos += 1;
            } else {
                break;
            }
        }
        match cmd.as_str() {
            "frac" => {
                let num = self.parse_atom();
                let den = self.parse_atom();
                row.push(MathNode::Frac {
                    num: Box::new(num),
                    den: Box::new(den),
                });
            }
            "sqrt" => {
                self.skip_whitespace();
                if self.peek() == Some('[') {
                    while let Some(c) = self.peek() {
                        self.pos += 1;
                        if c == ']' {
                            break;
                        }
                    }
                }
                let inner = self.parse_atom();
                row.push(MathNode::Sqrt(Box::new(inner)));
            }
            "text" | "mathrm" | "mathbf" | "mathit" | "operatorname" | "mathcal" | "mathbb"
            | "mathsf" | "mathtt" => {
                let content = self.parse_group_text();
                row.push(MathNode::Text(content));
            }
            "overline" | "bar" => {
                let inner = self.parse_atom();
                row.push(MathNode::Overline(Box::new(inner)));
            }
            "left" | "right" | "big" | "Big" | "bigg" | "Bigg" | "displaystyle" | "textstyle" => {}
            _ => {
                let symbol = symbol_for_command(&cmd);
                row.push(MathNode::Text(symbol));
            }
        }
    }
}

fn symbol_for_command(cmd: &str) -> String {
    let mapped = match cmd {
        "times" => Some("×"),
        "cdot" => Some("·"),
        "div" => Some("÷"),
        "pm" => Some("±"),
        "mp" => Some("∓"),
        "le" | "leq" => Some("≤"),
        "ge" | "geq" => Some("≥"),
        "lt" => Some("<"),
        "gt" => Some(">"),
        "neq" | "ne" => Some("≠"),
        "approx" => Some("≈"),
        "equiv" => Some("≡"),
        "sim" => Some("∼"),
        "propto" => Some("∝"),
        "infty" => Some("∞"),
        "sum" => Some("∑"),
        "prod" => Some("∏"),
        "int" => Some("∫"),
        "iint" => Some("∬"),
        "oint" => Some("∮"),
        "partial" => Some("∂"),
        "nabla" => Some("∇"),
        "to" | "rightarrow" => Some("→"),
        "leftarrow" => Some("←"),
        "leftrightarrow" => Some("↔"),
        "Rightarrow" => Some("⇒"),
        "Leftarrow" => Some("⇐"),
        "Leftrightarrow" => Some("⇔"),
        "uparrow" => Some("↑"),
        "downarrow" => Some("↓"),
        "in" => Some("∈"),
        "notin" => Some("∉"),
        "ni" => Some("∋"),
        "subset" => Some("⊂"),
        "subseteq" => Some("⊆"),
        "supset" => Some("⊃"),
        "supseteq" => Some("⊇"),
        "cup" => Some("∪"),
        "cap" => Some("∩"),
        "emptyset" | "varnothing" => Some("∅"),
        "forall" => Some("∀"),
        "exists" => Some("∃"),
        "neg" | "lnot" => Some("¬"),
        "land" | "wedge" => Some("∧"),
        "lor" | "vee" => Some("∨"),
        "oplus" => Some("⊕"),
        "otimes" => Some("⊗"),
        "perp" => Some("⊥"),
        "parallel" => Some("∥"),
        "angle" => Some("∠"),
        "degree" => Some("°"),
        "ldots" | "dots" | "cdots" => Some("…"),
        "vdots" => Some("⋮"),
        "ddots" => Some("⋱"),
        "alpha" => Some("α"),
        "beta" => Some("β"),
        "gamma" => Some("γ"),
        "delta" => Some("δ"),
        "epsilon" | "varepsilon" => Some("ε"),
        "zeta" => Some("ζ"),
        "eta" => Some("η"),
        "theta" | "vartheta" => Some("θ"),
        "iota" => Some("ι"),
        "kappa" => Some("κ"),
        "lambda" => Some("λ"),
        "mu" => Some("μ"),
        "nu" => Some("ν"),
        "xi" => Some("ξ"),
        "pi" | "varpi" => Some("π"),
        "rho" | "varrho" => Some("ρ"),
        "sigma" | "varsigma" => Some("σ"),
        "tau" => Some("τ"),
        "upsilon" => Some("υ"),
        "phi" | "varphi" => Some("φ"),
        "chi" => Some("χ"),
        "psi" => Some("ψ"),
        "omega" => Some("ω"),
        "Gamma" => Some("Γ"),
        "Delta" => Some("Δ"),
        "Theta" => Some("Θ"),
        "Lambda" => Some("Λ"),
        "Xi" => Some("Ξ"),
        "Pi" => Some("Π"),
        "Sigma" => Some("Σ"),
        "Phi" => Some("Φ"),
        "Psi" => Some("Ψ"),
        "Omega" => Some("Ω"),
        "sin" => Some("sin"),
        "cos" => Some("cos"),
        "tan" => Some("tan"),
        "log" => Some("log"),
        "ln" => Some("ln"),
        "exp" => Some("exp"),
        "lim" => Some("lim"),
        "max" => Some("max"),
        "min" => Some("min"),
        "det" => Some("det"),
        _ => None,
    };
    mapped.map(str::to_owned).unwrap_or_else(|| cmd.to_owned())
}

fn attach_script(row: &mut Vec<MathNode>, is_sup: bool, script: MathNode) {
    if let Some(last) = row.pop() {
        match last {
            MathNode::Script { base, sup, sub } => {
                let (sup, sub) = if is_sup {
                    (Some(Box::new(script)), sub)
                } else {
                    (sup, Some(Box::new(script)))
                };
                row.push(MathNode::Script { base, sup, sub });
            }
            base => {
                let (sup, sub) = if is_sup {
                    (Some(Box::new(script)), None)
                } else {
                    (None, Some(Box::new(script)))
                };
                row.push(MathNode::Script {
                    base: Box::new(base),
                    sup,
                    sub,
                });
            }
        }
    } else {
        let (sup, sub) = if is_sup {
            (Some(Box::new(script)), None)
        } else {
            (None, Some(Box::new(script)))
        };
        row.push(MathNode::Script {
            base: Box::new(MathNode::Row(Vec::new())),
            sup,
            sub,
        });
    }
}

fn render_node(node: &MathNode, size: f32, palette: &FmPalette) -> AnyElement {
    match node {
        MathNode::Row(items) => div()
            .flex()
            .items_center()
            .gap(px((size * 0.12).max(0.8)))
            .children(items.iter().map(|item| render_node(item, size, palette)))
            .into_any_element(),
        MathNode::Text(text) => div()
            .text_size(px(size))
            .line_height(px(size * 1.35))
            .text_color(palette.text())
            .child(SharedString::from(text.clone()))
            .into_any_element(),
        MathNode::Space(width) => div().w(px(size * width)).flex_none().into_any_element(),
        MathNode::Frac { num, den } => div()
            .flex()
            .flex_col()
            .items_center()
            .mx(px(size * 0.08))
            .child(render_node(num, size * 0.84, palette))
            .child(
                div()
                    .w_full()
                    .min_w(px(size * 0.8))
                    .h(px((size * 0.075).max(1.0)))
                    .my(px(1.0))
                    .bg(palette.text())
                    .flex_none(),
            )
            .child(render_node(den, size * 0.84, palette))
            .into_any_element(),
        MathNode::Sqrt(inner) => div()
            .flex()
            .items_start()
            .gap(px(1.0))
            .child(
                div()
                    .text_size(px(size * 1.04))
                    .line_height(px(size * 1.2))
                    .text_color(palette.text())
                    .child("√"),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(palette.text())
                    .pt(px(1.0))
                    .pl(px(2.0))
                    .child(render_node(inner, size * 0.95, palette)),
            )
            .into_any_element(),
        MathNode::Overline(inner) => div()
            .border_t_1()
            .border_color(palette.text())
            .pt(px(1.0))
            .child(render_node(inner, size, palette))
            .into_any_element(),
        MathNode::Script { base, sup, sub } => {
            let script_size = size * 0.68;
            let script_line = (script_size * 1.25).max(script_size);
            let row = div()
                .flex()
                .items_start()
                .child(render_node(base, size, palette));
            let mut scripts = div().flex().flex_col().flex_none();
            if let Some(sup) = sup {
                scripts = scripts.child(div().mt(px(-size * 0.38)).child(render_node(
                    sup,
                    script_size,
                    palette,
                )));
            }
            if let Some(sub) = sub {
                scripts = scripts.child(
                    div()
                        .mt(px(if sup.is_some() {
                            -size * 0.18
                        } else {
                            size * 0.42
                        }))
                        .child(render_node(sub, script_size, palette)),
                );
            }
            let _ = script_line;
            row.child(scripts).into_any_element()
        }
    }
}

/// 渲染独立公式块（分式、根号、上下标等以近似排版结构呈现）。
pub fn render_math_block(tex: &str, palette: &FmPalette) -> AnyElement {
    let node = Parser::new(tex).parse();
    div()
        .flex()
        .items_center()
        .justify_center()
        .child(render_node(&node, 16.0, palette))
        .into_any_element()
}

fn is_operator(ch: char) -> bool {
    matches!(
        ch,
        '+' | '-'
            | '='
            | '×'
            | '·'
            | '÷'
            | '±'
            | '≤'
            | '≥'
            | '≠'
            | '≈'
            | '→'
            | '←'
            | '↔'
            | '∈'
            | '∉'
            | '⊂'
            | '⊆'
            | '∪'
            | '∩'
            | '≃'
    )
}

fn flatten_row(parts: Vec<String>) -> String {
    let mut out = String::new();
    for part in parts {
        if part.is_empty() {
            continue;
        }
        let first = part.chars().next().unwrap_or(' ');
        if !out.is_empty() {
            let prev = out.chars().last().unwrap_or(' ');
            let needs_space = (is_operator(first) && !prev.is_whitespace())
                || (is_operator(prev) && !first.is_whitespace());
            if needs_space {
                out.push(' ');
            }
        }
        out.push_str(&part);
    }
    out
}

fn script_char(ch: char, superscript: bool) -> Option<char> {
    if superscript {
        Some(match ch {
            '0' => '⁰',
            '1' => '¹',
            '2' => '²',
            '3' => '³',
            '4' => '⁴',
            '5' => '⁵',
            '6' => '⁶',
            '7' => '⁷',
            '8' => '⁸',
            '9' => '⁹',
            '+' => '⁺',
            '-' => '⁻',
            '=' => '⁼',
            '(' => '⁽',
            ')' => '⁾',
            'a' => 'ᵃ',
            'b' => 'ᵇ',
            'c' => 'ᶜ',
            'd' => 'ᵈ',
            'e' => 'ᵉ',
            'f' => 'ᶠ',
            'g' => 'ᵍ',
            'h' => 'ʰ',
            'i' => 'ⁱ',
            'j' => 'ʲ',
            'k' => 'ᵏ',
            'l' => 'ˡ',
            'm' => 'ᵐ',
            'n' => 'ⁿ',
            'o' => 'ᵒ',
            'p' => 'ᵖ',
            'r' => 'ʳ',
            's' => 'ˢ',
            't' => 'ᵗ',
            'u' => 'ᵘ',
            'v' => 'ᵛ',
            'w' => 'ʷ',
            'x' => 'ˣ',
            'y' => 'ʸ',
            'z' => 'ᶻ',
            ' ' => ' ',
            _ => return None,
        })
    } else {
        Some(match ch {
            '0' => '₀',
            '1' => '₁',
            '2' => '₂',
            '3' => '₃',
            '4' => '₄',
            '5' => '₅',
            '6' => '₆',
            '7' => '₇',
            '8' => '₈',
            '9' => '₉',
            '+' => '₊',
            '-' => '₋',
            '=' => '₌',
            '(' => '₍',
            ')' => '₎',
            'a' => 'ₐ',
            'e' => 'ₑ',
            'h' => 'ₕ',
            'i' => 'ᵢ',
            'j' => 'ⱼ',
            'k' => 'ₖ',
            'l' => 'ₗ',
            'm' => 'ₘ',
            'n' => 'ₙ',
            'o' => 'ₒ',
            'p' => 'ₚ',
            'r' => 'ᵣ',
            's' => 'ₛ',
            't' => 'ₜ',
            'u' => 'ᵤ',
            'v' => 'ᵥ',
            'x' => 'ₓ',
            ' ' => ' ',
            _ => return None,
        })
    }
}

fn flatten_script(text: &str, superscript: bool) -> String {
    let mapped: Option<String> = text
        .chars()
        .map(|ch| script_char(ch, superscript))
        .collect();
    match mapped {
        Some(text) => text,
        None => {
            if superscript {
                format!("^({text})")
            } else {
                format!("_({text})")
            }
        }
    }
}

fn flatten_node(node: &MathNode) -> String {
    match node {
        MathNode::Row(items) => flatten_row(items.iter().map(flatten_node).collect()),
        MathNode::Text(text) => text.clone(),
        MathNode::Space(_) => " ".to_owned(),
        MathNode::Frac { num, den } => {
            let num = flatten_node(num);
            let den = flatten_node(den);
            format!("{num}/{den}")
        }
        MathNode::Sqrt(inner) => {
            let inner = flatten_node(inner);
            if inner.chars().count() <= 1 {
                format!("√{inner}")
            } else {
                format!("√({inner})")
            }
        }
        MathNode::Overline(inner) => format!("{}‾", flatten_node(inner)),
        MathNode::Script { base, sup, sub } => {
            let mut out = flatten_node(base);
            if let Some(sub) = sub {
                out.push_str(&flatten_script(&flatten_node(sub), false));
            }
            if let Some(sup) = sup {
                out.push_str(&flatten_script(&flatten_node(sup), true));
            }
            out
        }
    }
}

/// 将 LaTeX 公式转换为适合行内显示的 Unicode 文本（分式/根号/上下标/常见符号）。
pub fn math_inline_text(tex: &str) -> String {
    flatten_node(&Parser::new(tex).parse())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_math_flattens_fraction_scripts_and_symbols() {
        assert_eq!(
            math_inline_text("\\alpha + \\beta \\times \\frac{1}{2}"),
            "α + β × 1/2"
        );
        assert_eq!(math_inline_text("\\sum_{i=1}^{n} i"), "∑ᵢ₌₁ⁿi");
        assert_eq!(math_inline_text("x^2 + y_{i}"), "x² + yᵢ");
        assert_eq!(math_inline_text("\\sqrt{x}"), "√x");
    }
}
