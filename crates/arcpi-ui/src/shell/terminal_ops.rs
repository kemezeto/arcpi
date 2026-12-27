//! `shell.rs` 拆分模块：terminal_ops（由 ADR-012 记录）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::fm_files::TerminalErrorSpot;
use crate::fm_state::{RightPanelMode, TabKind, ToastNotice};
use crate::right_panel::terminal_locate;
use crate::shell::ArcPiShell;
use crate::terminal_text::resolve_cd_command;
use gpui::{ClipboardItem, Context};

/// 失败命令输出里最多检查的行数（与 Winc `ERROR_LINES` 一致）。
const ERROR_LINES: u64 = 20_000;

fn resolve_error_path(raw: &str, cwd: Option<&Path>) -> Option<PathBuf> {
    let path = Path::new(raw);
    let resolved = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd?.join(path)
    };
    resolved.is_file().then_some(resolved)
}

impl ArcPiShell {
    fn clear_right_terminal_text_selection(&mut self, tab_id: u64) {
        let block_id = format!("rp-term-text-{tab_id}");
        if self
            .fm
            .chat_text_selection
            .as_ref()
            .is_some_and(|selection| selection.block_id == block_id)
        {
            self.fm.chat_text_selection = None;
        }
    }

    pub(crate) fn run_right_terminal_command(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, line)) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| (tab.id, tab.term_input.value.trim().to_owned()))
        else {
            return;
        };
        if line.is_empty() {
            return;
        }
        self.clear_right_terminal_text_selection(tab_id);
        let term_id = format!("right-term-{tab_id}");
        let shell_name = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|tab| tab.term_shell.clone())
            .unwrap_or_else(|| self.fm.settings.terminal_shell.clone());
        let cwd = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|tab| tab.term_cwd.clone())
            .or_else(|| self.fm.active_project_path());
        let started = self
            .fm
            .right_panel
            .active_tab()
            .is_some_and(|tab| tab.term_started);
        if !started {
            match self
                .runtime
                .terminal_start_with_shell(&term_id, cwd.as_deref(), &shell_name)
            {
                Ok(()) => {
                    let shell_label =
                        crate::right_panel::terminal_pty::terminal_shell_label(&shell_name);
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_started = true;
                        tab.term_running = true;
                        tab.term_auto_started = true;
                        tab.term_start_error = None;
                        tab.term_exit_code = None;
                        tab.term_cwd = cwd.clone();
                        tab.term_output.push_str(&format!(
                            "ArcPi 终端（{shell_label}） · 工作目录：{}\n",
                            cwd.as_deref().unwrap_or("默认")
                        ));
                    }
                }
                Err(err) => {
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_output
                            .push_str(&format!("启动终端失败：{}\n", err.message));
                        tab.term_start_error = Some(err.message.clone());
                        tab.term_auto_started = true;
                    }
                    cx.notify();
                    return;
                }
            }
        }
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.term_input.clear();
            if tab.term_history.last().map(String::as_str) != Some(line.as_str()) {
                tab.term_history.push(line.clone());
                if tab.term_history.len() > 200 {
                    tab.term_history.remove(0);
                }
            }
            tab.term_history_idx = None;
            tab.term_output.push_str(&format!("> {line}\n"));
            if tab.term_output.len() > 200_000 {
                let mut cut = tab.term_output.len() - 200_000;
                while cut < tab.term_output.len() && !tab.term_output.is_char_boundary(cut) {
                    cut += 1;
                }
                tab.term_output.drain(..cut);
            }
        }
        if let Err(err) = self.runtime.terminal_send_line(&term_id, &line) {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_output
                    .push_str(&format!("发送命令失败：{}\n", err.message));
                tab.term_running = false;
            }
        } else {
            let current = self
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .and_then(|tab| tab.term_cwd.clone())
                .or_else(|| self.fm.active_project_path());
            if let Some(next_cwd) = resolve_cd_command(current.as_deref(), &line) {
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_cwd = Some(next_cwd);
                }
            }
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 启动指定右侧终端标签的交互式 PTY（已启动时直接复用并同步快照）。
    pub(crate) fn ensure_right_terminal_started(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some((shell_name, cwd, started)) = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id && tab.mode == RightPanelMode::Terminal)
            .map(|tab| {
                (
                    tab.term_shell
                        .clone()
                        .unwrap_or_else(|| self.fm.settings.terminal_shell.clone()),
                    tab.term_cwd
                        .clone()
                        .or_else(|| self.fm.active_project_path()),
                    tab.term_started,
                )
            })
        else {
            return;
        };
        let term_id = format!("right-term-{tab_id}");
        self.reset_terminal_blink();
        if !started {
            match self
                .runtime
                .terminal_start_with_shell(&term_id, cwd.as_deref(), &shell_name)
            {
                Ok(()) => {
                    let vp = self
                        .right_terminal_viewports
                        .borrow()
                        .get(&tab_id)
                        .map(|c| c.get())
                        .unwrap_or((0.0, 0.0));
                    let initial_cells = if vp.0 > 32.0 && vp.1 > 32.0 {
                        let measured_cell = self
                            .right_terminal_cells
                            .borrow()
                            .get(&tab_id)
                            .map(|c| c.get());
                        let (cols, rows) = match measured_cell {
                            Some((cell_w, cell_h)) => {
                                crate::right_panel::terminal_pty::compute_terminal_grid_size_with_cell(
                                    vp.0, vp.1, cell_w, cell_h,
                                )
                            }
                            None => crate::right_panel::terminal_pty::compute_terminal_grid_size(
                                vp.0, vp.1,
                            ),
                        };
                        let _ = self.runtime.terminal_resize(&term_id, cols, rows);
                        (cols, rows)
                    } else {
                        (0, 0)
                    };
                    let restore_output = self
                        .fm
                        .right_panel
                        .tabs
                        .iter()
                        .find(|tab| tab.id == tab_id)
                        .and_then(|tab| tab.term_restore_output.clone());
                    if let Some(pending) = restore_output {
                        if !pending.is_empty() {
                            let _ = self
                                .runtime
                                .terminal_feed_history(&term_id, pending.as_bytes());
                        }
                    }
                    let snap = self.runtime.terminal_snapshot(&term_id);
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_started = true;
                        tab.term_running = true;
                        tab.term_auto_started = true;
                        tab.term_start_error = None;
                        tab.term_exit_code = None;
                        tab.term_cwd = cwd;
                        tab.term_restore_output = None;
                        tab.term_snapshot = snap;
                        tab.term_viewport_cells = initial_cells;
                    }
                }
                Err(err) => {
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_started = false;
                        tab.term_running = false;
                        tab.term_auto_started = true;
                        tab.term_start_error = Some(err.message.clone());
                        tab.term_snapshot = None;
                        tab.term_selection = None;
                        tab.term_selecting = false;
                        tab.term_ime_preedit.clear();
                        tab.term_output
                            .push_str(&format!("启动终端失败：{}\n", err.message));
                    }
                    cx.notify();
                    return;
                }
            }
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 向当前交互式 PTY 终端写入原始按键或文本字节流。
    /// 重置终端光标闪烁计时（用户输入/聚焦时让光标立即可见）。
    pub(crate) fn reset_terminal_blink(&mut self) {
        self.terminal_blink_epoch = std::time::Instant::now();
        self.terminal_blink_on = true;
    }

    pub(crate) fn send_right_terminal_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        self.reset_terminal_blink();
        let Some(tab_id) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.id)
        else {
            return;
        };
        self.ensure_right_terminal_started(tab_id, cx);
        let term_id = format!("right-term-{tab_id}");
        if let Err(err) = self.runtime.terminal_write_bytes(&term_id, bytes) {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_output
                    .push_str(&format!("写入终端失败：{}\n", err.message));
                tab.term_running = false;
            }
        } else if let Some(snap) = self.runtime.terminal_snapshot(&term_id) {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_snapshot = Some(snap);
            }
        }
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 将剪贴板文本粘贴到当前交互式 PTY（自动兼容 bracketed paste 模式）。
    pub(crate) fn paste_into_right_terminal(&mut self, text: &str, cx: &mut Context<Self>) {
        if text.is_empty() {
            return;
        }
        let bracketed = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|tab| tab.term_snapshot.as_ref())
            .is_some_and(|snap| snap.bracketed_paste);
        if bracketed {
            let mut payload = Vec::with_capacity(text.len() + 12);
            payload.extend_from_slice(b"\x1b[200~");
            payload.extend_from_slice(text.as_bytes());
            payload.extend_from_slice(b"\x1b[201~");
            self.send_right_terminal_bytes(&payload, cx);
        } else {
            self.send_right_terminal_bytes(text.as_bytes(), cx);
        }
    }

    /// 滚动指定 PTY 终端的回滚缓冲并立即刷新快照。
    pub(crate) fn scroll_right_terminal(
        &mut self,
        tab_id: u64,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_scroll(&term_id, delta);
        if let Some(snap) = self.runtime.terminal_snapshot(&term_id) {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_snapshot = Some(snap);
            }
            cx.notify();
        }
    }

    /// 将指定 PTY 终端回滚偏移直接跳转到目标值（供滚动条点击使用）。
    pub(crate) fn set_right_terminal_scroll_offset(
        &mut self,
        tab_id: u64,
        target_offset: usize,
        cx: &mut Context<Self>,
    ) {
        let current = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.term_snapshot.as_ref())
            .map(|s| s.scroll_offset)
            .unwrap_or(0);
        let delta = target_offset as isize - current as isize;
        if delta != 0 {
            self.scroll_right_terminal(tab_id, delta, cx);
        }
    }

    /// 复制 PTY 终端当前划词选区；若无有效选区返回 `false`。
    pub(crate) fn copy_right_terminal_selection(
        &mut self,
        tab_id: u64,
        cx: &mut Context<Self>,
    ) -> bool {
        let text = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| {
                let sel = t.term_selection?;
                let snap = t.term_snapshot.as_ref()?;
                let s = crate::right_panel::terminal_pty::extract_selected_text(snap, sel);
                (!s.is_empty()).then_some(s)
            });
        let Some(selected) = text else {
            return false;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(selected));
        if let Some(t) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            t.term_selection = None;
            t.term_selecting = false;
        }
        self.fm.toast = Some(ToastNotice {
            message: "已复制终端选区".to_owned(),
            can_undo: false,
        });
        cx.notify();
        true
    }

    /// 切换 PTY 终端内搜索命中的当前序号。
    pub(crate) fn step_right_terminal_search(
        &mut self,
        tab_id: u64,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        let mut scroll_delta = None;
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            let mut target_line = None;
            if !tab.term_search_matches.is_empty() {
                let count = tab.term_search_matches.len();
                let cur = tab.term_search_match_idx % count;
                let next = (cur as isize + delta).rem_euclid(count as isize) as usize;
                tab.term_search_match_idx = next;
                target_line = Some(tab.term_search_matches[next].line);
            } else {
                let count = tab
                    .term_snapshot
                    .as_ref()
                    .map(|snap| {
                        crate::right_panel::terminal_pty::find_search_matches(
                            snap,
                            &tab.term_search.value,
                            tab.term_search_case_sensitive,
                            tab.term_search_whole_word,
                            tab.term_search_regex,
                        )
                        .len()
                    })
                    .unwrap_or(0);
                if count > 0 {
                    let cur = (tab.term_search_match_idx % count) as isize;
                    tab.term_search_match_idx = (cur + delta).rem_euclid(count as isize) as usize;
                } else {
                    tab.term_search_match_idx = 0;
                }
            }
            if let (Some(line), Some(snap)) = (target_line, tab.term_snapshot.as_ref()) {
                let history_end = snap.first_line.saturating_add(snap.scroll_offset as u64);
                let target_offset = history_end
                    .saturating_sub(line)
                    .min(snap.scrollback_len as u64) as usize;
                let delta = target_offset as isize - snap.scroll_offset as isize;
                if delta != 0 {
                    scroll_delta = Some(delta);
                }
            }
            cx.notify();
        }
        if let Some(delta) = scroll_delta {
            self.scroll_right_terminal(tab_id, delta, cx);
        }
    }

    /// 在命令块之间跳转（Ctrl+Shift+↑/↓）：滚到上一个/下一个提示符。
    pub(crate) fn jump_right_terminal_block(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(tab_id) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.id)
        else {
            return;
        };
        let Some((target_line, snap_first, snap_offset, scrollback_len)) = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.term_snapshot.as_ref())
            .and_then(|snap| {
                let current = snap.first_line;
                let mut targets: Vec<u64> = snap.blocks.iter().map(|block| block.prompt).collect();
                targets.sort_unstable();
                targets.dedup();
                let target = if delta >= 0 {
                    targets.into_iter().find(|&line| line > current)
                } else {
                    targets.into_iter().rev().find(|&line| line < current)
                }?;
                Some((
                    target,
                    snap.first_line,
                    snap.scroll_offset,
                    snap.scrollback_len,
                ))
            })
        else {
            return;
        };
        let _ = snap_first;
        let history_end = snap_first.saturating_add(snap_offset as u64);
        let target_offset = history_end
            .saturating_sub(target_line)
            .min(scrollback_len as u64) as usize;
        let delta = target_offset as isize - snap_offset as isize;
        if delta != 0 {
            self.scroll_right_terminal(tab_id, delta, cx);
        }
    }

    /// 清除当前终端标签的 F8 报错位置导航状态。
    pub(crate) fn clear_right_terminal_error_nav(&mut self) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.term_error_spots.clear();
            tab.term_error_block = None;
            tab.term_error_idx = None;
        }
    }

    /// F8/Shift+F8：在最后一条失败命令输出的文件报错位置之间跳转并选中；
    /// 选中后按 Enter 打开该文件。没有 shell 集成或处于备用屏时把 F8 交给程序。
    pub(crate) fn jump_right_terminal_failed_block(
        &mut self,
        delta: isize,
        cx: &mut Context<Self>,
    ) {
        let forward = delta >= 0;
        let Some((tab_id, snap)) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .and_then(|tab| tab.term_snapshot.clone().map(|snap| (tab.id, snap)))
        else {
            return;
        };
        if snap.alt_screen || snap.blocks.is_empty() {
            if let Some(bytes) = crate::right_panel::terminal_pty::encode_terminal_key(
                "f8",
                None,
                !forward,
                false,
                false,
                snap.modes_bits,
                snap.keyboard_flags,
            ) {
                self.send_right_terminal_bytes(&bytes, cx);
            }
            return;
        }
        let failed = snap
            .blocks
            .iter()
            .rev()
            .find(|block| {
                block.exit.is_some_and(|exit| exit != 0)
                    && block.output.is_some()
                    && block
                        .end
                        .is_some_and(|end| end > block.output.unwrap_or_default())
            })
            .cloned();
        let Some(block) = failed else {
            self.fm.toast = Some(ToastNotice {
                message: "没有失败的命令".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let existing = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| {
                (
                    tab.term_error_block,
                    tab.term_error_spots.len(),
                    tab.term_error_idx,
                )
            });
        if let Some((Some(block_id), count, current)) = existing {
            if block_id == block.id && count > 0 {
                let next = match current {
                    Some(i) if forward => (i + 1) % count,
                    Some(i) => (i + count - 1) % count,
                    None if forward => 0,
                    None => count - 1,
                };
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_error_idx = Some(next);
                }
                self.reveal_right_terminal_error(tab_id, cx);
                return;
            }
        }
        let output = block.output.unwrap_or_default();
        let end = block
            .end
            .unwrap_or(output)
            .min(output.saturating_add(ERROR_LINES));
        let hist_end = snap.first_line.saturating_add(snap.scroll_offset as u64);
        let needed = hist_end.saturating_sub(output).saturating_add(1);
        let max_lines = needed.min(100_000) as usize;
        let term_id = format!("right-term-{tab_id}");
        let Some(history) = self.runtime.terminal_history_text(&term_id, max_lines) else {
            return;
        };
        let cwd = {
            let reported = block.cwd.trim();
            if reported.is_empty() {
                self.fm
                    .right_panel
                    .tabs
                    .iter()
                    .find(|tab| tab.id == tab_id)
                    .and_then(|tab| tab.term_cwd.clone())
                    .or_else(|| self.fm.active_project_path())
                    .map(PathBuf::from)
            } else {
                Some(PathBuf::from(reported))
            }
        };
        let mut spots: Vec<TerminalErrorSpot> = Vec::new();
        let mut seen: HashSet<(PathBuf, usize)> = HashSet::new();
        for (idx, line) in history.lines.iter().enumerate() {
            let number = history.start_line.saturating_add(idx as u64);
            if number < output || number >= end {
                continue;
            }
            for found in terminal_locate::locations(&line.text) {
                let Some(file_line) = found.line else {
                    continue;
                };
                let Some(path) = resolve_error_path(&found.path, cwd.as_deref()) else {
                    continue;
                };
                if !seen.insert((path.clone(), file_line)) {
                    continue;
                }
                spots.push(TerminalErrorSpot {
                    line: number,
                    start_col: found.start,
                    end_col: found.end,
                    path: path.to_string_lossy().into_owned(),
                    file_line: file_line.saturating_sub(1),
                    file_col: found.col.unwrap_or(1).saturating_sub(1),
                });
            }
        }
        if spots.is_empty() {
            if let Some(tab) = self
                .fm
                .right_panel
                .tabs
                .iter_mut()
                .find(|tab| tab.id == tab_id)
            {
                tab.term_error_spots.clear();
                tab.term_error_block = None;
                tab.term_error_idx = None;
            }
            self.fm.toast = Some(ToastNotice {
                message: "失败命令输出里没有可定位的报错位置".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let index = if forward { 0 } else { spots.len() - 1 };
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.term_error_spots = spots;
            tab.term_error_block = Some(block.id);
            tab.term_error_idx = Some(index);
        }
        self.reveal_right_terminal_error(tab_id, cx);
    }

    fn reveal_right_terminal_error(&mut self, tab_id: u64, cx: &mut Context<Self>) {
        let Some((spot, index, total)) = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| {
                let idx = tab.term_error_idx?;
                let spot = tab.term_error_spots.get(idx)?.clone();
                Some((spot, idx, tab.term_error_spots.len()))
            })
        else {
            return;
        };
        if let Some(snap) = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.term_snapshot.as_ref())
        {
            let first = snap.first_line;
            let last = first.saturating_add(snap.rows as u64);
            if spot.line < first || spot.line >= last {
                let hist_end = first.saturating_add(snap.scroll_offset as u64);
                let target_offset = hist_end
                    .saturating_sub(spot.line)
                    .min(snap.scrollback_len as u64) as usize;
                let delta = target_offset as isize - snap.scroll_offset as isize;
                if delta != 0 {
                    self.scroll_right_terminal(tab_id, delta, cx);
                }
            }
        }
        let Some(snap) = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| tab.term_snapshot.as_ref())
        else {
            return;
        };
        let row = spot.line.saturating_sub(snap.first_line) as usize;
        let cols = (snap.cols as usize).max(1);
        let start_col = spot.start_col.min(cols.saturating_sub(1));
        let end_col = spot
            .end_col
            .min(cols)
            .max(start_col.saturating_add(1))
            .min(cols);
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.term_selection = Some(((row, start_col), (row, end_col)));
            tab.term_selecting = false;
            tab.term_search_focused = false;
        }
        self.fm.toast = Some(ToastNotice {
            message: format!("报错位置 {}/{}", index + 1, total),
            can_undo: false,
        });
        cx.notify();
    }

    /// 焦点在终端时按 Enter：若当前选区正是 F8 定位的报错位置，打开对应文件。
    pub(crate) fn open_right_terminal_error_location(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(tab_id) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.id)
        else {
            return false;
        };
        let selected = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .and_then(|tab| {
                let idx = tab.term_error_idx?;
                let spot = tab.term_error_spots.get(idx)?;
                let snap = tab.term_snapshot.as_ref()?;
                let row = spot.line.saturating_sub(snap.first_line) as usize;
                let cols = (snap.cols as usize).max(1);
                let start_col = spot.start_col.min(cols.saturating_sub(1));
                let end_col = spot
                    .end_col
                    .min(cols)
                    .max(start_col.saturating_add(1))
                    .min(cols);
                let matches = tab.term_selection == Some(((row, start_col), (row, end_col)));
                matches.then(|| spot.path.clone())
            });
        let Some(path) = selected else {
            self.clear_right_terminal_error_nav();
            return false;
        };
        self.clear_right_terminal_error_nav();
        self.open_right_panel_file_preview(path, cx);
        true
    }

    /// 打开终端中 `Ctrl+点击` 命中的 URL 或本地文件。
    pub(crate) fn open_terminal_link(
        &mut self,
        tab_id: u64,
        link: crate::right_panel::terminal_pty::TerminalLink,
        cx: &mut Context<Self>,
    ) {
        use crate::right_panel::terminal_pty::TerminalLink;
        match link {
            TerminalLink::Url(url) => self.open_external_url(&url, cx),
            TerminalLink::FilePath { path, line: _ } => {
                let cwd = self
                    .fm
                    .right_panel
                    .tabs
                    .iter()
                    .find(|t| t.id == tab_id)
                    .and_then(|t| t.term_cwd.clone())
                    .or_else(|| self.fm.active_project_path());
                let p = std::path::Path::new(&path);
                let resolved = if p.is_absolute() {
                    p.to_path_buf()
                } else if let Some(base) = cwd {
                    std::path::Path::new(&base).join(p)
                } else {
                    p.to_path_buf()
                };
                if resolved.is_file() {
                    self.open_right_panel_file_preview(resolved.to_string_lossy().into_owned(), cx);
                } else {
                    self.fm.toast = Some(ToastNotice {
                        message: format!("未找到文件：{}", resolved.display()),
                        can_undo: false,
                    });
                    cx.notify();
                }
            }
        }
    }

    pub(crate) fn copy_active_right_terminal_output(&mut self, cx: &mut Context<Self>) {
        let output = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| match tab.term_snapshot.as_ref() {
                Some(snap) => crate::right_panel::terminal_pty::snapshot_plain_text(snap),
                None => tab.term_output.clone(),
            })
            .unwrap_or_default();
        if output.trim().is_empty() {
            self.fm.toast = Some(ToastNotice {
                message: "终端暂无输出可复制".to_owned(),
                can_undo: false,
            });
        } else {
            let len = output.len();
            cx.write_to_clipboard(ClipboardItem::new_string(output));
            self.fm.toast = Some(ToastNotice {
                message: format!("已复制终端输出（{len} 字节）"),
                can_undo: false,
            });
        }
        cx.notify();
    }

    /// 切换指定右侧终端标签的 Shell；运行中的终端立即停止并按新 Shell 在当前目录重启。
    pub(crate) fn set_right_terminal_shell(
        &mut self,
        tab_id: u64,
        shell: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let normalized = shell.map(|shell| {
            crate::right_panel::terminal_pty::normalize_terminal_shell_setting(&shell)
        });
        let label = match normalized.as_deref() {
            Some(shell) => crate::right_panel::terminal_pty::terminal_shell_label(shell),
            None => format!(
                "跟随全局设置（{}）",
                crate::right_panel::terminal_pty::terminal_shell_label(
                    &self.fm.settings.terminal_shell
                )
            ),
        };
        let unchanged = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .is_some_and(|tab| tab.term_shell == normalized);
        if unchanged {
            self.fm.overlay = None;
            self.fm.menu_anchor = None;
            cx.notify();
            return;
        }
        self.clear_right_terminal_text_selection(tab_id);
        let started = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .is_some_and(|tab| tab.term_started);
        if started {
            self.stop_right_terminal_tab(tab_id);
        }
        self.right_terminal_scrolls.borrow_mut().remove(&tab_id);
        if let Some(tab) = self
            .fm
            .right_panel
            .tabs
            .iter_mut()
            .find(|tab| tab.id == tab_id)
        {
            tab.term_shell = normalized;
            tab.term_started = false;
            tab.term_running = false;
            tab.term_auto_started = false;
            tab.term_start_error = None;
            tab.term_exit_code = None;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
            tab.term_follow = true;
            tab.term_output
                .push_str(&format!("\n[Shell 已切换为 {label}，正在重启终端]\n"));
        }
        self.fm.toast = Some(ToastNotice {
            message: format!("终端 Shell：{label}"),
            can_undo: false,
        });
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        self.ensure_right_terminal_started(tab_id, cx);
        cx.notify();
    }

    /// 在系统 Windows Terminal（优先 `wt.exe`，回退 PowerShell / wsl.exe）中打开当前目录。
    pub(crate) fn open_active_right_terminal_external(&mut self, cx: &mut Context<Self>) {
        let cwd = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .and_then(|tab| tab.term_cwd.clone())
            .or_else(|| self.fm.active_project_path());
        let Some(cwd) = cwd.filter(|cwd| !cwd.trim().is_empty()) else {
            self.fm.toast = Some(ToastNotice {
                message: "当前终端没有可用工作目录".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        match self.runtime.open_external_terminal(&cwd) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已在外部终端打开：{cwd}"),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("打开外部终端失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    /// 调整终端字号并强制重新测量网格（Ctrl+= / Ctrl+- / Ctrl+0）。
    pub(crate) fn adjust_terminal_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        let current = self.fm.settings.terminal_font_size;
        let next = if delta == 0.0 {
            crate::right_panel::terminal_pty::TERMINAL_FONT_SIZE_DEFAULT
        } else {
            crate::right_panel::terminal_pty::clamp_terminal_font_size(current + delta)
        };
        if (next - current).abs() <= f32::EPSILON {
            return;
        }
        self.fm.settings.terminal_font_size = next;
        self.right_terminal_cells.borrow_mut().clear();
        self.right_terminal_row_caches.borrow_mut().clear();
        for tab in &mut self.fm.right_panel.tabs {
            if tab.mode == RightPanelMode::Terminal {
                tab.term_viewport_cells = (0, 0);
                tab.term_cell_size = (
                    crate::right_panel::terminal_pty::CELL_W,
                    crate::right_panel::terminal_pty::terminal_cell_height(next),
                );
            }
        }
        self.fm.toast = Some(ToastNotice {
            message: format!("终端字号：{next:.0}px"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn clear_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        let tab_id = self.fm.right_panel.active_tab().map(|tab| tab.id);
        if let Some(id) = tab_id {
            self.clear_right_terminal_text_selection(id);
        }
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode == RightPanelMode::Terminal {
                tab.term_output.clear();
                tab.term_input.clear();
                tab.term_search.clear();
                tab.term_search_focused = false;
                tab.term_follow = true;
            }
        }
        if let Some(id) = tab_id {
            if let Some(st) = self.right_terminal_scrolls.borrow_mut().get_mut(&id) {
                st.last_len = 0;
                st.was_bottom = true;
                st.handle.scroll_to_bottom();
            }
        }
        self.fm.toast = Some(ToastNotice {
            message: "已清空终端输出（不影响正在运行的命令）".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    fn capture_right_terminal_recent_output(&mut self, tab_id: u64) {
        let term_id = format!("right-term-{tab_id}");
        if let Some(bytes) = self.runtime.terminal_recent_output(&term_id) {
            if !bytes.is_empty() {
                if let Some(tab) = self
                    .fm
                    .right_panel
                    .tabs
                    .iter_mut()
                    .find(|tab| tab.id == tab_id)
                {
                    tab.term_recent_output = Some(String::from_utf8_lossy(&bytes).into_owned());
                }
            }
        }
    }

    pub(crate) fn restart_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
            self.clear_right_terminal_text_selection(id);
        }
        let Some(tab_id) = self.fm.right_panel.active_tab().map(|tab| tab.id) else {
            return;
        };
        if self
            .fm
            .right_panel
            .active_tab()
            .is_none_or(|tab| tab.mode != RightPanelMode::Terminal)
        {
            return;
        }
        self.capture_right_terminal_recent_output(tab_id);
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_stop(&term_id);
        self.right_terminal_scrolls.borrow_mut().remove(&tab_id);
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.term_running = false;
            tab.term_started = false;
            tab.term_auto_started = false;
            tab.term_start_error = None;
            tab.term_exit_code = None;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
            tab.term_selection = None;
            tab.term_selecting = false;
            tab.term_ime_preedit.clear();
            tab.term_images = Default::default();
            tab.term_error_spots.clear();
            tab.term_error_block = None;
            tab.term_error_idx = None;
            tab.term_output.push_str("\n[终端正在重启]\n");
        }
        self.ensure_right_terminal_started(tab_id, cx);
        cx.notify();
    }

    pub(crate) fn stop_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
            self.clear_right_terminal_text_selection(id);
        }
        let Some(tab_id) = self.fm.right_panel.active_tab().map(|tab| tab.id) else {
            return;
        };
        if self
            .fm
            .right_panel
            .active_tab()
            .is_none_or(|tab| tab.mode != RightPanelMode::Terminal)
        {
            return;
        }
        self.capture_right_terminal_recent_output(tab_id);
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_stop(&term_id);
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.term_running = false;
            tab.term_started = false;
            tab.term_auto_started = true;
            tab.term_start_error = None;
            tab.term_exit_code = None;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
            tab.term_output.push_str("\n[终端已停止]\n");
        }
        cx.notify();
    }

    pub(crate) fn stop_all_right_terminals(&mut self) {
        let ids: Vec<u64> = self
            .fm
            .right_panel
            .tabs
            .iter()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.id)
            .collect();
        for id in ids {
            self.stop_right_terminal_tab(id);
        }
        self.fm.right_terminal_focused = false;
    }

    pub(crate) fn stop_right_terminal_tab(&mut self, tab_id: u64) {
        self.capture_right_terminal_recent_output(tab_id);
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_stop(&term_id);
        self.right_terminal_viewports.borrow_mut().remove(&tab_id);
        self.right_terminal_origins.borrow_mut().remove(&tab_id);
        self.right_terminal_cells.borrow_mut().remove(&tab_id);
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.term_running = false;
            tab.term_started = false;
            tab.term_auto_started = true;
            tab.term_start_error = None;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
            tab.term_selection = None;
            tab.term_selecting = false;
            tab.term_ime_preedit.clear();
            tab.term_images = Default::default();
            tab.term_error_spots.clear();
            tab.term_error_block = None;
            tab.term_error_idx = None;
        }
        self.right_terminal_row_caches.borrow_mut().remove(&tab_id);
    }

    /// 打开独立的右侧内置终端标签并执行 `arcpi-contract` 中静态白名单安装命令。
    pub(crate) fn run_agent_install_in_terminal(
        &mut self,
        kind: arcpi_contract::AgentKind,
        route_id: &str,
        wsl_distro: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let env = if wsl_distro.is_some() {
            arcpi_contract::AgentInstallEnv::Wsl
        } else {
            arcpi_contract::AgentInstallEnv::Windows
        };
        let guide = arcpi_contract::agent_install_guide(kind, env);
        let Some(route) = guide.routes.iter().find(|r| r.id == route_id) else {
            self.fm.toast = Some(ToastNotice {
                message: "未找到对应的白名单安装路线".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let term_shell = match route.shell {
            arcpi_contract::InstallShellKind::PowerShell => Some("powershell".to_owned()),
            arcpi_contract::InstallShellKind::Cmd => Some("cmd".to_owned()),
            arcpi_contract::InstallShellKind::WslSh => None,
        };
        let term_cwd = if let Some(distro) = wsl_distro.as_deref() {
            let active = self.fm.active_project_path();
            if active
                .as_deref()
                .and_then(arcpi_contract::wsl_target_for_path)
                .is_some_and(|(d, _)| d.eq_ignore_ascii_case(distro))
            {
                active
            } else {
                Some(format!(r"\\wsl.localhost\{distro}"))
            }
        } else {
            self.fm.active_project_path()
        };

        self.fm.overlay = None;
        self.fm.settings_open = false;
        let in_chat = matches!(self.fm.active_tab().kind, TabKind::NewChat)
            || (self.fm.active_tab().kind == TabKind::Workspace
                && self.fm.active_tab().agent.is_some());
        if !in_chat {
            if let Some(chat_idx) = self.fm.tabs.iter().rposition(|t| {
                t.kind == TabKind::NewChat || (t.kind == TabKind::Workspace && t.agent.is_some())
            }) {
                self.fm.active_tab_idx = chat_idx;
            } else {
                self.fm.open_new_chat_tab(self.fm.new_chat.project_id);
            }
        }
        self.fm.right_panel.open = true;
        let idx = self.fm.right_panel.alloc_tab(RightPanelMode::Terminal);
        let tab_id = self.fm.right_panel.tabs[idx].id;
        if let Some(tab) = self.fm.right_panel.tabs.get_mut(idx) {
            tab.term_shell = term_shell;
            tab.term_cwd = term_cwd;
        }
        self.fm.right_terminal_focused = true;
        self.ensure_right_terminal_started(tab_id, cx);

        let term_id = format!("right-term-{tab_id}");
        if let Err(err) = self.runtime.terminal_send_line(&term_id, route.command) {
            self.fm.toast = Some(ToastNotice {
                message: format!("启动安装命令失败：{}", err.message),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.term_output.push_str(&format!("> {}\n", route.command));
        }
        self.fm.toast = Some(ToastNotice {
            message: format!(
                "已在右侧终端启动 {} 安装；完成后运行 `{}` 登录，再点击“重新检测”",
                kind.display_label(),
                guide.login_command
            ),
            can_undo: false,
        });
        self.ensure_runtime_poller(cx);
        cx.notify();
    }
}
