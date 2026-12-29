//! 原生交互式伪终端会话（Windows ConPTY + `arcpi-pty` Winc 终端内核 + 后台读取线程）。

mod conpty;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use arcpi_contract::{
    AppResult, TerminalColor, TerminalCursorShape, TerminalRowSnapshot, TerminalRun,
    TerminalScreenSnapshot, TerminalStyle, TerminalUnderlineStyle,
};
use arcpi_pty::protocol::{Attrs, Color, CursorShape, Event, Line, Modes, Style, Underline};
use arcpi_pty::{width, Terminal};

use self::conpty::{spawn_conpty, ConPty};

const SCROLLBACK_LINES: usize = 5000;

struct TerminalState {
    term: Terminal,
    cursor_visible: bool,
    cursor_shape: CursorShape,
    keyboard_flags: u8,
    history_range: (u64, u64),
    scroll_offset: usize,
    revision: u64,
    title: Option<String>,
    links: std::collections::HashMap<u16, String>,
    events: Vec<arcpi_contract::TerminalRuntimeEvent>,
    blocks: Vec<arcpi_contract::TerminalBlock>,
    program_status: Option<arcpi_contract::TerminalProgramStatus>,
}

impl TerminalState {
    fn new(cols: u16, rows: u16) -> Self {
        Self {
            term: Terminal::new(cols.max(2) as usize, rows.max(1) as usize, SCROLLBACK_LINES),
            cursor_visible: true,
            cursor_shape: CursorShape::Block,
            keyboard_flags: 0,
            history_range: (0, 0),
            scroll_offset: 0,
            revision: 0,
            title: None,
            links: std::collections::HashMap::new(),
            events: Vec::new(),
            blocks: Vec::new(),
            program_status: None,
        }
    }

    fn feed(&mut self, bytes: &[u8]) -> Vec<u8> {
        self.term.feed(bytes);
        if let Some(frame) = self.term.take_frame() {
            self.cursor_visible = frame.cursor.visible;
            if let Some(shape) = frame.cursor.shape {
                self.cursor_shape = shape;
            }
            self.keyboard_flags = frame.keyboard;
            self.history_range = frame.history;
            let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
            if self.scroll_offset > max_off {
                self.scroll_offset = max_off;
            }
            self.revision = self.revision.wrapping_add(1);
        }
        for event in self.term.take_events() {
            match event {
                Event::Title(title) => {
                    self.title = Some(title);
                    self.revision = self.revision.wrapping_add(1);
                }
                Event::Cwd(path) => {
                    self.events.push(arcpi_contract::TerminalRuntimeEvent::Cwd(
                        String::from_utf8_lossy(&path).into_owned(),
                    ));
                }
                Event::Bell => {
                    self.events.push(arcpi_contract::TerminalRuntimeEvent::Bell);
                }
                Event::Notify { title, body } => {
                    self.events
                        .push(arcpi_contract::TerminalRuntimeEvent::Notify { title, body });
                }
                Event::Clipboard(text) => {
                    self.events
                        .push(arcpi_contract::TerminalRuntimeEvent::Clipboard(text));
                }
                Event::Link(id, url) => {
                    self.links.insert(id, url.clone());
                    self.events
                        .push(arcpi_contract::TerminalRuntimeEvent::Link { id, url });
                }
                Event::Status(status) => {
                    self.program_status = status.map(convert_program_status);
                }
                Event::Graphics(graphics) => {
                    self.events
                        .push(arcpi_contract::TerminalRuntimeEvent::Graphics(
                            convert_graphics(graphics),
                        ));
                }
                _ => {}
            }
        }
        if let Some(blocks) = self.term.take_blocks() {
            self.blocks = blocks.into_iter().map(convert_block).collect();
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
            if let Some(shape) = frame.cursor.shape {
                self.cursor_shape = shape;
            }
            self.keyboard_flags = frame.keyboard;
            self.history_range = frame.history;
            let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
            if self.scroll_offset > max_off {
                self.scroll_offset = max_off;
            }
        }
        self.revision = self.revision.wrapping_add(1);
    }

