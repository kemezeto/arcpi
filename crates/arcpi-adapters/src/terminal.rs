use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use arcpi_contract::{AppError, AppErrorCode, AppResult};

/// 进程级终端会话（右侧拓展栏「终端」使用）：持久 shell 子进程 + 异步输出通道。
pub struct TerminalSession {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    closed: Arc<AtomicBool>,
}

impl TerminalSession {
    pub fn spawn(cwd: Option<&str>) -> AppResult<Self> {
        #[cfg(windows)]
        let mut command = {
            let mut cmd = Command::new("cmd.exe");
            cmd.args(["/Q", "/K", "chcp 65001 >nul"]);
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(0x0800_0000);
            cmd
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut cmd = Command::new("sh");
            cmd.arg("-i");
            cmd
        };
        if let Some(dir) = cwd.filter(|dir| !dir.trim().is_empty() && Path::new(dir).is_dir()) {
            command.current_dir(dir);
        }
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("启动终端失败: {err}"),
            )
        })?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| AppError::new(AppErrorCode::AdapterSpawnFailed, "终端 stdin 不可用"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| AppError::new(AppErrorCode::AdapterSpawnFailed, "终端 stdout 不可用"))?;
        let stderr = child
            .stderr
            .take()
            .ok_or_else(|| AppError::new(AppErrorCode::AdapterSpawnFailed, "终端 stderr 不可用"))?;
        let (tx, rx) = mpsc::channel::<Vec<u8>>();
        let readers = Arc::new(AtomicUsize::new(2));
        let closed = Arc::new(AtomicBool::new(false));
        for mut stream in [Box::new(stdout) as Box<dyn Read + Send>, Box::new(stderr)] {
            let tx = tx.clone();
            let readers = Arc::clone(&readers);
            let closed = Arc::clone(&closed);
            thread::spawn(move || {
                let mut buf = [0u8; 4096];
                loop {
                    match stream.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => {
                            if tx.send(buf[..n].to_vec()).is_err() {
                                break;
                            }
                        }
                    }
                }
                if readers.fetch_sub(1, Ordering::SeqCst) == 1 {
                    closed.store(true, Ordering::SeqCst);
                }
            });
        }
        Ok(Self {
            child,
            stdin,
            rx,
            pending: Vec::new(),
            closed,
        })
    }

    pub fn send_line(&mut self, line: &str) -> AppResult<()> {
        let payload = format!("{line}\r\n");
        self.stdin.write_all(payload.as_bytes()).map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("写入终端失败: {err}"),
            )
        })?;
        self.stdin.flush().map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("刷新终端输入失败: {err}"),
            )
        })
    }

    pub fn drain_output(&mut self) -> String {
        let mut out = String::new();
        while let Ok(chunk) = self.rx.try_recv() {
            out.push_str(&decode_utf8_stream(&mut self.pending, &chunk));
        }
        out
    }

    pub fn is_running(&mut self) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.closed.store(true, Ordering::SeqCst);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.closed.store(true, Ordering::SeqCst);
    }
}

/// 流式 UTF-8 解码：保留跨 chunk 的不完整多字节序列，非法字节以替换字符输出。
pub fn decode_utf8_stream(pending: &mut Vec<u8>, chunk: &[u8]) -> String {
    pending.extend_from_slice(chunk);
    let mut out = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(text) => {
                out.push_str(text);
                pending.clear();
                break;
            }
            Err(err) => {
                let valid = err.valid_up_to();
                if valid > 0 {
                    if let Ok(text) = std::str::from_utf8(&pending[..valid]) {
                        out.push_str(text);
                    }
                    pending.drain(..valid);
                }
                match err.error_len() {
                    Some(len) => {
                        out.push('\u{FFFD}');
                        pending.drain(..len.min(pending.len()));
                    }
                    None => break,
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_decoder_handles_split_multibyte_chars() {
        let mut pending = Vec::new();
        let text = "中文输出";
        let bytes = text.as_bytes();
        let first = decode_utf8_stream(&mut pending, &bytes[..4]);
        let second = decode_utf8_stream(&mut pending, &bytes[4..]);
        assert_eq!(format!("{first}{second}"), text);
        assert!(pending.is_empty());
    }

    #[test]
    fn terminal_runs_command_and_reads_output() {
        let mut session = TerminalSession::spawn(None).expect("spawn terminal");
        session.send_line("echo arcpi_terminal_ok").expect("send");
        let mut output = String::new();
        for _ in 0..80 {
            output.push_str(&session.drain_output());
            if output.contains("arcpi_terminal_ok") {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            output.contains("arcpi_terminal_ok"),
            "terminal output missing marker: {output:?}"
        );
        session.terminate();
    }
}
