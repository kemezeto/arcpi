use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 在 Windows 上解析 npm 包装的 `claude.cmd` 同级原生 `claude.exe`，避免 `cmd.exe` 黑框与参数转义。
pub fn resolve_windows_claude_exe_in_dir(dir: &Path) -> Option<String> {
    let candidate = dir
        .join("node_modules")
        .join("@anthropic-ai")
        .join("claude-code")
        .join("bin")
        .join("claude.exe");
    candidate
        .is_file()
        .then(|| candidate.to_string_lossy().into_owned())
}

/// 解析可执行文件路径；若传入 `"claude"` 且本机存在 npm 原生 `bin\claude.exe`，则直接返回其绝对路径。
pub fn resolve_executable(executable: &str) -> String {
    let trimmed = executable.trim();
    if cfg!(windows) {
        let lower = trimmed.to_ascii_lowercase();
        let is_claude_alias = lower == "claude" || lower == "claude.cmd" || lower == "claude.ps1";
        if is_claude_alias {
            if let Some(path_var) = std::env::var_os("PATH") {
                for dir in std::env::split_paths(&path_var) {
                    if let Some(native) = resolve_windows_claude_exe_in_dir(&dir) {
                        return native;
                    }
                    let direct = dir.join("claude.exe");
                    if direct.is_file() {
                        return direct.to_string_lossy().into_owned();
                    }
                }
            }
        }
    }
    trimmed.to_owned()
}

#[cfg(windows)]
fn resolve_windows_npm_entry(dir: &Path, stem: &str) -> Option<(String, String)> {
    let relative: &[&str] = match stem {
        "codex" => &["node_modules", "@openai", "codex", "bin", "codex.js"],
        "pi" => &[
            "node_modules",
            "@earendil-works",
            "pi-coding-agent",
            "dist",
            "bundle",
            "cli.js",
        ],
        _ => return None,
    };
    let mut script = dir.to_path_buf();
    for part in relative {
        script.push(part);
    }
    if !script.is_file() {
        return None;
    }
    let local_node = dir.join("node.exe");
    let program = if local_node.is_file() {
        local_node.to_string_lossy().into_owned()
    } else {
        "node".to_owned()
    };
    Some((program, script.to_string_lossy().into_owned()))
}

