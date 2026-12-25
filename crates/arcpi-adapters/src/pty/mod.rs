//! 原生交互式伪终端会话（Windows ConPTY + `arcpi-pty` Winc 终端内核 + 后台读取线程）。

mod conpty;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use arcpi_contract::{
    AppResult, TerminalColor, TerminalRowSnapshot, TerminalRun, TerminalScreenSnapshot,
    TerminalStyle,
};
use arcpi_pty::protocol::{Attrs, Color, Event, Line, Modes, Style};
use arcpi_pty::{width, Terminal};

use self::conpty::{spawn_conpty, ConPty};

const SCROLLBACK_LINES: usize = 5000;

struct TerminalState {
    term: Terminal,
    cursor_visible: bool,
    keyboard_flags: u8,
    history_range: (u64, u64),
    scroll_offset: usize,
    title: Option<String>,
}

impl TerminalState {
    fn new(cols: u16, rows: u16) -> Self {
        Self {
            term: Terminal::new(cols.max(2) as usize, rows.max(1) as usize, SCROLLBACK_LINES),
            cursor_visible: true,
            keyboard_flags: 0,
            history_range: (0, 0),
            scroll_offset: 0,
            title: None,
        }
    }

    fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.term.feed(bytes);
        if let Some(frame) = self.term.take_frame() {
            self.cursor_visible = frame.cursor.visible;
            self.keyboard_flags = frame.keyboard;
            self.history_range = frame.history;
            let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
            if self.scroll_offset > max_off {
                self.scroll_offset = max_off;
            }
        }
        for event in self.term.take_events() {
            if let Event::Title(title) = event {
                self.title = Some(title);
            }
        }
        self.term.take_responses()
    }

    fn resize(&mut self, cols: u16, rows: u16) {
        self.term.resize_keeping_history(arcpi_pty::Size {
            cols: cols.max(2),
            rows: rows.max(1),
            width: 0,
            height: 0,
        });
        if let Some(frame) = self.term.take_frame() {
            self.cursor_visible = frame.cursor.visible;
            self.keyboard_flags = frame.keyboard;
            self.history_range = frame.history;
            let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
            if self.scroll_offset > max_off {
                self.scroll_offset = max_off;
            }
        }
    }

    fn scroll_lines(&mut self, delta: isize) {
        if self.term.modes().has(Modes::ALT_SCREEN) {
            self.scroll_offset = 0;
            return;
        }
        let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
        if delta > 0 {
            self.scroll_offset = self
                .scroll_offset
                .saturating_add(delta as usize)
                .min(max_off);
        } else if delta < 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
        }
    }

    fn reset_scroll(&mut self) {
        self.scroll_offset = 0;
    }

    fn snapshot(&self) -> TerminalScreenSnapshot {
        let modes = self.term.modes();
        let alt_screen = modes.has(Modes::ALT_SCREEN);
        let cols = self.term.cols() as u16;
        let rows = self.term.rows();
        let (cursor_row, cursor_col) = self.term.cursor();
        let scrollback_len = if alt_screen {
            0
        } else {
            self.history_range.1.saturating_sub(self.history_range.0) as usize
        };
        let eff_offset = if alt_screen {
            0
        } else {
            self.scroll_offset.min(scrollback_len)
        };
        let lines: Vec<TerminalRowSnapshot> = if alt_screen || eff_offset == 0 {
            (0..rows)
                .map(|r| convert_line(&self.term.line(r)))
                .collect()
        } else {
            let start = self.history_range.1.saturating_sub(eff_offset as u64);
            let end = start + rows as u64;
            let (_, raw_lines) = self.term.lines_between(start, end);
            let mut out: Vec<TerminalRowSnapshot> = raw_lines.iter().map(convert_line).collect();
            out.resize_with(rows, TerminalRowSnapshot::default);
            out
        };

        TerminalScreenSnapshot {
            cols,
            rows: rows as u16,
            cursor_col: cursor_col.min(cols.saturating_sub(1) as usize) as u16,
            cursor_row: cursor_row.min(rows.saturating_sub(1)) as u16,
            cursor_visible: self.cursor_visible && eff_offset == 0,
            alt_screen,
            bracketed_paste: modes.has(Modes::BRACKETED_PASTE),
            title: self.title.clone(),
            scrollback_len,
            scroll_offset: eff_offset,
            modes_bits: modes.0,
            keyboard_flags: self.keyboard_flags,
            lines,
        }
    }
}

