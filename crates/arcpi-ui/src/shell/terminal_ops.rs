//! `shell.rs` 拆分模块：terminal_ops（由 ADR-012 记录）。

use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::shell::ArcPiShell;
use crate::terminal_text::resolve_cd_command;
use gpui::{ClipboardItem, Context};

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
                    let shell_label = if shell_name == "powershell" {
                        "PowerShell"
                    } else {
                        "cmd"
                    };
                    if let Some(tab) = self
                        .fm
                        .right_panel
                        .tabs
                        .iter_mut()
                        .find(|tab| tab.id == tab_id)
                    {
                        tab.term_started = true;
                        tab.term_running = true;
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
                        let (cols, rows) =
                            crate::right_panel::terminal_pty::compute_terminal_grid_size(
                                vp.0, vp.1,
                            );
                        let _ = self.runtime.terminal_resize(&term_id, cols, rows);
                        (cols, rows)
                    } else {
                        (0, 0)
                    };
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
                        tab.term_exit_code = None;
                        tab.term_cwd = cwd;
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
    pub(crate) fn send_right_terminal_bytes(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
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

    /// 切换指定右侧终端标签的 Shell；运行中的终端先安全停止，下一次命令按新 Shell 启动。
    pub(crate) fn set_right_terminal_shell(
        &mut self,
        tab_id: u64,
        shell: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let normalized = shell.map(|s| {
            if s == "powershell" {
                "powershell".to_owned()
            } else {
                "cmd".to_owned()
            }
        });
        let label = match normalized.as_deref() {
            None => "跟随全局设置".to_owned(),
            Some("powershell") => "PowerShell".to_owned(),
            _ => "cmd".to_owned(),
        };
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
            tab.term_exit_code = None;
            tab.term_follow = true;
            tab.term_output.push_str(&format!(
                "\n[Shell 已切换为 {label}，下一次命令将启动新会话]\n"
            ));
        }
        self.fm.toast = Some(ToastNotice {
            message: format!("终端 Shell：{label}"),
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

    pub(crate) fn restart_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
            self.clear_right_terminal_text_selection(id);
        }
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode != RightPanelMode::Terminal {
                return;
            }
            let term_id = format!("right-term-{}", tab.id);
            self.runtime.terminal_stop(&term_id);
            tab.term_running = false;
            tab.term_started = false;
            tab.term_exit_code = None;
            tab.term_history_idx = None;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
            tab.term_output
                .push_str("\n[终端已重启，下一次命令将启动新会话]\n");
        }
        cx.notify();
    }

    pub(crate) fn stop_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.fm.right_panel.active_tab().map(|tab| tab.id) {
            self.clear_right_terminal_text_selection(id);
        }
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode != RightPanelMode::Terminal {
                return;
            }
            let term_id = format!("right-term-{}", tab.id);
            self.runtime.terminal_stop(&term_id);
            tab.term_running = false;
            tab.term_started = false;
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
        let term_id = format!("right-term-{tab_id}");
        self.runtime.terminal_stop(&term_id);
        self.right_terminal_viewports.borrow_mut().remove(&tab_id);
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.term_running = false;
            tab.term_started = false;
            tab.term_snapshot = None;
            tab.term_viewport_cells = (0, 0);
        }
    }
}
