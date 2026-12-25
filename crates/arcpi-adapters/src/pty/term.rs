//! 纯 Rust 二维终端网格仿真器（主屏/备用屏、SGR、滚动缓冲、宽字符、滚动区与 DSR）。

use std::collections::VecDeque;

use arcpi_contract::{
    TerminalColor, TerminalRowSnapshot, TerminalRun, TerminalScreenSnapshot, TerminalStyle,
};

use super::vt::{VtHandler, VtParser};

const DEFAULT_SCROLLBACK_LIMIT: usize = 5000;

/// 终端字符显示宽度估算（0 = 控制/组合字符，2 = 中日韩/全角/常见 Emoji，1 = 其余）。
pub(crate) fn char_display_width(ch: char) -> u8 {
    let cp = ch as u32;
    if cp < 0x20 || (0x7F..=0x9F).contains(&cp) {
        return 0;
    }
    // 常见组合音标 / 零宽字符。
    if matches!(
        cp,
        0x0300..=0x036F
            | 0x1AB0..=0x1AFF
            | 0x1DC0..=0x1DFF
            | 0x200B..=0x200F
            | 0x202A..=0x202E
            | 0x2060..=0x206F
            | 0x20D0..=0x20FF
            | 0xFE00..=0xFE0F
            | 0xFE20..=0xFE2F
    ) {
        return 0;
    }
    // CJK、全角字符及常用宽 Emoji。
    if matches!(
        cp,
        0x1100..=0x115F
            | 0x2329..=0x232A
            | 0x2E80..=0x303E
            | 0x3040..=0xA4CF
            | 0xAC00..=0xD7A3
            | 0xF900..=0xFAFF
            | 0xFE10..=0xFE19
            | 0xFE30..=0xFE6F
            | 0xFF00..=0xFF60
            | 0xFFE0..=0xFFE6
            | 0x1F300..=0x1FAFF
            | 0x20000..=0x3FFFD
    ) {
        return 2;
    }
    1
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    ch: char,
    style: TerminalStyle,
    /// `true` 表示宽字符占据的右半格占位。
    continuation: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            ch: ' ',
            style: TerminalStyle::default(),
            continuation: false,
        }
    }
}

#[derive(Debug, Clone)]
struct Row {
    cells: Vec<Cell>,
    wrapped: bool,
}

impl Row {
    fn blank(cols: usize) -> Self {
        Self {
            cells: vec![Cell::default(); cols],
            wrapped: false,
        }
    }

    fn clear_with(&mut self, style: TerminalStyle) {
        self.cells.fill(Cell {
            ch: ' ',
            style,
            continuation: false,
        });
        self.wrapped = false;
    }