fn convert_color(color: Color) -> TerminalColor {
    match color {
        Color::Default => TerminalColor::Default,
        Color::Indexed(idx) => TerminalColor::Indexed(idx),
        Color::Rgb(r, g, b) => TerminalColor::Rgb(r, g, b),
    }
}

fn convert_style(style: Style) -> TerminalStyle {
    TerminalStyle {
        fg: convert_color(style.fg),
        bg: convert_color(style.bg),
        bold: style.attrs.has(Attrs::BOLD),
        dim: style.attrs.has(Attrs::DIM),
        italic: style.attrs.has(Attrs::ITALIC),
        underline: style.attrs.underline() != arcpi_pty::Underline::None,
        inverse: style.attrs.has(Attrs::INVERSE),
    }
}

fn convert_line(line: &Line) -> TerminalRowSnapshot {
    let text = line.trimmed();
    if text.is_empty() {
        return TerminalRowSnapshot {
            runs: Vec::new(),
            wrapped: line.wrapped,
        };
    }
    if line.runs.is_empty() {
        return TerminalRowSnapshot {
            runs: vec![TerminalRun {
                text: text.to_owned(),
                style: TerminalStyle::default(),
            }],
            wrapped: line.wrapped,
        };
    }
    let mut runs: Vec<TerminalRun> = Vec::new();
    let mut run_idx = 0usize;
    let mut col = 0u16;
    for (ch, w) in width::cells(text) {
        while run_idx + 1 < line.runs.len() && line.runs[run_idx + 1].start <= col {
            run_idx += 1;
        }
        let style = convert_style(line.runs[run_idx].style);
        if let Some(last) = runs.last_mut().filter(|r| r.style == style) {
            last.text.push(ch);
        } else {
            let mut seg = String::new();
            seg.push(ch);
            runs.push(TerminalRun { text: seg, style });
        }
        col = col.saturating_add(w as u16);
    }
    TerminalRowSnapshot {
        runs,
        wrapped: line.wrapped,
    }
}

/// 完整的交互式 PTY 终端会话（供 `arcpi-app` 桥接给 `arcpi-ui::SessionRuntime`）。
pub struct PtyTerminalSession {
    pty: ConPty,
    state: Arc<Mutex<TerminalState>>,
    plain_rx: Receiver<Vec<u8>>,
    pending_utf8: Vec<u8>,
    closed: Arc<AtomicBool>,
    exit_code: Option<i32>,
    is_wsl: bool,
}

impl PtyTerminalSession {
    /// 启动交互式 ConPTY 终端并在后台线程持续驱动 `arcpi-pty::Terminal`。
    pub fn spawn(cwd: Option<&str>, shell: &str, cols: u16, rows: u16) -> AppResult<Self> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        let (pty, mut reader, is_wsl) = spawn_conpty(cwd, shell, cols, rows)?;
        let state = Arc::new(Mutex::new(TerminalState::new(cols, rows)));
        let closed = Arc::new(AtomicBool::new(false));
        let (plain_tx, plain_rx) = mpsc::channel::<Vec<u8>>();

