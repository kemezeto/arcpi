//! 交互式 ConPTY 终端画布渲染、键位编码、ANSI 调色板与行列计算。

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use arcpi_contract::{TerminalColor, TerminalScreenSnapshot};
use gpui::{
    canvas, div, prelude::*, px, rgb, AnyElement, Context, FontStyle, FontWeight, HighlightStyle,
    MouseButton, Rgba, SharedString, StyledText,
};

use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_11, R_FULL, S_6, S_8};

pub(crate) const CELL_W: f32 = 7.8;
pub(crate) const CELL_H: f32 = 19.0;
const PAD_X: f32 = 8.0;
const PAD_Y: f32 = 6.0;

/// 根据终端画布像素尺寸计算 PTY 行列数。
pub(crate) fn compute_terminal_grid_size(width_px: f32, height_px: f32) -> (u16, u16) {
    let cols = ((width_px - PAD_X * 2.0) / CELL_W)
        .floor()
        .clamp(20.0, 300.0) as u16;
    let rows = ((height_px - PAD_Y * 2.0) / CELL_H)
        .floor()
        .clamp(4.0, 120.0) as u16;
    (cols, rows)
}

/// 将 GPUI 按键事件编码为发送给 ConPTY 的 VT 字节序列。
pub(crate) fn encode_terminal_key(
    key: &str,
    key_char: Option<&str>,
    shift: bool,
    ctrl: bool,
    alt: bool,
) -> Option<Vec<u8>> {
    let mod_code = 1u8 + u8::from(shift) + if alt { 2 } else { 0 } + if ctrl { 4 } else { 0 };
    let arrow = |final_byte: u8| -> Vec<u8> {
        if mod_code > 1 {
            format!("\x1b[1;{mod_code}{}", final_byte as char).into_bytes()
        } else {
            vec![0x1B, b'[', final_byte]
        }
    };
    let tilde = |num: u8| -> Vec<u8> {
        if mod_code > 1 {
            format!("\x1b[{num};{mod_code}~").into_bytes()
        } else {
            format!("\x1b[{num}~").into_bytes()
        }
    };

    if ctrl && !alt {
        let lower = key.to_ascii_lowercase();
        if lower.len() == 1 {
            let b = lower.as_bytes()[0];
            if b.is_ascii_lowercase() {
                return Some(vec![b - b'a' + 1]);
            }
            match b {
                b'[' => return Some(vec![0x1B]),
                b'\\' => return Some(vec![0x1C]),
                b']' => return Some(vec![0x1D]),
                b'^' | b'6' => return Some(vec![0x1E]),
                b'_' | b'-' => return Some(vec![0x1F]),
                b' ' | b'2' => return Some(vec![0x00]),
                _ => {}
            }
        }
    }

    let special: Option<Vec<u8>> = match key {
        "enter" => Some(vec![b'\r']),
        "backspace" => Some(vec![if ctrl { 0x08 } else { 0x7F }]),
        "tab" => Some(if shift {
            b"\x1b[Z".to_vec()
        } else {
            vec![b'\t']
        }),
        "escape" => Some(vec![0x1B]),
        "up" => Some(arrow(b'A')),
        "down" => Some(arrow(b'B')),
        "right" => Some(arrow(b'C')),
        "left" => Some(arrow(b'D')),
        "home" => Some(arrow(b'H')),
        "end" => Some(arrow(b'F')),
        "insert" => Some(tilde(2)),
        "delete" => Some(tilde(3)),
        "pageup" => Some(tilde(5)),
        "pagedown" => Some(tilde(6)),
        "f1" => Some(b"\x1bOP".to_vec()),
        "f2" => Some(b"\x1bOQ".to_vec()),
        "f3" => Some(b"\x1bOR".to_vec()),
        "f4" => Some(b"\x1bOS".to_vec()),
        "f5" => Some(tilde(15)),
        "f6" => Some(tilde(17)),
        "f7" => Some(tilde(18)),
        "f8" => Some(tilde(19)),
        "f9" => Some(tilde(20)),
        "f10" => Some(tilde(21)),
        "f11" => Some(tilde(23)),
        "f12" => Some(tilde(24)),
        _ => None,
    };
    if let Some(bytes) = special {
        if alt && !matches!(key, "up" | "down" | "left" | "right" | "home" | "end") {
            let mut out = vec![0x1B];
            out.extend_from_slice(&bytes);
            return Some(out);
        }
        return Some(bytes);
    }

    if let Some(kc) = key_char {
        if !kc.is_empty() && !ctrl {
            if alt {
                let mut out = vec![0x1B];
                out.extend_from_slice(kc.as_bytes());
                return Some(out);
            }
            return Some(kc.as_bytes().to_vec());
        }
    }
    if key == "space" && !ctrl {
        return Some(if alt { vec![0x1B, b' '] } else { vec![b' '] });
    }
    None
}