    fn resize(&mut self, cols: usize) {
        self.cells.resize(cols, Cell::default());
        if cols > 0 {
            let last = &mut self.cells[cols - 1];
            if char_display_width(last.ch) == 2 {
                *last = Cell::default();
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct SavedCursor {
    col: usize,
    row: usize,
    style: TerminalStyle,
}

/// 终端仿真状态机与屏幕网格。
pub struct TerminalGrid {
    parser: VtParser,
    cols: usize,
    rows: usize,
    cursor_col: usize,
    cursor_row: usize,
    pending_wrap: bool,
    style: TerminalStyle,
    cursor_visible: bool,
    bracketed_paste: bool,
    alt_screen: bool,
    scroll_top: usize,
    scroll_bottom: usize,
    grid: Vec<Row>,
    alt_grid: Vec<Row>,
    saved_cursor: SavedCursor,
    saved_alt_cursor: SavedCursor,
    scrollback: VecDeque<Row>,
    scrollback_limit: usize,
    scroll_offset: usize,
    title: Option<String>,
    pending_replies: Vec<u8>,
}

impl TerminalGrid {
    pub fn new(cols: u16, rows: u16) -> Self {
        let cols = cols.max(2) as usize;
        let rows = rows.max(1) as usize;
        let blank_grid = (0..rows).map(|_| Row::blank(cols)).collect::<Vec<_>>();
        Self {
            parser: VtParser::new(),
            cols,
            rows,
            cursor_col: 0,
            cursor_row: 0,
            pending_wrap: false,
            style: TerminalStyle::default(),
            cursor_visible: true,
            bracketed_paste: false,
            alt_screen: false,
            scroll_top: 0,
            scroll_bottom: rows - 1,
            grid: blank_grid.clone(),
            alt_grid: blank_grid,
            saved_cursor: SavedCursor {
                col: 0,
                row: 0,
                style: TerminalStyle::default(),
            },
            saved_alt_cursor: SavedCursor {
                col: 0,
                row: 0,
                style: TerminalStyle::default(),
            },
            scrollback: VecDeque::new(),
            scrollback_limit: DEFAULT_SCROLLBACK_LIMIT,
            scroll_offset: 0,
            title: None,
            pending_replies: Vec::new(),
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        parser.advance(self, bytes);
        self.parser = parser;
    }

    pub fn take_replies(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.pending_replies)
    }

    pub fn scroll_lines(&mut self, delta: isize) {
        if self.alt_screen {
            self.scroll_offset = 0;
            return;
        }
        let max_off = self.scrollback.len();
        if delta > 0 {
            self.scroll_offset = (self.scroll_offset.saturating_add(delta as usize)).min(max_off);
        } else if delta < 0 {
            self.scroll_offset = self.scroll_offset.saturating_sub(delta.unsigned_abs());
        }
    }

    pub fn reset_scroll(&mut self) {
        self.scroll_offset = 0;
    }

    pub fn resize(&mut self, cols: u16, rows: u16) {
        let new_cols = cols.max(2) as usize;
        let new_rows = rows.max(1) as usize;
        if new_cols == self.cols && new_rows == self.rows {
            return;
        }
        for row in &mut self.grid {
            row.resize(new_cols);
        }
        for row in &mut self.alt_grid {
            row.resize(new_cols);
        }
        if new_rows > self.rows {
            for _ in self.rows..new_rows {
                self.grid.push(Row::blank(new_cols));
                self.alt_grid.push(Row::blank(new_cols));
            }
        } else if new_rows < self.rows {
            let excess = self.rows - new_rows;
            if !self.alt_screen {
                for _ in 0..excess {
                    let row = self.grid.remove(0);
                    self.push_scrollback(row);
                }
                self.cursor_row = self.cursor_row.saturating_sub(excess);
            } else {
                self.grid.truncate(new_rows);
            }
            self.alt_grid.truncate(new_rows);
        }
        self.cols = new_cols;
        self.rows = new_rows;
        self.scroll_top = 0;
        self.scroll_bottom = new_rows - 1;
        self.cursor_col = self.cursor_col.min(new_cols - 1);
        self.cursor_row = self.cursor_row.min(new_rows - 1);
        self.pending_wrap = false;
        self.scroll_offset = self.scroll_offset.min(self.scrollback.len());
    }

    pub fn snapshot(&self) -> TerminalScreenSnapshot {
        let mut lines = Vec::with_capacity(self.rows);
        if self.alt_screen || self.scroll_offset == 0 {
            for row in &self.grid {
                lines.push(row_to_snapshot(row));
            }
        } else {
            let sb_len = self.scrollback.len();
            let start = sb_len.saturating_sub(self.scroll_offset);
            for idx in 0..self.rows {
                let virtual_idx = start + idx;
                let row = if virtual_idx < sb_len {
                    &self.scrollback[virtual_idx]
                } else {
                    &self.grid[virtual_idx - sb_len]
                };
                lines.push(row_to_snapshot(row));
            }
        }
        TerminalScreenSnapshot {
            cols: self.cols as u16,
            rows: self.rows as u16,
            cursor_col: self.cursor_col.min(self.cols.saturating_sub(1)) as u16,
            cursor_row: self.cursor_row.min(self.rows.saturating_sub(1)) as u16,
            cursor_visible: self.cursor_visible && self.scroll_offset == 0,
            alt_screen: self.alt_screen,
            bracketed_paste: self.bracketed_paste,
            title: self.title.clone(),
            scrollback_len: if self.alt_screen {
                0
            } else {
                self.scrollback.len()
            },
            scroll_offset: self.scroll_offset,
            lines,
        }
    }

    fn push_scrollback(&mut self, row: Row) {
        if self.scrollback_limit == 0 {
            return;
        }
        if self.scrollback.len() >= self.scrollback_limit {
            self.scrollback.pop_front();
        }
        self.scrollback.push_back(row);
    }

    fn scroll_up_region(&mut self, top: usize, bottom: usize, count: usize) {
        let count = count.min(bottom - top + 1);
        for _ in 0..count {
            let removed = self.grid.remove(top);
            if !self.alt_screen && top == 0 && bottom + 1 == self.rows {
                self.push_scrollback(removed);
            }
            self.grid.insert(bottom, Row::blank(self.cols));
        }
    }

    fn scroll_down_region(&mut self, top: usize, bottom: usize, count: usize) {
        let count = count.min(bottom - top + 1);
        for _ in 0..count {
            self.grid.remove(bottom);
            self.grid.insert(top, Row::blank(self.cols));
        }
    }

    fn line_feed(&mut self) {
        if self.cursor_row == self.scroll_bottom {
            self.scroll_up_region(self.scroll_top, self.scroll_bottom, 1);
        } else if self.cursor_row + 1 < self.rows {
            self.cursor_row += 1;
        }
    }

    fn reverse_index(&mut self) {
        if self.cursor_row == self.scroll_top {
            self.scroll_down_region(self.scroll_top, self.scroll_bottom, 1);
        } else if self.cursor_row > 0 {
            self.cursor_row -= 1;
        }
    }

    fn put_char(&mut self, ch: char) {
        let width = char_display_width(ch);
        if width == 0 {
            return;
        }
        if self.pending_wrap || self.cursor_col + (width as usize) > self.cols {
            if self.cursor_col < self.cols && width == 2 && self.cursor_col + 1 == self.cols {
                self.grid[self.cursor_row].cells[self.cursor_col] = Cell::default();
            }
            self.grid[self.cursor_row].wrapped = true;
            self.cursor_col = 0;
            self.pending_wrap = false;
            self.line_feed();
        }
        let row = &mut self.grid[self.cursor_row];
        let col = self.cursor_col;
        // 覆盖原有宽字符右半格时清理其左半格。
        if row.cells[col].continuation && col > 0 {
            row.cells[col - 1] = Cell::default();
        }
        if col + 1 < self.cols && row.cells[col + 1].continuation {
            row.cells[col + 1] = Cell::default();
        }
        row.cells[col] = Cell {
            ch,
            style: self.style,
            continuation: false,
        };
        if width == 2 && col + 1 < self.cols {
            row.cells[col + 1] = Cell {
                ch: ' ',
                style: self.style,
                continuation: true,
            };
        }
        if col + (width as usize) >= self.cols {
            self.cursor_col = self.cols - 1;
            self.pending_wrap = true;
        } else {
            self.cursor_col = col + (width as usize);
        }
    }

    fn erase_in_display(&mut self, mode: u16) {
        let style = self.style;
        match mode {
            0 => {
                self.erase_in_line(0);
                for r in (self.cursor_row + 1)..self.rows {
                    self.grid[r].clear_with(style);
                }
            }
            1 => {
                for r in 0..self.cursor_row {
                    self.grid[r].clear_with(style);
                }
                self.erase_in_line(1);
            }
            2 => {
                for r in 0..self.rows {
                    self.grid[r].clear_with(style);
                }
            }
            3 => {
                for r in 0..self.rows {
                    self.grid[r].clear_with(style);
                }
                self.scrollback.clear();
                self.scroll_offset = 0;
            }
            _ => {}
        }
    }

    fn erase_in_line(&mut self, mode: u16) {
        let blank = Cell {
            ch: ' ',
            style: self.style,
            continuation: false,
        };
        let row = &mut self.grid[self.cursor_row];
        match mode {
            0 => {
                for cell in &mut row.cells[self.cursor_col..self.cols] {
                    *cell = blank;
                }
                row.wrapped = false;
            }
            1 => {
                let end = (self.cursor_col + 1).min(self.cols);
                for cell in &mut row.cells[..end] {
                    *cell = blank;
                }
            }
            2 => row.clear_with(self.style),
            _ => {}
        }
    }

    fn enter_alt_screen(&mut self) {
        if self.alt_screen {
            return;
        }
        self.saved_cursor = SavedCursor {
            col: self.cursor_col,
            row: self.cursor_row,
            style: self.style,
        };
        std::mem::swap(&mut self.grid, &mut self.alt_grid);
        for row in &mut self.grid {
            row.clear_with(TerminalStyle::default());
        }
        self.alt_screen = true;
        self.scroll_offset = 0;
        self.cursor_col = 0;
        self.cursor_row = 0;
        self.pending_wrap = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    fn leave_alt_screen(&mut self) {
        if !self.alt_screen {
            return;
        }
        std::mem::swap(&mut self.grid, &mut self.alt_grid);
        self.alt_screen = false;
        self.cursor_col = self.saved_cursor.col.min(self.cols - 1);
        self.cursor_row = self.saved_cursor.row.min(self.rows - 1);
        self.style = self.saved_cursor.style;
        self.pending_wrap = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
    }

    fn apply_sgr(&mut self, params: &[u16]) {
        if params.is_empty() {
            self.style = TerminalStyle::default();
            return;
        }
        let mut i = 0;
        while i < params.len() {
            match params[i] {
                0 => self.style = TerminalStyle::default(),
                1 => self.style.bold = true,
                2 => self.style.dim = true,
                3 => self.style.italic = true,
                4 => self.style.underline = true,
                7 => self.style.inverse = true,
                22 => {
                    self.style.bold = false;
                    self.style.dim = false;
                }
                23 => self.style.italic = false,
                24 => self.style.underline = false,
                27 => self.style.inverse = false,
                30..=37 => self.style.fg = TerminalColor::Indexed((params[i] - 30) as u8),
                38 => {
                    if let Some((color, consumed)) = parse_extended_color(&params[i + 1..]) {
                        self.style.fg = color;
                        i += consumed;
                    }
                }
                39 => self.style.fg = TerminalColor::Default,
                40..=47 => self.style.bg = TerminalColor::Indexed((params[i] - 40) as u8),
                48 => {
                    if let Some((color, consumed)) = parse_extended_color(&params[i + 1..]) {
                        self.style.bg = color;
                        i += consumed;
                    }
                }
                49 => self.style.bg = TerminalColor::Default,
                90..=97 => self.style.fg = TerminalColor::Indexed((params[i] - 90 + 8) as u8),
                100..=107 => self.style.bg = TerminalColor::Indexed((params[i] - 100 + 8) as u8),
                _ => {}
            }
            i += 1;
        }
    }

    fn reset_all(&mut self) {
        self.style = TerminalStyle::default();
        self.cursor_col = 0;
        self.cursor_row = 0;
        self.pending_wrap = false;
        self.cursor_visible = true;
        self.bracketed_paste = false;
        self.scroll_top = 0;
        self.scroll_bottom = self.rows - 1;
        if self.alt_screen {
            self.leave_alt_screen();
        }
        for row in &mut self.grid {
            row.clear_with(TerminalStyle::default());
        }
        self.scrollback.clear();
        self.scroll_offset = 0;
    }
}

fn parse_extended_color(rest: &[u16]) -> Option<(TerminalColor, usize)> {
    match rest.first().copied() {
        Some(5) if rest.len() >= 2 => Some((TerminalColor::Indexed(rest[1].min(255) as u8), 2)),
        Some(2) if rest.len() >= 4 => Some((
            TerminalColor::Rgb(
                rest[1].min(255) as u8,
                rest[2].min(255) as u8,
                rest[3].min(255) as u8,
            ),
            4,
        )),
        _ => None,
    }
}

fn row_to_snapshot(row: &Row) -> TerminalRowSnapshot {
    let mut end = row.cells.len();
    while end > 0 {
        let cell = &row.cells[end - 1];
        if !cell.continuation && cell.ch == ' ' && cell.style == TerminalStyle::default() {
            end -= 1;
        } else {
            break;
        }
    }
    let mut runs: Vec<TerminalRun> = Vec::new();
    for cell in &row.cells[..end] {
        if cell.continuation {
            continue;
        }
        if let Some(last) = runs.last_mut().filter(|r| r.style == cell.style) {
            last.text.push(cell.ch);
        } else {
            let mut text = String::new();
            text.push(cell.ch);
            runs.push(TerminalRun {
                text,
                style: cell.style,
            });
        }
    }
    TerminalRowSnapshot {
        runs,
        wrapped: row.wrapped,
    }
}

impl VtHandler for TerminalGrid {
    fn print(&mut self, ch: char) {
        self.put_char(ch);
    }

    fn execute(&mut self, byte: u8) {
        match byte {
            0x08 => {
                // BS
                self.pending_wrap = false;
                self.cursor_col = self.cursor_col.saturating_sub(1);
            }
            0x09 => {
                // HT (8-col tab stop)
                self.pending_wrap = false;
                let next = ((self.cursor_col / 8) + 1) * 8;
                self.cursor_col = next.min(self.cols - 1);
            }
            0x0A..=0x0C => {
                self.pending_wrap = false;
                self.line_feed();
            }
            0x0D => {
                self.pending_wrap = false;
                self.cursor_col = 0;
            }
            _ => {}
        }
    }

    fn csi_dispatch(&mut self, params: &[u16], intermediates: &[u8], ignore: bool, action: u8) {
        if ignore {
            return;
        }
        let is_private = intermediates == b"?";
        let p = |idx: usize, default: u16| -> usize {
            let val = params.get(idx).copied().unwrap_or(0);
            if val == 0 {
                default as usize
            } else {
                val as usize
            }
        };

        if is_private {
            let enable = action == b'h';
            if action != b'h' && action != b'l' {
                return;
            }
            for &mode in params {
                match mode {
                    25 => self.cursor_visible = enable,
                    2004 => self.bracketed_paste = enable,
                    47 | 1047 | 1049 => {
                        if enable {
                            self.enter_alt_screen();
                        } else {
                            self.leave_alt_screen();
                        }
                    }
                    _ => {}
                }
            }
            return;
        }

        match action {
            b'A' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p(0, 1));
            }
            b'B' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p(0, 1)).min(self.rows - 1);
            }
            b'C' => {
                self.pending_wrap = false;
                self.cursor_col = (self.cursor_col + p(0, 1)).min(self.cols - 1);
            }
            b'D' => {
                self.pending_wrap = false;
                self.cursor_col = self.cursor_col.saturating_sub(p(0, 1));
            }
            b'E' => {
                self.pending_wrap = false;
                self.cursor_row = (self.cursor_row + p(0, 1)).min(self.rows - 1);
                self.cursor_col = 0;
            }
            b'F' => {
                self.pending_wrap = false;
                self.cursor_row = self.cursor_row.saturating_sub(p(0, 1));
                self.cursor_col = 0;
            }
            b'G' => {
                self.pending_wrap = false;
                self.cursor_col = p(0, 1).saturating_sub(1).min(self.cols - 1);
            }
            b'd' => {
                self.pending_wrap = false;
                self.cursor_row = p(0, 1).saturating_sub(1).min(self.rows - 1);
            }
            b'H' | b'f' => {
                self.pending_wrap = false;
                self.cursor_row = p(0, 1).saturating_sub(1).min(self.rows - 1);
                self.cursor_col = p(1, 1).saturating_sub(1).min(self.cols - 1);
            }
            b'J' => self.erase_in_display(params.first().copied().unwrap_or(0)),
            b'K' => self.erase_in_line(params.first().copied().unwrap_or(0)),
            b'X' => {
                let count = p(0, 1);
                let end = (self.cursor_col + count).min(self.cols);
                let blank = Cell {
                    ch: ' ',
                    style: self.style,
                    continuation: false,
                };
                for cell in &mut self.grid[self.cursor_row].cells[self.cursor_col..end] {
                    *cell = blank;
                }
            }
            b'L' => {
                if self.cursor_row >= self.scroll_top && self.cursor_row <= self.scroll_bottom {
                    self.scroll_down_region(self.cursor_row, self.scroll_bottom, p(0, 1));
                }
            }
            b'M' => {
                if self.cursor_row >= self.scroll_top && self.cursor_row <= self.scroll_bottom {
                    self.scroll_up_region(self.cursor_row, self.scroll_bottom, p(0, 1));
                }
            }
            b'@' => {
                let count = p(0, 1).min(self.cols - self.cursor_col);
                let cells = &mut self.grid[self.cursor_row].cells;
                for _ in 0..count {
                    cells.pop();
                    cells.insert(self.cursor_col, Cell::default());
                }
            }
            b'P' => {
                let count = p(0, 1).min(self.cols - self.cursor_col);
                let cells = &mut self.grid[self.cursor_row].cells;
                for _ in 0..count {
                    cells.remove(self.cursor_col);
                    cells.push(Cell::default());
                }
            }
            b'S' => self.scroll_up_region(self.scroll_top, self.scroll_bottom, p(0, 1)),
            b'T' => self.scroll_down_region(self.scroll_top, self.scroll_bottom, p(0, 1)),
            b'r' => {
                let top = p(0, 1).saturating_sub(1).min(self.rows - 1);
                let bottom = p(1, self.rows as u16).saturating_sub(1).min(self.rows - 1);
                if top < bottom {
                    self.scroll_top = top;
                    self.scroll_bottom = bottom;
                    self.cursor_row = 0;
                    self.cursor_col = 0;
                    self.pending_wrap = false;
                }
            }
            b'm' => self.apply_sgr(params),
            b'n' if params.first().copied() == Some(6) => {
                let reply = format!("\x1b[{};{}R", self.cursor_row + 1, self.cursor_col + 1);
                self.pending_replies.extend_from_slice(reply.as_bytes());
            }
            _ => {}
        }
    }

    fn esc_dispatch(&mut self, intermediates: &[u8], action: u8) {
        if !intermediates.is_empty() {
            return;
        }
        match action {
            b'7' => {
                let saved = SavedCursor {
                    col: self.cursor_col,
                    row: self.cursor_row,
                    style: self.style,
                };
                if self.alt_screen {
                    self.saved_alt_cursor = saved;
                } else {
                    self.saved_cursor = saved;
                }
            }
            b'8' => {
                let saved = if self.alt_screen {
                    self.saved_alt_cursor
                } else {
                    self.saved_cursor
                };
                self.cursor_col = saved.col.min(self.cols - 1);
                self.cursor_row = saved.row.min(self.rows - 1);
                self.style = saved.style;
                self.pending_wrap = false;
            }
            b'D' => self.line_feed(),
            b'E' => {
                self.cursor_col = 0;
                self.line_feed();
            }
            b'M' => self.reverse_index(),
            b'c' => self.reset_all(),
            _ => {}
        }
    }

    fn osc_dispatch(&mut self, params: &[&[u8]]) {
        if params.len() >= 2 && (params[0] == b"0" || params[0] == b"2") {
            let text = String::from_utf8_lossy(params[1]).into_owned();
            self.title = Some(text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line_text(snap: &TerminalScreenSnapshot, row: usize) -> String {
        snap.lines[row]
            .runs
            .iter()
            .map(|r| r.text.as_str())
            .collect()
    }

    #[test]
    fn handles_sgr_colors_cursor_move_and_cjk_width() {
        let mut grid = TerminalGrid::new(20, 5);
        grid.feed(b"\x1b[1;38;2;255;128;0mHi\x1b[0m \x1b[48;5;27m\xe4\xb8\xad\xe6\x96\x87\x1b[0m");
        let snap = grid.snapshot();
        assert_eq!(snap.lines[0].runs.len(), 3);
        assert!(snap.lines[0].runs[0].style.bold);
        assert_eq!(
            snap.lines[0].runs[0].style.fg,
            TerminalColor::Rgb(255, 128, 0)
        );
        assert_eq!(snap.lines[0].runs[2].style.bg, TerminalColor::Indexed(27));
        assert_eq!(snap.lines[0].runs[2].text, "中文");
        // "Hi " (3) + "中文" (4) = col 7
        assert_eq!(snap.cursor_col, 7);
    }

    #[test]
    fn supports_alt_screen_scrollback_osc_title_and_dsr() {
        let mut grid = TerminalGrid::new(20, 3);
        grid.feed(b"L1\r\nL2\r\nL3\r\nL4\x1b]2;Demo\x07");
        let main_snap = grid.snapshot();
        assert_eq!(main_snap.title.as_deref(), Some("Demo"));
        assert_eq!(main_snap.scrollback_len, 1);
        assert_eq!(line_text(&main_snap, 0), "L2");
        assert_eq!(line_text(&main_snap, 2), "L4");

        grid.scroll_lines(1);
        let scrolled = grid.snapshot();
        assert_eq!(scrolled.scroll_offset, 1);
        assert_eq!(line_text(&scrolled, 0), "L1");
        grid.reset_scroll();

        grid.feed(b"\x1b[?1049h\x1b[2;4HALT");
        let alt = grid.snapshot();
        assert!(alt.alt_screen);
        assert_eq!(line_text(&alt, 1), "   ALT");
        grid.feed(b"\x1b[6n");
        assert_eq!(grid.take_replies(), b"\x1b[2;7R");

        grid.feed(b"\x1b[?1049l");
        let back = grid.snapshot();
        assert!(!back.alt_screen);
        assert_eq!(line_text(&back, 2), "L4");
    }

    #[test]
    fn decstbm_scroll_region_preserves_header() {
        let mut grid = TerminalGrid::new(10, 4);
        grid.feed(b"HDR\r\nA\r\nB\r\nC\x1b[2;4r\x1b[4;1H\r\nD");
        let snap = grid.snapshot();
        assert_eq!(line_text(&snap, 0), "HDR");
        assert_eq!(line_text(&snap, 1), "B");
        assert_eq!(line_text(&snap, 2), "C");
        assert_eq!(line_text(&snap, 3), "D");
    }
}