        let state_bg = Arc::clone(&state);
        let closed_bg = Arc::clone(&closed);
        let writer_bg = pty.writer();
        thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                let n = reader.read(&mut buf);
                if n == 0 {
                    break;
                }
                let chunk = &buf[..n];
                let replies = if let Ok(mut guard) = state_bg.lock() {
                    guard.feed(chunk)
                } else {
                    Vec::new()
                };
                if !replies.is_empty() {
                    let _ = writer_bg.write_all(&replies);
                }
                let _ = plain_tx.send(chunk.to_vec());
            }
            closed_bg.store(true, Ordering::SeqCst);
        });

        Ok(Self {
            pty,
            state,
            plain_rx,
            pending_utf8: Vec::new(),
            closed,
            exit_code: None,
            is_wsl,
        })
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> AppResult<()> {
        if let Ok(mut guard) = self.state.lock() {
            guard.reset_scroll();
        }
        self.pty.write_bytes(bytes)
    }

    pub fn send_line(&mut self, line: &str) -> AppResult<()> {
        let payload = if self.is_wsl {
            format!("{line}\n")
        } else {
            format!("{line}\r")
        };
        self.write_bytes(payload.as_bytes())
    }

    pub fn resize(&mut self, cols: u16, rows: u16) -> AppResult<()> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        if let Ok(mut guard) = self.state.lock() {
            guard.resize(cols, rows);
        }
        self.pty.resize(cols, rows)
    }

    pub fn scroll(&mut self, delta: isize) {
        if let Ok(mut guard) = self.state.lock() {
            guard.scroll_lines(delta);
        }
    }

    pub fn snapshot(&self) -> TerminalScreenSnapshot {
        self.state
            .lock()
            .map(|guard| guard.snapshot())
            .unwrap_or_default()
    }

    /// 兼容旧版管道模式的原始文本流拉取。
    pub fn drain_output(&mut self) -> String {
        let mut out = String::new();
        while let Ok(chunk) = self.plain_rx.try_recv() {
            out.push_str(&crate::terminal::decode_utf8_stream(
                &mut self.pending_utf8,
                &chunk,
            ));
        }
        out
    }

    pub fn is_running(&mut self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            if self.exit_code.is_none() {
                self.exit_code = self.pty.try_exit_code();
            }
            return false;
        }
        if let Some(code) = self.pty.try_exit_code() {
            self.exit_code = Some(code);
            self.closed.store(true, Ordering::SeqCst);
            return false;
        }
        true
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn terminate(&mut self) {
        self.pty.terminate();
        self.closed.store(true, Ordering::SeqCst);
    }
}

impl Drop for PtyTerminalSession {
    fn drop(&mut self) {
        self.terminate();
    }
}

#[cfg(test)]
mod tests {
    use super::conpty::build_pty_command;
    use super::TerminalState;
    use arcpi_contract::TerminalColor;
    use arcpi_pty::Modes;

    fn row_text(snap: &arcpi_contract::TerminalScreenSnapshot, row: usize) -> String {
        snap.lines[row]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    #[test]
    fn build_pty_command_supports_cmd_powershell_and_wsl() {
        let (cmd, _, is_wsl) = build_pty_command(None, "cmd");
        assert!(!is_wsl);
        assert!(cmd.contains("cmd.exe"));
        assert!(cmd.contains("65001"));

        let (ps, _, is_wsl) = build_pty_command(None, "powershell");
        assert!(!is_wsl);
        assert!(ps.contains("powershell.exe"));
        assert!(ps.contains("65001"));
        assert!(ps.contains("UTF8Encoding"));

        if cfg!(windows) {
            let (wsl, cwd, is_wsl) =
                build_pty_command(Some(r"\\wsl.localhost\Ubuntu\home\dev"), "cmd");
            assert!(is_wsl);
            assert!(cwd.is_none());
            assert!(wsl.contains("Ubuntu"));
            assert!(wsl.contains("/home/dev"));
        }
    }

    #[test]
    fn terminal_state_converts_sgr_alt_screen_scrollback_and_modes() {
        let mut st = TerminalState::new(24, 3);
        let _ = st.feed(b"\x1b[1;38;2;255;128;0mHi\x1b[0m \xe4\xb8\xad\xe6\x96\x87\r\nL2\r\nL3\r\nL4\x1b]2;WincCore\x07\x1b[?1h");
        let snap = st.snapshot();
        assert_eq!(snap.title.as_deref(), Some("WincCore"));
        assert!(Modes(snap.modes_bits).has(Modes::APP_CURSOR));
        assert_eq!(snap.scrollback_len, 1);

        st.scroll_lines(1);
        let scrolled = st.snapshot();
        assert_eq!(scrolled.scroll_offset, 1);
        assert_eq!(scrolled.lines[0].runs[0].text, "Hi");
        assert!(scrolled.lines[0].runs[0].style.bold);
        assert_eq!(
            scrolled.lines[0].runs[0].style.fg,
            TerminalColor::Rgb(255, 128, 0)
        );
        assert!(row_text(&scrolled, 0).contains("中文"));
        st.reset_scroll();

        let _ = st.feed(b"\x1b[?1049h\x1b[2;3HALT");
        let alt = st.snapshot();
        assert!(alt.alt_screen);
        assert_eq!(row_text(&alt, 1), "  ALT");
        let _ = st.feed(b"\x1b[?1049l");
        assert!(!st.snapshot().alt_screen);
    }
}
