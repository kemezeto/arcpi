//! 纯 Rust VT500 / ECMA-48 转义序列状态机与流式 UTF-8 解码器（零外部依赖）。

const MAX_PARAMS: usize = 16;
const MAX_INTERMEDIATES: usize = 4;
const MAX_OSC_BYTES: usize = 4096;

/// VT 状态机回调接口。
pub(crate) trait VtHandler {
    fn print(&mut self, ch: char);
    fn execute(&mut self, byte: u8);
    fn csi_dispatch(&mut self, params: &[u16], intermediates: &[u8], ignore: bool, action: u8);
    fn esc_dispatch(&mut self, intermediates: &[u8], action: u8);
    fn osc_dispatch(&mut self, params: &[&[u8]]);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Ground,
    Escape,
    EscapeIntermediate,
    CsiEntry,
    CsiParam,
    CsiIntermediate,
    CsiIgnore,
    OscString,
    OscEscape,
    DcsPassthrough,
    DcsEscape,
}

/// 增量 VT500 解析器（支持跨 chunk 的 UTF-8 多字节字符与转义序列）。
pub(crate) struct VtParser {
    state: State,
    params: [u16; MAX_PARAMS],
    param_count: usize,
    current_param: u32,
    has_current_param: bool,
    intermediates: [u8; MAX_INTERMEDIATES],
    intermediate_count: usize,
    ignore: bool,
    osc_buf: Vec<u8>,
    utf8_buf: [u8; 4],
    utf8_len: usize,
    utf8_expected: usize,
}

impl Default for VtParser {
    fn default() -> Self {
        Self::new()
    }
}

impl VtParser {
    pub(crate) fn new() -> Self {
        Self {
            state: State::Ground,
            params: [0; MAX_PARAMS],
            param_count: 0,
            current_param: 0,
            has_current_param: false,
            intermediates: [0; MAX_INTERMEDIATES],
            intermediate_count: 0,
            ignore: false,
            osc_buf: Vec::new(),
            utf8_buf: [0; 4],
            utf8_len: 0,
            utf8_expected: 0,
        }
    }

    pub(crate) fn advance<H: VtHandler>(&mut self, handler: &mut H, bytes: &[u8]) {
        for &byte in bytes {
            self.step(handler, byte);
        }
    }

    fn reset_params(&mut self) {
        self.params = [0; MAX_PARAMS];
        self.param_count = 0;
        self.current_param = 0;
        self.has_current_param = false;
        self.intermediates = [0; MAX_INTERMEDIATES];
        self.intermediate_count = 0;
        self.ignore = false;
    }

    fn push_param(&mut self) {
        if self.param_count < MAX_PARAMS {
            let val = if self.has_current_param {
                self.current_param.min(u16::MAX as u32) as u16
            } else {
                0
            };
            self.params[self.param_count] = val;
            self.param_count += 1;
        } else {
            self.ignore = true;
        }
        self.current_param = 0;
        self.has_current_param = false;
    }

    fn push_intermediate(&mut self, byte: u8) {
        if self.intermediate_count < MAX_INTERMEDIATES {
            self.intermediates[self.intermediate_count] = byte;
            self.intermediate_count += 1;
        } else {
            self.ignore = true;
        }
    }

    fn finish_osc<H: VtHandler>(&mut self, handler: &mut H) {
        let raw = std::mem::take(&mut self.osc_buf);
        let mut parts: Vec<&[u8]> = Vec::new();
        let mut start = 0usize;
        for (idx, &b) in raw.iter().enumerate() {
            if b == b';' {
                parts.push(&raw[start..idx]);
                start = idx + 1;
            }
        }
        if !raw.is_empty() || !parts.is_empty() {
            parts.push(&raw[start..]);
        }
        if !parts.is_empty() {
            handler.osc_dispatch(&parts);
        }
    }

