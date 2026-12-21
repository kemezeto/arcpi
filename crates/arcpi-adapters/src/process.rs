use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use arcpi_contract::{
    AgentCommand, AgentEvent, AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult,
    SessionId,
};

use crate::{AgentAdapter, ProtocolCodec};

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 通用子进程会话驱动（参数严格数组传递，绝不拼接 shell 字符串，见 specs/rust-core.md C5）。
pub struct ProcessSession {
    kind: AgentKind,
    session_id: SessionId,
    child: Child,
    stdin: ChildStdin,
    codec: Arc<Mutex<Box<dyn ProtocolCodec>>>,
    events_rx: Receiver<AgentEventEnvelope>,
}

impl ProcessSession {
    pub fn spawn(
        session_id: SessionId,
        codec: Box<dyn ProtocolCodec>,
        start_cmd: &AgentCommand,
    ) -> AppResult<Self> {
        let AgentCommand::StartSession { cwd, .. } = start_cmd else {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "spawn 必须传入 StartSession 指令",
            ));
        };
        if !cwd.is_dir() {
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                "工作目录不存在",
            ));
        }

        let kind = codec.kind();
        let (executable, args) = codec.build_spawn_args(start_cmd)?;
        let mut child = Command::new(&executable)
            .args(&args)
            .current_dir(cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::NotFound {
                    AppError::new(
                        AppErrorCode::ProfileExecNotFound,
                        format!("未找到可执行文件: {executable}"),
                    )
                } else {
                    AppError::new(
                        AppErrorCode::AdapterSpawnFailed,
                        format!("启动 {executable} 失败: {err}"),
                    )
                }
            })?;

        let stdin = child.stdin.take().ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterSpawnFailed, "无法接管子进程 stdin")
        })?;
        let stdout = child.stdout.take().ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterSpawnFailed, "无法接管子进程 stdout")
        })?;
        let stderr = child.stderr.take();

        let (tx, rx) = mpsc::channel();
        let codec_shared = Arc::new(Mutex::new(codec));
        let reader_codec = Arc::clone(&codec_shared);
        let reader_sid = session_id.clone();

        let stderr_buf: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        if let Some(err_stream) = stderr {
            let err_target = Arc::clone(&stderr_buf);
            thread::spawn(move || {
                let reader = BufReader::new(err_stream);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(mut buf) = err_target.lock() {
                        if buf.len() < 2048 {
                            buf.push_str(&line);
                            buf.push('\n');
                        }
                    }
                }
            });
        }

        let exit_tx = tx.clone();
        let exit_sid = session_id.clone();
        thread::spawn(move || {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let events = match reader_codec.lock() {
                    Ok(mut c) => c.parse_line(&line),
                    Err(_) => break,
                };
                for event in events {
                    send_event(&tx, &reader_sid, event);
                }
            }
            let summary = stderr_buf
                .lock()
                .ok()
                .map(|s| s.trim().to_owned())
                .filter(|s| !s.is_empty());
            send_event(
                &exit_tx,
                &exit_sid,
                AgentEvent::ProcessExited {
                    exit_code: None,
                    stderr_summary: summary,
                },
            );
        });

        let mut session = Self {
            kind,
            session_id,
            child,
            stdin,
            codec: codec_shared,
            events_rx: rx,
        };

        // 对需要握手帧的协议（如 Codex app-server initialize）立即发送初始帧
        let init_frames = session
            .codec
            .lock()
            .map_err(|_| AppError::new(AppErrorCode::AdapterProtocolError, "协议锁异常"))?
            .encode_command(start_cmd)?;
        for frame in init_frames {
            session.write_frame(&frame)?;
        }

        Ok(session)
    }

    pub fn try_recv_events(&self) -> Vec<AgentEventEnvelope> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events_rx.try_recv() {
            out.push(ev);
        }
        out
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub fn terminate(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn write_frame(&mut self, frame: &str) -> AppResult<()> {
        writeln!(self.stdin, "{frame}").map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("写入子进程 stdin 失败: {err}"),
            )
        })?;
        self.stdin.flush().map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("刷新子进程 stdin 失败: {err}"),
            )
        })
    }
}

fn send_event(tx: &Sender<AgentEventEnvelope>, session_id: &SessionId, event: AgentEvent) {
    let _ = tx.send(AgentEventEnvelope {
        session_id: session_id.clone(),
        received_at_ms: now_unix_ms(),
        event,
    });
}

impl AgentAdapter for ProcessSession {
    fn kind(&self) -> AgentKind {
        self.kind
    }

    fn send(&mut self, command: AgentCommand) -> AppResult<()> {
        if matches!(command, AgentCommand::StopSession { .. }) {
            self.terminate();
            return Ok(());
        }
        let frames = self
            .codec
            .lock()
            .map_err(|_| AppError::new(AppErrorCode::AdapterProtocolError, "协议锁异常"))?
            .encode_command(&command)?;
        for frame in frames {
            self.write_frame(&frame)?;
        }
        Ok(())
    }
}

impl Drop for ProcessSession {
    fn drop(&mut self) {
        self.terminate();
    }
}
