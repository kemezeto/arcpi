use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 启动握手超时时间：超时后终止进程并上报原因。
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(20);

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

/// 返回 Windows 下常见官方安装目录的候选回退列表（仅保留已存在且不重复的目录）。
#[cfg_attr(not(windows), allow(dead_code))]
pub fn windows_fallback_search_dirs() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        candidates.push(profile.join(".local").join("bin"));
        candidates.push(profile.join(".pi").join("agent").join("bin"));
    }
    if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        candidates.push(
            local_app_data
                .join("Programs")
                .join("OpenAI")
                .join("Codex")
                .join("bin"),
        );
    }
    if let Some(app_data) = std::env::var_os("APPDATA").map(PathBuf::from) {
        candidates.push(app_data.join("npm"));
    }
    if let Some(program_files) = std::env::var_os("ProgramFiles").map(PathBuf::from) {
        candidates.push(program_files.join("nodejs"));
    }
    let mut result = Vec::new();
    for dir in candidates {
        if dir.is_dir() && !result.iter().any(|existing: &PathBuf| existing == &dir) {
            result.push(dir);
        }
    }
    result
}

#[cfg_attr(not(windows), allow(dead_code))]
fn collect_windows_search_dirs(explicit_dir: Option<PathBuf>) -> Vec<PathBuf> {
    if let Some(dir) = explicit_dir {
        return vec![dir];
    }
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path_var| std::env::split_paths(&path_var).collect())
        .unwrap_or_default();
    for fallback in windows_fallback_search_dirs() {
        if !dirs.iter().any(|existing| existing == &fallback) {
            dirs.push(fallback);
        }
    }
    dirs
}

/// 在给定目录列表中解析可执行文件路径（优先匹配 npm 原生 `claude.exe`）。
pub fn resolve_executable_in_dirs(executable: &str, dirs: &[PathBuf]) -> String {
    let trimmed = executable.trim();
    let lower = trimmed.to_ascii_lowercase();
    let is_claude_alias = lower == "claude" || lower == "claude.cmd" || lower == "claude.ps1";
    if is_claude_alias {
        for dir in dirs {
            if let Some(native) = resolve_windows_claude_exe_in_dir(dir) {
                return native;
            }
            let direct = dir.join("claude.exe");
            if direct.is_file() {
                return direct.to_string_lossy().into_owned();
            }
        }
    }
    trimmed.to_owned()
}

/// 解析可执行文件路径；若传入 `"claude"` 且本机存在 npm 原生 `bin\claude.exe`，则直接返回其绝对路径。
/// 在 Windows 上若当前 `PATH` 未命中，会继续扫描官方常见安装目录以实现免重启发现。
pub fn resolve_executable(executable: &str) -> String {
    let trimmed = executable.trim();
    if cfg!(windows) {
        let explicit_dir = Path::new(trimmed)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf);
        let dirs = collect_windows_search_dirs(explicit_dir);
        return resolve_executable_in_dirs(trimmed, &dirs);
    }
    trimmed.to_owned()
}

#[cfg_attr(not(windows), allow(dead_code))]
fn resolve_windows_npm_entry_in_dirs(
    dir: &Path,
    all_dirs: &[PathBuf],
    stem: &str,
) -> Option<(String, String)> {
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
        "npm" => &["node_modules", "npm", "bin", "npm-cli.js"],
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
    } else if let Some(found) = all_dirs
        .iter()
        .map(|d| d.join("node.exe"))
        .find(|p| p.is_file())
    {
        found.to_string_lossy().into_owned()
    } else {
        "node".to_owned()
    };
    Some((program, script.to_string_lossy().into_owned()))
}

#[cfg_attr(not(windows), allow(dead_code))]
fn windows_executable_stem(executable: &str) -> String {
    let trimmed = executable.trim();
    let path = Path::new(trimmed);
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(trimmed)
        .to_ascii_lowercase()
}