#[cfg(windows)]
fn windows_executable_stem(executable: &str) -> String {
    let trimmed = executable.trim();
    let path = Path::new(trimmed);
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

/// 解析实际启动命令与参数。
///
/// Windows 上 npm 全局安装的 `codex` / `pi` 是 `.cmd` 垫片，`CreateProcess` 无法直接执行；
/// 若在可执行文件同目录（PATH 中的 node 安装目录）找到对应 npm 包的 JS 入口，则改用
/// 本地 `node.exe` 直接运行脚本，既避免 `cmd.exe` 黑框与 shell 拼接，又保持数组传参。
pub fn resolve_command(executable: &str, args: &[String]) -> (String, Vec<String>) {
    let trimmed = executable.trim();
    #[cfg(windows)]
    {
        let stem = windows_executable_stem(trimmed);
        if matches!(stem.as_str(), "codex" | "pi") {
            let explicit_dir = Path::new(trimmed)
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .map(Path::to_path_buf);
            let dirs: Vec<PathBuf> = match explicit_dir {
                Some(dir) => vec![dir],
                None => std::env::var_os("PATH")
                    .map(|path_var| std::env::split_paths(&path_var).collect())
                    .unwrap_or_default(),
            };
            for dir in dirs {
                if let Some((program, script)) = resolve_windows_npm_entry(&dir, &stem) {
                    let mut full_args = Vec::with_capacity(args.len() + 1);
                    full_args.push(script);
                    full_args.extend(args.iter().cloned());
                    return (program, full_args);
                }
                let direct = dir.join(format!("{stem}.exe"));
                if direct.is_file() {
                    return (direct.to_string_lossy().into_owned(), args.to_vec());
                }
            }
        }
    }
    let _ = trimmed;
    (resolve_executable(executable), args.to_vec())
}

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
    stderr_buf: Arc<Mutex<String>>,
    stdout_closed: Arc<AtomicBool>,
    exit_emitted: bool,
    /// 已观察到的子进程退出码（`None` 在外层表示尚未观察，`Some(None)` 表示无可读退出码）。
    exit_status: Option<Option<i32>>,
    is_wsl: bool,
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
        let cwd_str = cwd.to_string_lossy();
        let wsl_target = if cfg!(windows) {
            arcpi_contract::wsl_target_for_path(&cwd_str)
        } else {
            None
        };
        if wsl_target.is_none() && !cwd.is_dir() {
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                "工作目录不存在",
            ));
        }

        let kind = codec.kind();
        let (raw_exec, args) = codec.build_spawn_args(start_cmd)?;
        let spawn_env = codec.spawn_env();
        let is_wsl = wsl_target.is_some();
        let (executable, mut command) = if let Some((distro, posix_cwd)) = wsl_target {
            let default_bin = match kind {
                AgentKind::Claude => "claude",
                AgentKind::Codex => "codex",
                AgentKind::Pi => "pi",
            };
            let wsl_bin = crate::wsl::normalize_wsl_agent_executable(&raw_exec, default_bin);
            let wsl_exe = crate::wsl::resolve_wsl_executable();
            let wsl_args =
                crate::wsl::wsl_exec_agent_args(&distro, Some(&posix_cwd), &wsl_bin, &args);
            let mut cmd = Command::new(&wsl_exe);
            cmd.args(&wsl_args)
                .env("WSL_UTF8", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            (format!("wsl:{distro}:{wsl_bin}"), cmd)
        } else {
            let (program, full_args) = resolve_command(&raw_exec, &args);
            let mut cmd = Command::new(&program);
            cmd.args(&full_args)
                .current_dir(cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            (program, cmd)
        };
        for (key, value) in spawn_env {
            command.env(key, value);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt as _;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command.spawn().map_err(|err| {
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
        let stdout_closed = Arc::new(AtomicBool::new(false));
        let stderr_handle = if let Some(err_stream) = stderr {
            let err_target = Arc::clone(&stderr_buf);
            Some(thread::spawn(move || {
                let reader = BufReader::new(err_stream);
                for line in reader.lines().map_while(Result::ok) {
                    if let Ok(mut buf) = err_target.lock() {
                        if buf.len() < 2048 {
                            buf.push_str(&line);
                            buf.push('\n');
                        }
                    }
                }
            }))
        } else {
            None
        };

        let stdout_closed_reader = Arc::clone(&stdout_closed);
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
            if let Some(handle) = stderr_handle {
                let _ = handle.join();
            }
            stdout_closed_reader.store(true, Ordering::SeqCst);
        });

        let mut session = Self {
            kind,
            session_id,
            child,
            stdin,
            codec: codec_shared,
            events_rx: rx,
            stderr_buf,
            stdout_closed,
            exit_emitted: false,
            exit_status: None,
            is_wsl,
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

    pub fn try_recv_events(&mut self) -> Vec<AgentEventEnvelope> {
        let mut out = Vec::new();
        while let Ok(ev) = self.events_rx.try_recv() {
            out.push(ev);
        }
        let pending_frames = self
            .codec
            .lock()
            .map(|mut codec| codec.take_pending_frames())
            .unwrap_or_default();
        for frame in pending_frames {
            if let Err(err) = self.write_frame(&frame) {
                tracing::warn!(error = %err.message, "flush pending adapter frame failed");
            }
        }
        if !self.exit_emitted && self.stdout_closed.load(Ordering::SeqCst) {
            if self.exit_status.is_none() {
                self.exit_status = match self.child.try_wait() {
                    Ok(Some(status)) => Some(status.code()),
                    Ok(None) => None,
                    Err(_) => Some(None),
                };
            }
            if let Some(exit_code) = self.exit_status {
                let stderr_summary = self
                    .stderr_buf
                    .lock()
                    .ok()
                    .map(|s| s.trim().to_owned())
                    .filter(|s| !s.is_empty());
                out.push(AgentEventEnvelope {
                    session_id: self.session_id.clone(),
                    received_at_ms: now_unix_ms(),
                    event: AgentEvent::ProcessExited {
                        exit_code,
                        stderr_summary,
                    },
                });
                self.exit_emitted = true;
            }
        }
        out
    }

    /// 进程是否仍在运行；同时缓存观察到的退出码，供后续 `ProcessExited` 事件复用。
    pub fn is_running(&mut self) -> bool {
        if self.exit_emitted || self.exit_status.is_some() {
            return false;
        }
        match self.child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                self.exit_status = Some(status.code());
                false
            }
            Err(_) => {
                self.exit_status = Some(None);
                false
            }
        }
    }

    pub fn session_id(&self) -> &SessionId {
        &self.session_id
    }

    pub fn terminate(&mut self) {
        if self.is_wsl {
            crate::wsl::kill_process_tree(&mut self.child);
        } else {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn resolve_windows_claude_exe_finds_native_npm_binary() {
        let tmp = std::env::temp_dir().join(format!("arcpi-claude-res-{}", std::process::id()));
        let bin_dir = tmp
            .join("node_modules")
            .join("@anthropic-ai")
            .join("claude-code")
            .join("bin");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&bin_dir).expect("create fake npm bin dir");
        let exe = bin_dir.join("claude.exe");
        std::fs::write(&exe, b"").expect("create fake claude.exe");

        let resolved = resolve_windows_claude_exe_in_dir(&tmp).expect("should find native exe");
        assert!(resolved.ends_with("claude.exe"));

        let _ = std::fs::remove_dir_all(&tmp);
        assert!(resolve_windows_claude_exe_in_dir(&tmp).is_none());
    }

    struct ExitCodeCodec;

    impl ProtocolCodec for ExitCodeCodec {
        fn kind(&self) -> AgentKind {
            AgentKind::Claude
        }

        fn build_spawn_args(&self, _cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
            #[cfg(windows)]
            {
                Ok((
                    "cmd".to_owned(),
                    vec!["/C".to_owned(), "exit".to_owned(), "3".to_owned()],
                ))
            }
            #[cfg(not(windows))]
            {
                Ok(("sh".to_owned(), vec!["-c".to_owned(), "exit 3".to_owned()]))
            }
        }

        fn encode_command(&mut self, _cmd: &AgentCommand) -> AppResult<Vec<String>> {
            Ok(Vec::new())
        }

        fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
            Vec::new()
        }
    }

    #[cfg(windows)]
    #[test]
    fn resolve_windows_npm_shim_uses_local_node_and_js_entry() {
        let tmp = std::env::temp_dir().join(format!("arcpi-npm-res-{}", std::process::id()));
        let codex_dir = tmp
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin");
        let pi_dir = tmp
            .join("node_modules")
            .join("@earendil-works")
            .join("pi-coding-agent")
            .join("dist")
            .join("bundle");
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&codex_dir).expect("create codex dir");
        std::fs::create_dir_all(&pi_dir).expect("create pi dir");
        std::fs::write(tmp.join("node.exe"), b"").expect("fake node");
        std::fs::write(codex_dir.join("codex.js"), b"").expect("fake codex.js");
        std::fs::write(pi_dir.join("cli.js"), b"").expect("fake cli.js");
        let shim = tmp.join("codex.cmd");

        let args = vec!["app-server".to_owned(), "--stdio".to_owned()];
        let (program, full) = resolve_command(shim.to_string_lossy().as_ref(), &args);
        assert!(program.ends_with("node.exe"));
        assert!(full[0].ends_with("codex.js"));
        assert_eq!(&full[1..], args.as_slice());

        let pi_shim = tmp.join("pi.cmd");
        let (program, full) = resolve_command(
            pi_shim.to_string_lossy().as_ref(),
            &["--mode".to_owned(), "rpc".to_owned()],
        );
        assert!(program.ends_with("node.exe"));
        assert!(full[0].ends_with("cli.js"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn process_exited_reports_real_exit_code() {
        let cwd = std::env::current_dir().expect("cwd");
        let session_id = SessionId::new_v7();
        let start_cmd = AgentCommand::StartSession {
            session_id: session_id.clone(),
            cwd,
            executable: "ignored".to_owned(),
            model: None,
            permission_mode: arcpi_contract::PermissionMode::Manual,
            extra_args: Vec::new(),
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
        };
        let mut session = ProcessSession::spawn(session_id, Box::new(ExitCodeCodec), &start_cmd)
            .expect("spawn short-lived process");

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut exit_code = None;
        while Instant::now() < deadline {
            for envelope in session.try_recv_events() {
                if let AgentEvent::ProcessExited {
                    exit_code: code, ..
                } = envelope.event
                {
                    exit_code = Some(code);
                }
            }
            if exit_code.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(exit_code, Some(Some(3)));
    }

    #[test]
    fn is_running_caches_exit_and_process_exited_still_reports_code() {
        let cwd = std::env::current_dir().expect("cwd");
        let session_id = SessionId::new_v7();
        let start_cmd = AgentCommand::StartSession {
            session_id: session_id.clone(),
            cwd,
            executable: "ignored".to_owned(),
            model: None,
            permission_mode: arcpi_contract::PermissionMode::Manual,
            extra_args: Vec::new(),
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
        };
        let mut session = ProcessSession::spawn(session_id, Box::new(ExitCodeCodec), &start_cmd)
            .expect("spawn short-lived process");

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && session.is_running() {
            thread::sleep(Duration::from_millis(20));
        }
        assert!(!session.is_running(), "process should have exited");

        let mut exit_code = None;
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            for envelope in session.try_recv_events() {
                if let AgentEvent::ProcessExited {
                    exit_code: code, ..
                } = envelope.event
                {
                    exit_code = Some(code);
                }
            }
            if exit_code.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(exit_code, Some(Some(3)));
    }
}
