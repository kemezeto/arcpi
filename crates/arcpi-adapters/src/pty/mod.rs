//! 原生交互式伪终端会话（ConPTY + 自写纯 Rust VT500 仿真网格 + 后台读取线程）。

mod conpty;
pub mod term;
mod vt;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;

use arcpi_contract::{AppResult, TerminalScreenSnapshot};

use self::conpty::{spawn_conpty, ConPty};
pub use self::term::TerminalGrid;

/// 完整的交互式 PTY 终端会话（供 `arcpi-app` 桥接给 `arcpi-ui::SessionRuntime`）。
pub struct PtyTerminalSession {
    pty: ConPty,
    grid: Arc<Mutex<TerminalGrid>>,
    plain_rx: Receiver<Vec<u8>>,
    pending_utf8: Vec<u8>,
    closed: Arc<AtomicBool>,
    exit_code: Option<i32>,
    is_wsl: bool,
}

impl PtyTerminalSession {
    /// 启动交互式 ConPTY 终端并在后台线程持续解析 VT 序列。
    pub fn spawn(cwd: Option<&str>, shell: &str, cols: u16, rows: u16) -> AppResult<Self> {
        let cols = cols.max(2);
        let rows = rows.max(1);
        let (pty, mut reader, is_wsl) = spawn_conpty(cwd, shell, cols, rows)?;
        let grid = Arc::new(Mutex::new(TerminalGrid::new(cols, rows)));
        let closed = Arc::new(AtomicBool::new(false));
        let (plain_tx, plain_rx) = mpsc::channel::<Vec<u8>>();

        let grid_bg = Arc::clone(&grid);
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
                let replies = if let Ok(mut guard) = grid_bg.lock() {
                    guard.feed(chunk);
                    guard.take_replies()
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
            grid,
            plain_rx,
            pending_utf8: Vec::new(),
            closed,
            exit_code: None,
            is_wsl,
        })
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> AppResult<()> {
        if let Ok(mut guard) = self.grid.lock() {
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
        if let Ok(mut guard) = self.grid.lock() {
            guard.resize(cols, rows);
        }
        self.pty.resize(cols, rows)
    }

    pub fn scroll(&mut self, delta: isize) {
        if let Ok(mut guard) = self.grid.lock() {
            guard.scroll_lines(delta);
        }
    }

    pub fn snapshot(&self) -> TerminalScreenSnapshot {
        self.grid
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

    #[test]
    fn build_pty_command_supports_cmd_powershell_and_wsl() {
        let (cmd, _, is_wsl) = build_pty_command(None, "cmd");
        assert!(!is_wsl);
        assert!(cmd.contains("cmd.exe"));

        let (ps, _, is_wsl) = build_pty_command(None, "powershell");
        assert!(!is_wsl);
        assert!(ps.contains("powershell.exe"));

        if cfg!(windows) {
            let (wsl, cwd, is_wsl) =
                build_pty_command(Some(r"\\wsl.localhost\Ubuntu\home\dev"), "cmd");
            assert!(is_wsl);
            assert!(cwd.is_none());
            assert!(wsl.contains("Ubuntu"));
            assert!(wsl.contains("/home/dev"));
        }
    }
}