    fn scroll_lines(&mut self, delta: isize) {
        if self.term.modes().has(Modes::ALT_SCREEN) {
            self.scroll_offset = 0;
            return;
        }
        let max_off = self.history_range.1.saturating_sub(self.history_range.0) as usize;
        let prev = self.scroll_offset;
        if delta > 0 {
            self.scroll_offset = self
                .scroll_offset
                .saturating_add(delta as usize)
                .min(max_off);
        } else if delta < 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
        }
        if self.scroll_offset != prev {
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn reset_scroll(&mut self) {
        if self.scroll_offset != 0 {
            self.scroll_offset = 0;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    fn history_text(&self, max_lines: usize) -> arcpi_contract::TerminalHistoryText {
        let (hist_start, hist_end) = self.history_range;
        let total = hist_end.saturating_sub(hist_start);
        let take = (max_lines.max(1) as u64).min(total);
        let start = hist_end.saturating_sub(take);
        let (_, history) = self.term.history(start, hist_end);
        let mut lines: Vec<arcpi_contract::TerminalHistoryLine> = history
            .into_iter()
            .map(|line| arcpi_contract::TerminalHistoryLine {
                text: line.text,
                wrapped: line.wrapped,
            })
            .collect();
        for row in 0..self.term.rows() {
            let line = self.term.line(row);
            lines.push(arcpi_contract::TerminalHistoryLine {
                text: line.text,
                wrapped: line.wrapped,
            });
        }
        arcpi_contract::TerminalHistoryText {
            start_line: start,
            lines,
        }
    }

    fn snapshot(&self) -> TerminalScreenSnapshot {
        self.snapshot_with_extra(0)
    }

    fn snapshot_with_extra(&self, extra_lines: usize) -> TerminalScreenSnapshot {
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
            let extra = extra_lines.min(eff_offset).min(2048);
            let total_rows = rows.saturating_add(extra);
            let start = self.history_range.1.saturating_sub(eff_offset as u64);
            let end = start.saturating_add(total_rows as u64);
            let (_, raw_lines) = self.term.lines_between(start, end);
            let mut out: Vec<TerminalRowSnapshot> = raw_lines.iter().map(convert_line).collect();
            if out.len() < rows {
                out.resize_with(rows, TerminalRowSnapshot::default);
            }
            out
        };

        let cursor_shape = match self.cursor_shape {
            CursorShape::Block => TerminalCursorShape::Block,
            CursorShape::Underline => TerminalCursorShape::Underline,
            CursorShape::Bar => TerminalCursorShape::Bar,
        };
        let first_line = if alt_screen || eff_offset == 0 {
            self.history_range.1
        } else {
            self.history_range.1.saturating_sub(eff_offset as u64)
        };

        TerminalScreenSnapshot {
            cols,
            rows: rows as u16,
            cursor_col: cursor_col.min(cols.saturating_sub(1) as usize) as u16,
            cursor_row: cursor_row.min(rows.saturating_sub(1)) as u16,
            cursor_visible: self.cursor_visible && eff_offset == 0,
            cursor_shape,
            revision: self.revision,
            alt_screen,
            bracketed_paste: modes.has(Modes::BRACKETED_PASTE),
            title: self.title.clone(),
            scrollback_len,
            scroll_offset: eff_offset,
            modes_bits: modes.0,
            keyboard_flags: self.keyboard_flags,
            lines,
            links: self
                .links
                .iter()
                .map(|(&id, url)| arcpi_contract::TerminalLinkEntry {
                    id,
                    url: url.clone(),
                })
                .collect(),
            first_line,
            blocks: self.blocks.clone(),
            program_status: self.program_status.clone(),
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

fn convert_underline(underline: Underline) -> TerminalUnderlineStyle {
    match underline {
        Underline::None => TerminalUnderlineStyle::None,
        Underline::Single => TerminalUnderlineStyle::Single,
        Underline::Double => TerminalUnderlineStyle::Double,
        Underline::Curly => TerminalUnderlineStyle::Curly,
        Underline::Dotted => TerminalUnderlineStyle::Dotted,
        Underline::Dashed => TerminalUnderlineStyle::Dashed,
    }
}

fn convert_style(style: Style) -> TerminalStyle {
    let underline = style.attrs.underline();
    TerminalStyle {
        fg: convert_color(style.fg),
        bg: convert_color(style.bg),
        bold: style.attrs.has(Attrs::BOLD),
        dim: style.attrs.has(Attrs::DIM),
        italic: style.attrs.has(Attrs::ITALIC),
        underline: underline != Underline::None,
        inverse: style.attrs.has(Attrs::INVERSE),
        underline_style: convert_underline(underline),
        underline_color: convert_color(style.underline_color),
        strike: style.attrs.has(Attrs::STRIKE),
        hidden: style.attrs.has(Attrs::HIDDEN),
        blink: style.attrs.has(Attrs::BLINK),
        link: style.link,
    }
}

fn convert_program_status(
    status: arcpi_pty::protocol::ProgramStatus,
) -> arcpi_contract::TerminalProgramStatus {
    use arcpi_contract::{TerminalStatusKind, TerminalStatusState};
    use arcpi_pty::protocol::{StatusKind, StatusState};

    let state = match status.state {
        StatusState::Idle => TerminalStatusState::Idle,
        StatusState::Working => TerminalStatusState::Working,
        StatusState::Done => TerminalStatusState::Done,
        StatusState::Blocked => TerminalStatusState::Blocked,
        StatusState::Error => TerminalStatusState::Error,
    };
    let kind = status.kind.map(|kind| match kind {
        StatusKind::Permission => TerminalStatusKind::Permission,
        StatusKind::Question => TerminalStatusKind::Question,
        StatusKind::Auth => TerminalStatusKind::Auth,
    });
    arcpi_contract::TerminalProgramStatus {
        state,
        kind,
        progress: status.progress,
        app: status.app,
        title: status.title,
        msg: status.msg,
    }
}

fn convert_graphics(
    graphics: arcpi_pty::protocol::GraphicsEvent,
) -> arcpi_contract::TerminalGraphicsEvent {
    use arcpi_contract::{
        TerminalGraphicsEvent, TerminalImageDelete, TerminalImageFormat, TerminalImagePlacement,
    };
    use arcpi_pty::protocol::{GraphicsEvent, ImageDelete, ImageFormat, ImagePlacement};

    fn placement(p: ImagePlacement) -> TerminalImagePlacement {
        TerminalImagePlacement {
            image_id: p.image_id,
            placement_id: p.placement_id,
            alt: p.alt,
            line: p.line,
            col: p.col,
            cols: p.cols,
            rows: p.rows,
            fit_cells: p.fit_cells,
            src_x: p.src_x,
            src_y: p.src_y,
            src_w: p.src_w,
            src_h: p.src_h,
            cell_x: p.cell_x,
            cell_y: p.cell_y,
            z: p.z,
        }
    }

    match graphics {
        GraphicsEvent::Transmit {
            id,
            format,
            compressed,
            width,
            height,
            data,
            placement: at,
        } => TerminalGraphicsEvent::Transmit {
            id,
            format: match format {
                ImageFormat::Rgb => TerminalImageFormat::Rgb,
                ImageFormat::Rgba => TerminalImageFormat::Rgba,
                ImageFormat::Png => TerminalImageFormat::Png,
            },
            compressed,
            width,
            height,
            data,
            placement: at.map(placement),
        },
        GraphicsEvent::Place(p) => TerminalGraphicsEvent::Place(placement(p)),
        GraphicsEvent::Delete(delete) => TerminalGraphicsEvent::Delete(match delete {
            ImageDelete::All { alt, free } => TerminalImageDelete::All { alt, free },
            ImageDelete::ById {
                id,
                placement_id,
                free,
            } => TerminalImageDelete::ById {
                id,
                placement_id,
                free,
            },
            ImageDelete::AtCursor {
                alt,
                line,
                col,
                free,
            } => TerminalImageDelete::AtCursor {
                alt,
                line,
                col,
                free,
            },
            ImageDelete::AtCell {
                alt,
                line,
                col,
                z,
                free,
            } => TerminalImageDelete::AtCell {
                alt,
                line,
                col,
                z,
                free,
            },
            ImageDelete::ByCol { alt, col, free } => TerminalImageDelete::ByCol { alt, col, free },
            ImageDelete::ByRow { alt, line, free } => {
                TerminalImageDelete::ByRow { alt, line, free }
            }
            ImageDelete::ByZ { alt, z, free } => TerminalImageDelete::ByZ { alt, z, free },
            ImageDelete::ClearScreen { alt } => TerminalImageDelete::ClearScreen { alt },
        }),
    }
}

fn convert_block(block: arcpi_pty::protocol::Block) -> arcpi_contract::TerminalBlock {
    arcpi_contract::TerminalBlock {
        id: block.id,
        prompt: block.prompt,
        command: block.command,
        output: block.output,
        end: block.end,
        exit: block.exit,
        duration_ms: block.duration,
        text: block.text,
        cwd: String::from_utf8_lossy(&block.cwd).into_owned(),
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
///
/// `spawn` 在后台线程异步创建 ConPTY 与子进程，并在内存中缓冲早期写入，确保 UI 线程零阻塞。
pub struct PtyTerminalSession {
    pty_slot: Arc<Mutex<Option<ConPty>>>,
    write_tx: Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>>,
    state: Arc<Mutex<TerminalState>>,
    plain_rx: Receiver<Vec<u8>>,
    pending_utf8: Vec<u8>,
    pending_size: Arc<Mutex<(u16, u16)>>,
    closed: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    exit_code: Arc<Mutex<Option<i32>>>,
    is_wsl: bool,
}

impl PtyTerminalSession {
    /// 异步启动交互式 ConPTY 终端并在后台线程持续驱动 `arcpi-pty::Terminal`。
    pub fn spawn(cwd: Option<&str>, shell: &str, cols: u16, rows: u16) -> AppResult<Self> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        let is_wsl = cfg!(windows)
            && (cwd.and_then(arcpi_contract::wsl_target_for_path).is_some()
                || arcpi_contract::TerminalShell::parse(shell).is_wsl());
        let state = Arc::new(Mutex::new(TerminalState::new(cols, rows)));
        let closed = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let exit_code = Arc::new(Mutex::new(None));
        let pending_size = Arc::new(Mutex::new((cols, rows)));
        let pty_slot: Arc<Mutex<Option<ConPty>>> = Arc::new(Mutex::new(None));
        let (plain_tx, plain_rx) = mpsc::channel::<Vec<u8>>();
        let (write_tx_inner, write_rx) = mpsc::channel::<Vec<u8>>();
        let write_tx = Arc::new(Mutex::new(Some(write_tx_inner)));

        let cwd_owned = cwd.map(str::to_owned);
        let shell_owned = shell.to_owned();
        let state_bg = Arc::clone(&state);
        let closed_bg = Arc::clone(&closed);
        let cancelled_bg = Arc::clone(&cancelled);
        let exit_code_bg = Arc::clone(&exit_code);
        let pending_size_bg = Arc::clone(&pending_size);
        let pty_slot_bg = Arc::clone(&pty_slot);
        let write_tx_bg = Arc::clone(&write_tx);

        thread::Builder::new()
            .name("arcpi-conpty-session".to_owned())
            .spawn(move || {
                if cancelled_bg.load(Ordering::SeqCst) {
                    closed_bg.store(true, Ordering::SeqCst);
                    return;
                }
                let (mut pty, mut reader, _) =
                    match spawn_conpty(cwd_owned.as_deref(), &shell_owned, cols, rows) {
                        Ok(res) => res,
                        Err(err) => {
                            let msg = format!("启动终端失败：{}\r\n", err.message);
                            if let Ok(mut guard) = state_bg.lock() {
                                let _ = guard.feed(msg.as_bytes());
                            }
                            let _ = plain_tx.send(msg.into_bytes());
                            if let Ok(mut ec) = exit_code_bg.lock() {
                                *ec = Some(-1);
                            }
                            closed_bg.store(true, Ordering::SeqCst);
                            return;
                        }
                    };
                if cancelled_bg.load(Ordering::SeqCst) {
                    pty.terminate();
                    closed_bg.store(true, Ordering::SeqCst);
                    return;
                }
                if let Ok(sz) = pending_size_bg.lock() {
                    if *sz != (cols, rows) {
                        let _ = pty.resize(sz.0, sz.1);
                    }
                }
                let writer_fwd = pty.writer();
                let _ = thread::Builder::new()
                    .name("arcpi-conpty-fwd".to_owned())
                    .spawn(move || {
                        while let Ok(chunk) = write_rx.recv() {
                            if writer_fwd.write_all(&chunk).is_err() {
                                break;
                            }
                        }
                    });
                if let Ok(mut slot) = pty_slot_bg.lock() {
                    *slot = Some(pty);
                } else {
                    pty.terminate();
                    closed_bg.store(true, Ordering::SeqCst);
                    return;
                }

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
                        if let Ok(tx_guard) = write_tx_bg.lock() {
                            if let Some(tx) = tx_guard.as_ref() {
                                let _ = tx.send(replies);
                            }
                        }
                    }
                    let _ = plain_tx.send(chunk.to_vec());
                }
                if let Ok(slot) = pty_slot_bg.lock() {
                    if let Some(pty) = slot.as_ref() {
                        if let Some(code) = pty.try_exit_code() {
                            if let Ok(mut ec) = exit_code_bg.lock() {
                                *ec = Some(code);
                            }
                        }
                    }
                }
                closed_bg.store(true, Ordering::SeqCst);
            })
            .map_err(|err| {
                arcpi_contract::AppError::new(
                    arcpi_contract::AppErrorCode::AdapterSpawnFailed,
                    format!("启动 ConPTY 后台线程失败：{err}"),
                )
            })?;

        Ok(Self {
            pty_slot,
            write_tx,
            state,
            plain_rx,
            pending_utf8: Vec::new(),
            pending_size,
            closed,
            cancelled,
            exit_code,
            is_wsl,
        })
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> AppResult<()> {
        if let Ok(mut guard) = self.state.lock() {
            guard.reset_scroll();
        }
        let guard = self.write_tx.lock().map_err(|_| {
            arcpi_contract::AppError::new(
                arcpi_contract::AppErrorCode::AdapterProtocolError,
                "终端写锁异常",
            )
        })?;
        let Some(tx) = guard.as_ref() else {
            return Err(arcpi_contract::AppError::new(
                arcpi_contract::AppErrorCode::AdapterProtocolError,
                "终端输入管道已关闭",
            ));
        };
        tx.send(bytes.to_vec()).map_err(|_| {
            arcpi_contract::AppError::new(
                arcpi_contract::AppErrorCode::AdapterProtocolError,
                "写入 ConPTY 输入失败",
            )
        })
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
        if let Ok(mut sz) = self.pending_size.lock() {
            *sz = (cols, rows);
        }
        if let Ok(mut guard) = self.state.lock() {
            guard.resize(cols, rows);
        }
        if let Ok(slot) = self.pty_slot.lock() {
            if let Some(pty) = slot.as_ref() {
                return pty.resize(cols, rows);
            }
        }
        Ok(())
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

    pub fn snapshot_with_extra(&self, extra_lines: usize) -> TerminalScreenSnapshot {
        self.state
            .lock()
            .map(|guard| guard.snapshot_with_extra(extra_lines))
            .unwrap_or_default()
    }

    /// 取出自上次调用以来的终端运行时事件（Cwd / Bell / Notify / Clipboard / Link）。
    pub fn take_events(&mut self) -> Vec<arcpi_contract::TerminalRuntimeEvent> {
        self.state
            .lock()
            .map(|mut guard| std::mem::take(&mut guard.events))
            .unwrap_or_default()
    }

    /// 回滚缓冲末尾 `max_lines` 行 + 当前屏幕文本。
    pub fn history_text(&self, max_lines: usize) -> arcpi_contract::TerminalHistoryText {
        self.state
            .lock()
            .map(|guard| guard.history_text(max_lines))
            .unwrap_or_default()
    }

    /// 最近输出（主屏 + 回滚末尾，最多 1000 行/1 MiB），用于重开终端时恢复画面。
    pub fn recent_output(&self) -> Vec<u8> {
        self.state
            .lock()
            .map(|guard| guard.term.recent_output())
            .unwrap_or_default()
    }

    /// 向终端仿真器预写入历史输出（在 shell 画面之前）。
    pub fn feed_history(&mut self, bytes: &[u8]) {
        if let Ok(mut guard) = self.state.lock() {
            let _ = guard.feed(bytes);
        }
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
        if self.closed.load(Ordering::SeqCst) || self.cancelled.load(Ordering::SeqCst) {
            return false;
        }
        if let Ok(slot) = self.pty_slot.lock() {
            if let Some(pty) = slot.as_ref() {
                if let Some(code) = pty.try_exit_code() {
                    if let Ok(mut ec) = self.exit_code.lock() {
                        *ec = Some(code);
                    }
                    self.closed.store(true, Ordering::SeqCst);
                    return false;
                }
            }
        }
        true
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code.lock().ok().and_then(|ec| *ec)
    }

    pub fn terminate(&mut self) {
        self.cancelled.store(true, Ordering::SeqCst);
        if let Ok(mut tx) = self.write_tx.lock() {
            tx.take();
        }
        if let Ok(mut slot) = self.pty_slot.lock() {
            if let Some(mut pty) = slot.take() {
                pty.terminate();
            }
        }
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

    #[test]
    fn convert_block_and_program_status_preserve_fields() {
        let block = arcpi_pty::protocol::Block {
            id: 3,
            prompt: 10,
            command: 11,
            output: Some(12),
            end: Some(20),
            exit: Some(0),
            duration: Some(123),
            text: "ls".to_owned(),
            cwd: b"/tmp".to_vec(),
        };
        let converted = super::convert_block(block);
        assert_eq!(converted.id, 3);
        assert_eq!(converted.prompt, 10);
        assert_eq!(converted.output, Some(12));
        assert_eq!(converted.duration_ms, Some(123));
        assert_eq!(converted.text, "ls");
        assert_eq!(converted.cwd, "/tmp");
        assert!(!converted.running());

        let status = arcpi_pty::protocol::ProgramStatus {
            state: arcpi_pty::protocol::StatusState::Blocked,
            kind: Some(arcpi_pty::protocol::StatusKind::Permission),
            progress: Some(40),
            app: Some("claude".to_owned()),
            title: Some("Approve".to_owned()),
            msg: None,
        };
        let converted = super::convert_program_status(status);
        assert_eq!(
            converted.state,
            arcpi_contract::TerminalStatusState::Blocked
        );
        assert_eq!(
            converted.kind,
            Some(arcpi_contract::TerminalStatusKind::Permission)
        );
        assert_eq!(converted.progress, Some(40));
        assert_eq!(converted.app.as_deref(), Some("claude"));
    }

    fn row_text(snap: &arcpi_contract::TerminalScreenSnapshot, row: usize) -> String {
        snap.lines[row]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    #[test]
    fn build_pty_command_supports_cmd_powershell_pwsh_and_wsl() {
        let (cmd, _, is_wsl) = build_pty_command(None, "cmd");
        assert!(!is_wsl);
        assert!(cmd.contains("cmd.exe"));
        assert!(cmd.contains("65001"));

        let (ps, _, is_wsl) = build_pty_command(None, "powershell");
        assert!(!is_wsl);
        assert!(ps.contains("pwsh.exe") || ps.contains("powershell.exe"));
        assert!(ps.contains("65001"));
        assert!(ps.contains("UTF8Encoding"));

        let (pwsh, _, _) = build_pty_command(None, "pwsh");
        assert!(pwsh.contains("pwsh.exe"));
        assert!(pwsh.contains("UTF8Encoding"));

        let (git_bash, _, _) = build_pty_command(None, "git-bash");
        assert!(git_bash.contains("bash") && git_bash.contains("--login -i"));
        let (msys2, _, _) = build_pty_command(None, "msys2-bash");
        assert!(msys2.contains("bash") && msys2.contains("--login -i"));
        let (nu, _, _) = build_pty_command(None, "nu");
        assert!(nu.contains("nu"));

        if cfg!(windows) {
            let (wsl, cwd, is_wsl) =
                build_pty_command(Some(r"\\wsl.localhost\Ubuntu\home\dev"), "cmd");
            assert!(is_wsl);
            assert!(cwd.is_none());
            assert!(wsl.contains("Ubuntu"));
            assert!(wsl.contains("/home/dev"));

            let (explicit, cwd, is_wsl) = build_pty_command(None, "wsl:Ubuntu-22.04");
            assert!(is_wsl);
            assert!(cwd.is_none());
            assert!(explicit.contains("Ubuntu-22.04"));
            assert!(explicit.contains("--cd"));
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

    #[test]
    fn snapshot_with_extra_fetches_history_only_when_scrolled_back() {
        let mut st = TerminalState::new(24, 3);
        let _ = st.feed(b"L1\r\nL2\r\nL3\r\nL4\r\nL5\r\nL6\r\nL7\r\nL8");
        assert_eq!(st.snapshot_with_extra(5).lines.len(), 3);

        st.scroll_lines(4);
        let extra = st.snapshot_with_extra(5);
        assert_eq!(extra.scroll_offset, 4);
        assert_eq!(extra.lines.len(), 7);
        assert_eq!(row_text(&extra, 0), "L2");
        assert_eq!(row_text(&extra, 6), "L8");

        st.scroll_lines(-2);
        let clamped = st.snapshot_with_extra(5);
        assert_eq!(clamped.scroll_offset, 2);
        assert_eq!(clamped.lines.len(), 5);
    }
}
