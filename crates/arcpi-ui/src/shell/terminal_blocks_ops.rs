//! `shell.rs` 拆分模块：terminal_blocks_ops（从 `terminal_ops.rs` 拆出）。

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::fm_files::TerminalErrorSpot;
use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::right_panel::terminal_locate;
use crate::shell::terminal_ops::terminal_runtime_id;
use crate::shell::ArcPiShell;
use gpui::Context;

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
    /// Winc `FoldOutput` / `UnfoldOutput`：折叠或展开一条命令块输出。
    pub(crate) fn fold_right_terminal_output(&mut self, fold: bool, cx: &mut Context<Self>) {
        let Some(tab) = self
            .fm
            .right_panel
            .active_tab_mut()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
        else {
            return;
        };
        let Some(snap) = tab.term_snapshot.as_ref() else {
            return;
        };
        if snap.alt_screen || snap.blocks.is_empty() {
            return;
        }
        let target = if fold {
            snap.blocks
                .iter()
                .find(|block| {
                    crate::right_panel::terminal_canvas::block_fold_range(block).is_some()
                        && !tab.term_folded_blocks.contains(&block.id)
                })
                .map(|block| block.id)
        } else {
            snap.blocks
                .iter()
                .find(|block| {
                    tab.term_folded_blocks.contains(&block.id)
                        && crate::right_panel::terminal_canvas::block_fold_range(block).is_some()
                })
                .map(|block| block.id)
        };
        let Some(block_id) = target else {
            self.fm.toast = Some(ToastNotice {
                message: if fold {
                    "没有可折叠的命令输出"
                } else {
                    "没有已折叠的命令输出"
                }
                .to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        if fold {
            tab.term_folded_blocks.insert(block_id);
        } else {
            tab.term_folded_blocks.remove(&block_id);
        }
        cx.notify();
    }

    /// Winc 右键「重新运行」：Ctrl+U 清空当前输入行，再以粘贴方式发送上一条命令并回车。
    pub(crate) fn rerun_last_right_terminal_block(&mut self, cx: &mut Context<Self>) {
        let Some((tab_id, text, bracketed)) = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .and_then(|tab| {
                let snap = tab.term_snapshot.as_ref()?;
                let block = snap
                    .blocks
                    .iter()
                    .rev()
                    .find(|block| !block.text.trim().is_empty())?;
                Some((tab.id, block.text.clone(), snap.bracketed_paste))
            })
        else {
            self.fm.toast = Some(ToastNotice {
                message: "没有可重新运行的命令".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        self.ensure_right_terminal_started(tab_id, cx);
        let mut bytes = Vec::with_capacity(text.len() + 16);
        bytes.push(0x15);
        if bracketed {
            bytes.extend_from_slice(b"\x1b[200~");
            bytes.extend_from_slice(text.as_bytes());
            bytes.extend_from_slice(b"\x1b[201~");
        } else {
            bytes.extend_from_slice(text.as_bytes());
        }
        bytes.push(b'\r');
        self.send_right_terminal_bytes(&bytes, cx);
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
        let term_id = self
            .fm
            .right_panel
            .tabs
            .iter()
            .find(|tab| tab.id == tab_id)
            .map(|tab| terminal_runtime_id(tab.id, tab.term_pane_id))
            .unwrap_or_else(|| format!("right-term-{tab_id}"));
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
                matches.then(|| (spot.path.clone(), spot.file_line, spot.file_col))
            });
        let Some((path, file_line, file_col)) = selected else {
            self.clear_right_terminal_error_nav();
            return false;
        };
        self.preview_target_line = Some((
            path.clone(),
            file_line.saturating_add(1),
            file_col.saturating_add(1),
        ));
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
            TerminalLink::FilePath { path, line } => {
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
                    let resolved_str = resolved.to_string_lossy().into_owned();
                    self.preview_target_line = line.map(|n| (resolved_str.clone(), n.max(1), 1));
                    self.open_right_panel_file_preview(resolved_str, cx);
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
}