/// 将终端颜色契约映射为 GPUI `Rgba`。
pub(crate) fn resolve_terminal_color(
    color: TerminalColor,
    is_fg: bool,
    palette: &FmPalette,
) -> Rgba {
    match color {
        TerminalColor::Default => {
            if is_fg {
                palette.text()
            } else {
                palette.surface()
            }
        }
        TerminalColor::Rgb(r, g, b) => {
            let hex = ((r as u32) << 16) | ((g as u32) << 8) | (b as u32);
            rgb(hex)
        }
        TerminalColor::Indexed(idx) => {
            const ANSI16_DARK: [u32; 16] = [
                0x282a36, 0xff5555, 0x50fa7b, 0xf1fa8c, 0x6272a4, 0xff79c6, 0x8be9fd, 0xd8dee9,
                0x6272a4, 0xff6e6e, 0x69ff94, 0xffffa5, 0xd6acff, 0xff92df, 0xa4ffff, 0xffffff,
            ];
            const ANSI16_LIGHT: [u32; 16] = [
                0x1f2328, 0xcf222e, 0x116329, 0x9a6700, 0x0969da, 0x8250df, 0x1b7c83, 0x57606a,
                0x6e7781, 0xa40e26, 0x1a7f37, 0xbf8700, 0x218bff, 0xa475f9, 0x3192aa, 0x24292f,
            ];
            if idx < 16 {
                let table = if palette.is_dark {
                    ANSI16_DARK
                } else {
                    ANSI16_LIGHT
                };
                return rgb(table[idx as usize]);
            }
            if idx < 232 {
                let v = idx - 16;
                let r = v / 36;
                let g = (v % 36) / 6;
                let b = v % 6;
                let to_u8 = |c: u8| if c == 0 { 0 } else { 55 + c * 40 };
                let hex = ((to_u8(r) as u32) << 16) | ((to_u8(g) as u32) << 8) | (to_u8(b) as u32);
                return rgb(hex);
            }
            let gray = 8 + (idx - 232) * 10;
            let hex = ((gray as u32) << 16) | ((gray as u32) << 8) | (gray as u32);
            rgb(hex)
        }
    }
}

/// 将屏幕快照提取为纯文本（供复制与搜索使用）。
pub(crate) fn snapshot_plain_text(snap: &TerminalScreenSnapshot) -> String {
    let mut out = String::new();
    for (idx, row) in snap.lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        for run in &row.runs {
            out.push_str(&run.text);
        }
    }
    out
}