    fn feed_utf8<H: VtHandler>(&mut self, handler: &mut H, byte: u8) {
        if self.utf8_expected == 0 {
            if byte < 0x80 {
                handler.print(byte as char);
                return;
            }
            let expected = if (byte & 0xE0) == 0xC0 {
                2
            } else if (byte & 0xF0) == 0xE0 {
                3
            } else if (byte & 0xF8) == 0xF0 {
                4
            } else {
                handler.print('\u{FFFD}');
                return;
            };
            self.utf8_buf[0] = byte;
            self.utf8_len = 1;
            self.utf8_expected = expected;
            return;
        }

        if (byte & 0xC0) != 0x80 {
            self.utf8_len = 0;
            self.utf8_expected = 0;
            handler.print('\u{FFFD}');
            self.feed_utf8(handler, byte);
            return;
        }

        self.utf8_buf[self.utf8_len] = byte;
        self.utf8_len += 1;
        if self.utf8_len == self.utf8_expected {
            let slice = &self.utf8_buf[..self.utf8_len];
            self.utf8_len = 0;
            self.utf8_expected = 0;
            match std::str::from_utf8(slice) {
                Ok(text) => {
                    for ch in text.chars() {
                        handler.print(ch);
                    }
                }
                Err(_) => handler.print('\u{FFFD}'),
            }
        }
    }