/// 在给定目录列表中解析实际启动命令与数组参数（Windows npm 垫片直连 `node.exe`）。
pub fn resolve_command_in_dirs(
    executable: &str,
    args: &[String],
    dirs: &[PathBuf],
) -> (String, Vec<String>) {
    let trimmed = executable.trim();
    let stem = windows_executable_stem(trimmed);
    if matches!(stem.as_str(), "codex" | "pi" | "npm" | "node") {
        for dir in dirs {
            if let Some((program, script)) = resolve_windows_npm_entry_in_dirs(dir, dirs, &stem) {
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
    (resolve_executable_in_dirs(trimmed, dirs), args.to_vec())
}

/// 解析实际启动命令与参数。
///
/// Windows 上 npm 全局安装的 `codex` / `pi` / `npm` 是 `.cmd` 垫片，`CreateProcess` 无法直接执行；
/// 若在 `PATH` 或官方安装回退目录中找到对应 npm 包的 JS 入口，则改用本地 `node.exe` 直接运行脚本，
/// 既避免 `cmd.exe` 黑框与 shell 拼接，又保持数组传参且支持安装后免重启发现。
pub fn resolve_command(executable: &str, args: &[String]) -> (String, Vec<String>) {
    let trimmed = executable.trim();
    #[cfg(windows)]
    {
        let explicit_dir = Path::new(trimmed)
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .map(Path::to_path_buf);
        let dirs = collect_windows_search_dirs(explicit_dir);
        resolve_command_in_dirs(trimmed, args, &dirs)
    }
    #[cfg(not(windows))]
    {
        (resolve_executable(trimmed), args.to_vec())
    }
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
    job: Option<crate::job::ProcessJob>,
    stdin: ChildStdin,
    codec: Arc<Mutex<Box<dyn ProtocolCodec>>>,
    events_rx: Receiver<AgentEventEnvelope>,
    stderr_buf: Arc<Mutex<String>>,
    stdout_closed: Arc<AtomicBool>,
    exit_emitted: bool,
    /// 已观察到的子进程退出码（`None` 在外层表示尚未观察，`Some(None)` 表示无可读退出码）。
    exit_status: Option<Option<i32>>,
    spawned_at: Instant,
    handshake_timeout: Duration,
    handshake_timeout_emitted: bool,
}

/// 按字节读行并做 lossy UTF-8 解码；单行非法字节不会中止后续行读取。
fn read_lossy_lines<R: BufRead, F: FnMut(&str)>(mut reader: R, mut on_line: F) {
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let raw = String::from_utf8_lossy(&buf);
                let line = raw.trim_end_matches(['\r', '\n']);
                if !line.is_empty() {
                    on_line(line);
                }
            }
        }
    }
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
        let (executable, mut command) = if let Some((distro, posix_cwd)) = wsl_target {
            let default_bin = kind.default_executable();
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
        let (mut child, job) = crate::job::spawn_in_job(&mut command).map_err(|err| {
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
                read_lossy_lines(BufReader::new(err_stream), |line| {
                    if let Ok(mut buf) = err_target.lock() {
                        if buf.len() < 2048 {
                            buf.push_str(line);
                            buf.push('\n');
                        }
                    }
                });
            }))
        } else {
            None
        };

        let stdout_closed_reader = Arc::clone(&stdout_closed);
        thread::spawn(move || {
            read_lossy_lines(BufReader::new(stdout), |line| {
                let events = match reader_codec.lock() {
                    Ok(mut c) => c.parse_line(line),
                    Err(_) => return,
                };
                for event in events {
                    send_event(&tx, &reader_sid, event);
                }
            });
            if let Some(handle) = stderr_handle {
                let _ = handle.join();
            }
            stdout_closed_reader.store(true, Ordering::SeqCst);
        });

        let mut session = Self {
            kind,
            session_id,
            child,
            job,
            stdin,
            codec: codec_shared,
            events_rx: rx,
            stderr_buf,
            stdout_closed,
            exit_emitted: false,
            exit_status: None,
            spawned_at: Instant::now(),
            handshake_timeout: HANDSHAKE_TIMEOUT,
            handshake_timeout_emitted: false,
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
        if !self.exit_emitted
            && !self.handshake_timeout_emitted
            && self.spawned_at.elapsed() >= self.handshake_timeout
        {
            let complete = self
                .codec
                .lock()
                .map(|codec| codec.handshake_complete())
                .unwrap_or(true);
            if !complete {
                self.handshake_timeout_emitted = true;
                self.terminate();
                self.exit_emitted = true;
                out.push(AgentEventEnvelope {
                    session_id: self.session_id.clone(),
                    received_at_ms: now_unix_ms(),
                    event: AgentEvent::ProcessExited {
                        exit_code: None,
                        stderr_summary: Some(format!(
                            "启动握手超时（{}s），已终止进程",
                            self.handshake_timeout.as_secs()
                        )),
                    },
                });
                return out;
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
        if self.exit_status.is_some() {
            return;
        }
        if let Ok(Some(status)) = self.child.try_wait() {
            self.exit_status = Some(status.code());
            return;
        }
        if let Some(job) = self.job.as_mut() {
            job.terminate();
            if let Ok(Some(status)) = self.child.try_wait() {
                self.exit_status = Some(status.code());
                return;
            }
        }
        crate::wsl::kill_process_tree(&mut self.child);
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
            prompt_suggestions: false,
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
            prompt_suggestions: false,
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

    #[test]
    fn lossy_line_reader_continues_past_invalid_utf8() {
        let bytes = b"\xff\xfe bad\n{\"ok\":true}\n\nlast";
        let mut lines = Vec::new();
        read_lossy_lines(std::io::Cursor::new(&bytes[..]), |line| {
            lines.push(line.to_owned());
        });
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("bad"));
        assert_eq!(lines[1], "{\"ok\":true}");
        assert_eq!(lines[2], "last");
    }

    struct NeverHandshakeCodec;

    impl ProtocolCodec for NeverHandshakeCodec {
        fn kind(&self) -> AgentKind {
            AgentKind::Claude
        }

        fn build_spawn_args(&self, _cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
            #[cfg(windows)]
            {
                Ok((
                    "cmd".to_owned(),
                    vec![
                        "/C".to_owned(),
                        "ping".to_owned(),
                        "-n".to_owned(),
                        "30".to_owned(),
                        "127.0.0.1".to_owned(),
                    ],
                ))
            }
            #[cfg(not(windows))]
            {
                Ok((
                    "sh".to_owned(),
                    vec!["-c".to_owned(), "sleep 30".to_owned()],
                ))
            }
        }

        fn encode_command(&mut self, _cmd: &AgentCommand) -> AppResult<Vec<String>> {
            Ok(Vec::new())
        }

        fn parse_line(&mut self, _line: &str) -> Vec<AgentEvent> {
            Vec::new()
        }

        fn handshake_complete(&self) -> bool {
            false
        }
    }

    #[test]
    fn handshake_timeout_terminates_stuck_process() {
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
            prompt_suggestions: false,
        };
        let mut session =
            ProcessSession::spawn(session_id, Box::new(NeverHandshakeCodec), &start_cmd)
                .expect("spawn stuck process");
        session.handshake_timeout = Duration::from_millis(120);

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut timeout_reason = None;
        while Instant::now() < deadline {
            for envelope in session.try_recv_events() {
                if let AgentEvent::ProcessExited {
                    stderr_summary: Some(reason),
                    ..
                } = envelope.event
                {
                    if reason.contains("握手超时") {
                        timeout_reason = Some(reason);
                    }
                }
            }
            if timeout_reason.is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(
            timeout_reason.is_some(),
            "expected handshake timeout reason"
        );
        assert!(!session.is_running());
    }

    #[test]
    fn fallback_dirs_resolve_claude_codex_pi_and_npm_without_path() {
        let root = std::env::temp_dir().join(format!(
            "arcpi-fallback-resolve-{}",
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        let local_bin = root.join("local_bin");
        let codex_bin = root.join("codex_bin");
        let npm_dir = root.join("npm_dir");
        let node_dir = root.join("node_dir");
        std::fs::create_dir_all(&local_bin).expect("local_bin");
        std::fs::create_dir_all(&codex_bin).expect("codex_bin");
        std::fs::create_dir_all(npm_dir.join("node_modules/@openai/codex/bin"))
            .expect("codex js dir");
        std::fs::create_dir_all(
            npm_dir.join("node_modules/@earendil-works/pi-coding-agent/dist/bundle"),
        )
        .expect("pi js dir");
        std::fs::create_dir_all(node_dir.join("node_modules/npm/bin")).expect("npm js dir");

        let claude_exe = local_bin.join("claude.exe");
        let codex_exe = codex_bin.join("codex.exe");
        let codex_js = npm_dir
            .join("node_modules")
            .join("@openai")
            .join("codex")
            .join("bin")
            .join("codex.js");
        let pi_js = npm_dir
            .join("node_modules")
            .join("@earendil-works")
            .join("pi-coding-agent")
            .join("dist")
            .join("bundle")
            .join("cli.js");
        let npm_js = node_dir
            .join("node_modules")
            .join("npm")
            .join("bin")
            .join("npm-cli.js");
        let node_exe = node_dir.join("node.exe");

        std::fs::write(&claude_exe, b"").expect("claude.exe");
        std::fs::write(&codex_exe, b"").expect("codex.exe");
        std::fs::write(&codex_js, b"").expect("codex.js");
        std::fs::write(&pi_js, b"").expect("pi cli.js");
        std::fs::write(&npm_js, b"").expect("npm-cli.js");
        std::fs::write(&node_exe, b"").expect("node.exe");

        let dirs = vec![local_bin, codex_bin, npm_dir, node_dir];

        assert_eq!(
            resolve_executable_in_dirs("claude", &dirs),
            claude_exe.to_string_lossy()
        );
        let (codex_prog, codex_args) =
            resolve_command_in_dirs("codex", &["--version".to_owned()], &dirs);
        assert_eq!(codex_prog, codex_exe.to_string_lossy());
        assert_eq!(codex_args, vec!["--version"]);

        let (pi_prog, pi_args) = resolve_command_in_dirs("pi", &["--mode".to_owned()], &dirs);
        assert_eq!(pi_prog, node_exe.to_string_lossy());
        assert_eq!(pi_args[0], pi_js.to_string_lossy());
        assert_eq!(pi_args[1], "--mode");

        let (npm_prog, npm_args) = resolve_command_in_dirs("npm", &["--version".to_owned()], &dirs);
        assert_eq!(npm_prog, node_exe.to_string_lossy());
        assert_eq!(npm_args[0], npm_js.to_string_lossy());
        assert_eq!(npm_args[1], "--version");

        let _ = std::fs::remove_dir_all(&root);
    }
}