/// 渲染交互式 ConPTY 终端画布（直接键入、彩色 Run、光标、滚轮回滚与尺寸探测）。
pub(crate) fn render_pty_terminal_canvas(
    tab_id: u64,
    snap: &TerminalScreenSnapshot,
    focused: bool,
    viewport_probe: Rc<Cell<(f32, f32)>>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let mut row_elements: Vec<AnyElement> = Vec::with_capacity(snap.lines.len());
    for row in &snap.lines {
        let mut text = String::new();
        let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
        for run in &row.runs {
            let start = text.len();
            text.push_str(&run.text);
            let end = text.len();
            if end == start {
                continue;
            }
            let st = &run.style;
            let (fg_raw, bg_raw) = if st.inverse {
                (st.bg, st.fg)
            } else {
                (st.fg, st.bg)
            };
            let has_fg = fg_raw != TerminalColor::Default || st.inverse;
            let has_bg = bg_raw != TerminalColor::Default || st.inverse;
            if !has_fg && !has_bg && !st.bold && !st.dim && !st.italic && !st.underline {
                continue;
            }
            let mut hs = HighlightStyle::default();
            if has_fg {
                let mut fg = resolve_terminal_color(fg_raw, !st.inverse, palette);
                if st.dim {
                    fg = fg.alpha(0.65);
                }
                hs.color = Some(fg.into());
            }
            if has_bg {
                hs.background_color =
                    Some(resolve_terminal_color(bg_raw, st.inverse, palette).into());
            }
            if st.bold {
                hs.font_weight = Some(FontWeight::BOLD);
            }
            if st.italic {
                hs.font_style = Some(FontStyle::Italic);
            }
            if st.underline {
                hs.underline = Some(gpui::UnderlineStyle {
                    thickness: px(1.0),
                    ..Default::default()
                });
            }
            highlights.push((start..end, hs));
        }
        let line_el: AnyElement = if text.is_empty() {
            div().h(px(CELL_H)).w_full().into_any_element()
        } else if highlights.is_empty() {
            div()
                .h(px(CELL_H))
                .w_full()
                .whitespace_nowrap()
                .text_color(palette.text())
                .child(text)
                .into_any_element()
        } else {
            div()
                .h(px(CELL_H))
                .w_full()
                .whitespace_nowrap()
                .text_color(palette.text())
                .child(StyledText::new(text).with_highlights(highlights))
                .into_any_element()
        };
        row_elements.push(line_el);
    }

    let cursor_visible = snap.cursor_visible && focused;
    let cursor_left = PAD_X + snap.cursor_col as f32 * CELL_W;
    let cursor_top = PAD_Y + snap.cursor_row as f32 * CELL_H;
    let scroll_offset = snap.scroll_offset;

    div()
        .id(SharedString::from(format!("rp-pty-canvas-{tab_id}")))
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .overflow_hidden()
        .bg(palette.surface())
        .border_1()
        .border_color(if focused {
            palette.signal_line()
        } else {
            palette.clear().into()
        })
        .px(px(PAD_X))
        .py(px(PAD_Y))
        .mono_font()
        .text_size(px(13.0))
        .line_height(px(CELL_H))
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.fm.right_terminal_focused = true;
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.new_chat.project_search_focused = false;
                this.fm.overlay = None;
                this.text_menu = None;
                if let Some(tab) = this
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_search_focused = false;
                    tab.list_focused = false;
                }
                this.ensure_right_terminal_started(tab_id, cx);
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.fm.right_terminal_focused = true;
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    this.paste_into_right_terminal(&text, cx);
                }
                cx.notify();
            }),
        )
        .on_scroll(cx.listener(move |this, ev: &gpui::ScrollEvent, _, cx| {
            cx.stop_propagation();
            let dy = f32::from(ev.delta.pixel_delta(px(CELL_H)).y);
            let lines = (dy / CELL_H).round() as isize;
            if lines != 0 {
                this.scroll_right_terminal(tab_id, lines, cx);
            }
        }))
        .child(
            canvas(
                move |bounds, _w, _cx| {
                    viewport_probe
                        .set((f32::from(bounds.size.width), f32::from(bounds.size.height)));
                },
                |_bounds, (), _w, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(
            div()
                .w_full()
                .h_full()
                .flex()
                .flex_col()
                .children(row_elements),
        )
        .when(cursor_visible, |el| {
            el.child(
                div()
                    .absolute()
                    .left(px(cursor_left))
                    .top(px(cursor_top))
                    .w(px(CELL_W))
                    .h(px(CELL_H))
                    .bg(palette.signal().alpha(0.42)),
            )
        })
        .when(scroll_offset > 0, |el| {
            el.child(
                div()
                    .id(SharedString::from(format!("rp-pty-bottom-{tab_id}")))
                    .absolute()
                    .right(px(S_8))
                    .bottom(px(S_8))
                    .h(px(24.0))
                    .px(px(S_8))
                    .rounded(px(R_FULL))
                    .bg(palette.overlay())
                    .border_1()
                    .border_color(palette.line())
                    .shadow(palette.elev_float())
                    .flex()
                    .items_center()
                    .gap(px(S_6))
                    .text_size(px(FS_11))
                    .text_color(palette.text())
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash_strong()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.scroll_right_terminal(tab_id, -(scroll_offset as isize), cx);
                    }))
                    .child(format!("回到底部（↑{scroll_offset}）")),
            )
        })
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compute_terminal_grid_size_clamps_bounds() {
        assert_eq!(compute_terminal_grid_size(10.0, 10.0), (20, 4));
        let (cols, rows) = compute_terminal_grid_size(800.0, 400.0);
        assert!((80..=120).contains(&cols));
        assert!((18..=24).contains(&rows));
    }

    #[test]
    fn encode_terminal_key_handles_special_and_ctrl_keys() {
        assert_eq!(
            encode_terminal_key("enter", None, false, false, false),
            Some(vec![b'\r'])
        );
        assert_eq!(
            encode_terminal_key("c", None, false, true, false),
            Some(vec![0x03])
        );
        assert_eq!(
            encode_terminal_key("up", None, false, false, false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            encode_terminal_key("tab", None, true, false, false),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            encode_terminal_key("a", Some("中"), false, false, false),
            Some("中".as_bytes().to_vec())
        );
    }

    #[test]
    fn resolve_terminal_color_handles_rgb_and_256() {
        let palette = FmPalette::for_arke_theme(crate::theme::ArkeTheme::Dark);
        assert_eq!(
            resolve_terminal_color(TerminalColor::Rgb(0x12, 0x34, 0x56), true, &palette),
            rgb(0x123456)
        );
        assert_eq!(
            resolve_terminal_color(TerminalColor::Indexed(232), true, &palette),
            rgb(0x080808)
        );
    }
}