    fn step<H: VtHandler>(&mut self, handler: &mut H, byte: u8) {
        // CAN / SUB 立即取消当前转义序列并返回 Ground。
        if matches!(byte, 0x18 | 0x1A) && self.state != State::Ground {
            self.state = State::Ground;
            self.utf8_len = 0;
            self.utf8_expected = 0;
            handler.execute(byte);
            return;
        }
        // ESC 在大多数状态下都会立即开启新转义序列。
        if byte == 0x1B {
            match self.state {
                State::OscString => {
                    self.state = State::OscEscape;
                    return;
                }
                State::DcsPassthrough => {
                    self.state = State::DcsEscape;
                    return;
                }
                _ => {
                    self.utf8_len = 0;
                    self.utf8_expected = 0;
                    self.reset_params();
                    self.state = State::Escape;
                    return;
                }
            }
        }

        match self.state {
            State::Ground => {
                if self.utf8_expected > 0 && byte >= 0x80 {
                    self.feed_utf8(handler, byte);
                } else if byte < 0x20 || byte == 0x7F {
                    self.utf8_len = 0;
                    self.utf8_expected = 0;
                    handler.execute(byte);
                } else {
                    self.feed_utf8(handler, byte);
                }
            }
            State::Escape => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                0x20..=0x2F => {
                    self.push_intermediate(byte);
                    self.state = State::EscapeIntermediate;
                }
                b'[' => {
                    self.reset_params();
                    self.state = State::CsiEntry;
                }
                b']' => {
                    self.osc_buf.clear();
                    self.state = State::OscString;
                }
                b'P' | b'_' | b'^' | b'X' => {
                    self.state = State::DcsPassthrough;
                }
                0x30..=0x7E => {
                    handler.esc_dispatch(&self.intermediates[..self.intermediate_count], byte);
                    self.state = State::Ground;
                }
                _ => self.state = State::Ground,
            },
            State::EscapeIntermediate => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                0x20..=0x2F => self.push_intermediate(byte),
                0x30..=0x7E => {
                    handler.esc_dispatch(&self.intermediates[..self.intermediate_count], byte);
                    self.state = State::Ground;
                }
                _ => self.state = State::Ground,
            },
            State::CsiEntry => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                0x20..=0x2F => {
                    self.push_intermediate(byte);
                    self.state = State::CsiIntermediate;
                }
                b'0'..=b'9' => {
                    self.has_current_param = true;
                    self.current_param = (byte - b'0') as u32;
                    self.state = State::CsiParam;
                }
                b';' | b':' => {
                    self.push_param();
                    self.state = State::CsiParam;
                }
                0x3C..=0x3F => {
                    self.push_intermediate(byte);
                    self.state = State::CsiParam;
                }
                0x40..=0x7E => {
                    handler.csi_dispatch(
                        &self.params[..self.param_count],
                        &self.intermediates[..self.intermediate_count],
                        self.ignore,
                        byte,
                    );
                    self.state = State::Ground;
                }
                _ => self.state = State::CsiIgnore,
            },
            State::CsiParam => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                b'0'..=b'9' => {
                    self.has_current_param = true;
                    self.current_param = self
                        .current_param
                        .saturating_mul(10)
                        .saturating_add((byte - b'0') as u32)
                        .min(u16::MAX as u32);
                }
                b';' | b':' => self.push_param(),
                0x20..=0x2F => {
                    self.push_intermediate(byte);
                    self.state = State::CsiIntermediate;
                }
                0x3C..=0x3F => self.state = State::CsiIgnore,
                0x40..=0x7E => {
                    if self.has_current_param || self.param_count > 0 {
                        self.push_param();
                    }
                    handler.csi_dispatch(
                        &self.params[..self.param_count],
                        &self.intermediates[..self.intermediate_count],
                        self.ignore,
                        byte,
                    );
                    self.state = State::Ground;
                }
                _ => self.state = State::CsiIgnore,
            },
            State::CsiIntermediate => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                0x20..=0x2F => self.push_intermediate(byte),
                0x30..=0x3F => self.state = State::CsiIgnore,
                0x40..=0x7E => {
                    if self.has_current_param || self.param_count > 0 {
                        self.push_param();
                    }
                    handler.csi_dispatch(
                        &self.params[..self.param_count],
                        &self.intermediates[..self.intermediate_count],
                        self.ignore,
                        byte,
                    );
                    self.state = State::Ground;
                }
                _ => self.state = State::CsiIgnore,
            },
            State::CsiIgnore => match byte {
                0x00..=0x1F | 0x7F => handler.execute(byte),
                0x40..=0x7E => self.state = State::Ground,
                _ => {}
            },
            State::OscString => match byte {
                0x07 => {
                    self.finish_osc(handler);
                    self.state = State::Ground;
                }
                _ => {
                    if self.osc_buf.len() < MAX_OSC_BYTES {
                        self.osc_buf.push(byte);
                    }
                }
            },
            State::OscEscape => {
                if byte == b'\\' {
                    self.finish_osc(handler);
                    self.state = State::Ground;
                } else {
                    self.finish_osc(handler);
                    self.reset_params();
                    self.state = State::Escape;
                    self.step(handler, byte);
                }
            }
            State::DcsPassthrough => {}
            State::DcsEscape => {
                if byte == b'\\' {
                    self.state = State::Ground;
                } else {
                    self.state = State::DcsPassthrough;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Recorder {
        text: String,
        exec: Vec<u8>,
        csi: Vec<(Vec<u16>, Vec<u8>, u8)>,
        esc: Vec<(Vec<u8>, u8)>,
        osc: Vec<Vec<String>>,
    }

    impl VtHandler for Recorder {
        fn print(&mut self, ch: char) {
            self.text.push(ch);
        }
        fn execute(&mut self, byte: u8) {
            self.exec.push(byte);
        }
        fn csi_dispatch(
            &mut self,
            params: &[u16],
            intermediates: &[u8],
            _ignore: bool,
            action: u8,
        ) {
            self.csi
                .push((params.to_vec(), intermediates.to_vec(), action));
        }
        fn esc_dispatch(&mut self, intermediates: &[u8], action: u8) {
            self.esc.push((intermediates.to_vec(), action));
        }
        fn osc_dispatch(&mut self, params: &[&[u8]]) {
            self.osc.push(
                params
                    .iter()
                    .map(|p| String::from_utf8_lossy(p).into_owned())
                    .collect(),
            );
        }
    }

    #[test]
    fn parses_split_utf8_and_csi_and_osc() {
        let mut parser = VtParser::new();
        let mut rec = Recorder::default();
        let utf8 = "中文🚀".as_bytes();
        parser.advance(&mut rec, &utf8[..2]);
        parser.advance(&mut rec, &utf8[2..5]);
        parser.advance(&mut rec, &utf8[5..]);
        assert_eq!(rec.text, "中文🚀");

        parser.advance(&mut rec, b"\x1b[38;2;10;20;30m\x1b[?1049h");
        assert_eq!(
            rec.csi,
            vec![
                (vec![38, 2, 10, 20, 30], vec![], b'm'),
                (vec![1049], vec![b'?'], b'h'),
            ]
        );

        parser.advance(&mut rec, b"\x1b]0;ArcPi Shell\x07\x1b]2;Next\x1b\\");
        assert_eq!(
            rec.osc,
            vec![
                vec!["0".to_owned(), "ArcPi Shell".to_owned()],
                vec!["2".to_owned(), "Next".to_owned()],
            ]
        );

        parser.advance(&mut rec, b"\x1b7\x1bM");
        assert_eq!(rec.esc, vec![(vec![], b'7'), (vec![], b'M')]);
    }
}
