//! `shell.rs` 拆分模块：terminal_ops（由 ADR-012 记录）。

use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::shell::ArcPiShell;
use crate::terminal_text::resolve_cd_command;
use gpui::{ClipboardItem, Context};

impl ArcPiShell {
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
        let term_id = format!("right-term-{tab_id}");
        let shell_name = self.fm.settings.terminal_shell.clone();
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

    pub(crate) fn copy_active_right_terminal_output(&mut self, cx: &mut Context<Self>) {
        let output = self
            .fm
            .right_panel
            .active_tab()
            .filter(|tab| tab.mode == RightPanelMode::Terminal)
            .map(|tab| tab.term_output.clone())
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

    pub(crate) fn clear_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode == RightPanelMode::Terminal {
                tab.term_output.clear();
                tab.term_input.clear();
                tab.term_search.clear();
                tab.term_search_focused = false;
            }
        }
        self.fm.toast = Some(ToastNotice {
            message: "已清空终端输出（不影响正在运行的命令）".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn restart_active_right_terminal(&mut self, cx: &mut Context<Self>) {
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
            tab.term_output
                .push_str("\n[终端已重启，下一次命令将启动新会话]\n");
        }
        cx.notify();
    }

    pub(crate) fn stop_active_right_terminal(&mut self, cx: &mut Context<Self>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.mode != RightPanelMode::Terminal {
                return;
            }
            let term_id = format!("right-term-{}", tab.id);
            self.runtime.terminal_stop(&term_id);
            tab.term_running = false;
            tab.term_started = false;
            tab.term_exit_code = None;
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
        if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|t| t.id == tab_id) {
            tab.term_running = false;
            tab.term_started = false;
        }
    }
}
