use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use arcpi_contract::{AppError, AppErrorCode, AppResult, TerminalShell};

/// 进程级终端会话（右侧拓展栏「终端」使用）：持久 shell 子进程 + 异步输出通道。
pub struct TerminalSession {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Vec<u8>>,
    pending: Vec<u8>,
    closed: Arc<AtomicBool>,
    exit_code: Option<i32>,
    is_wsl: bool,
}

/// 在 Windows `PATH` 中查找 `pwsh.exe`；未找到返回 `None`。
pub fn resolve_pwsh_program() -> Option<String> {
    #[cfg(windows)]
    {
        let path = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path) {
            let candidate = dir.join("pwsh.exe");
            if candidate.is_file() {
                return Some(candidate.to_string_lossy().into_owned());
            }
        }
    }
    None
}

/// 规范化终端 shell 名称；未知值回退到 PowerShell，避免任意可执行文件注入。
pub fn normalize_shell_name(raw: &str) -> &'static str {
    match TerminalShell::parse(raw) {
        TerminalShell::Cmd => "cmd",
        TerminalShell::GitBash | TerminalShell::Msys2Bash => "bash",
        TerminalShell::Nu => "nu",
        TerminalShell::PowerShell
        | TerminalShell::Pwsh
        | TerminalShell::Wsl(_)
        | TerminalShell::Unix(_) => "powershell",
    }
}

fn find_in_path(program: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

/// 探测本机 Git Bash 的 `bash.exe`（常见安装路径优先，其次 PATH）。
pub fn resolve_git_bash_program() -> Option<String> {
    let mut candidates = Vec::new();
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        candidates.push(Path::new(&pf).join("Git").join("bin").join("bash.exe"));
        candidates.push(
            Path::new(&pf)
                .join("Git")
                .join("usr")
                .join("bin")
                .join("bash.exe"),
        );
    }
    if let Some(pf86) = std::env::var_os("ProgramFiles(x86)") {
        candidates.push(Path::new(&pf86).join("Git").join("bin").join("bash.exe"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        candidates.push(
            Path::new(&local)
                .join("Programs")
                .join("Git")
                .join("bin")
                .join("bash.exe"),
        );
    }
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
        .or_else(|| find_in_path("bash.exe"))
        .or_else(|| find_in_path("bash"))
}

/// 探测本机 MSYS2 的 `usr/bin/bash.exe`。
pub fn resolve_msys2_bash_program() -> Option<String> {
    let mut roots = Vec::new();
    if let Some(system_drive) = std::env::var_os("SystemDrive") {
        roots.push(Path::new(&system_drive).join("msys64"));
        roots.push(Path::new(&system_drive).join("tools").join("msys64"));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        roots.push(
            Path::new(&profile)
                .join("scoop")
                .join("apps")
                .join("msys2")
                .join("current"),
        );
    }
    for root in ["C:\\msys64", "C:\\tools\\msys64"] {
        roots.push(Path::new(root).to_path_buf());
    }
    roots
        .into_iter()
        .map(|root| root.join("usr").join("bin").join("bash.exe"))
        .find(|path| path.is_file())
        .map(|path| path.to_string_lossy().into_owned())
}

/// 探测本机 Nushell 可执行文件。
pub fn resolve_nu_program() -> Option<String> {
    find_in_path("nu.exe").or_else(|| find_in_path("nu"))
}

impl TerminalSession {
    pub fn spawn(cwd: Option<&str>) -> AppResult<Self> {
        Self::spawn_with_shell(cwd, "powershell")
    }

    /// 按配置启动持久 shell：`cmd` / `powershell` / `pwsh` / `wsl:<distro>`；
    /// 若 `cwd` 指向本机 WSL UNC 路径则自动进入对应发行版 `sh`。
    pub fn spawn_with_shell(cwd: Option<&str>, shell: &str) -> AppResult<Self> {
        let shell_spec = TerminalShell::parse(shell);
        let wsl_target = if cfg!(windows) {
            cwd.and_then(arcpi_contract::wsl_target_for_path)
        } else {
            None
        };
        let is_wsl = wsl_target.is_some() || shell_spec.is_wsl();
        #[cfg(windows)]
        let mut command = if let Some((distro, posix_cwd)) = wsl_target {
            use std::os::windows::process::CommandExt as _;
            let wsl_exe = crate::wsl::resolve_wsl_executable();
            let wsl_args = crate::wsl::wsl_exec_args(
                &distro,
                Some(&posix_cwd),
                &["sh".to_owned(), "-s".to_owned()],
            );
            let mut cmd = Command::new(wsl_exe);
            cmd.args(wsl_args).env("WSL_UTF8", "1");
            cmd.creation_flags(0x0800_0000);
            cmd
        } else if let TerminalShell::Wsl(distro) = &shell_spec {
            use std::os::windows::process::CommandExt as _;
            let wsl_exe = crate::wsl::resolve_wsl_executable();
            let wsl_args =
                crate::wsl::wsl_exec_args(distro, None, &["sh".to_owned(), "-s".to_owned()]);
            let mut cmd = Command::new(wsl_exe);
            cmd.args(wsl_args).env("WSL_UTF8", "1");
            cmd.creation_flags(0x0800_0000);
            cmd
        } else if matches!(
            &shell_spec,
            TerminalShell::GitBash | TerminalShell::Msys2Bash
        ) {
            use std::os::windows::process::CommandExt as _;
            let program = if shell_spec == TerminalShell::GitBash {
                resolve_git_bash_program().unwrap_or_else(|| "bash.exe".to_owned())
            } else {
                resolve_msys2_bash_program().unwrap_or_else(|| "bash.exe".to_owned())
            };
            let mut cmd = Command::new(program);
            cmd.args(["--login", "-i"]);
            cmd.creation_flags(0x0800_0000);
            cmd
        } else if shell_spec == TerminalShell::Nu {
            use std::os::windows::process::CommandExt as _;
            let program = resolve_nu_program().unwrap_or_else(|| "nu.exe".to_owned());
            let mut cmd = Command::new(program);
            cmd.creation_flags(0x0800_0000);
            cmd
        } else if let TerminalShell::Unix(name) = &shell_spec {
            use std::os::windows::process::CommandExt as _;
            let wsl_exe = crate::wsl::resolve_wsl_executable();
            let mut cmd = Command::new(wsl_exe);
            cmd.args(["-e", name]);
            cmd.env("WSL_UTF8", "1");
            cmd.creation_flags(0x0800_0000);
            cmd
        } else if matches!(&shell_spec, TerminalShell::PowerShell | TerminalShell::Pwsh) {
            use std::os::windows::process::CommandExt as _;
            let program = match &shell_spec {
                TerminalShell::Pwsh => {
                    resolve_pwsh_program().unwrap_or_else(|| "pwsh.exe".to_owned())
                }
                _ => resolve_pwsh_program().unwrap_or_else(|| "powershell.exe".to_owned()),
            };
            let mut cmd = Command::new(program);
            cmd.args([
                "-NoLogo",
                "-NoProfile",
                "-NoExit",
                "-Command",
                "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; while ($null -ne ($line = [Console]::In.ReadLine())) { try { Invoke-Expression $line } catch { Write-Output $_.Exception.Message } }",
            ]);
            cmd.creation_flags(0x0800_0000);
            cmd
        } else {
            use std::os::windows::process::CommandExt as _;
            let mut cmd = Command::new("cmd.exe");
            cmd.args(["/Q", "/K", "chcp 65001 >nul"]);
            cmd.creation_flags(0x0800_0000);
            cmd
        };
        #[cfg(not(windows))]
        let mut command = {
            let (program, args): (String, Vec<&str>) = match &shell_spec {
                TerminalShell::GitBash | TerminalShell::Msys2Bash | TerminalShell::Unix(_) => {
                    let name = match &shell_spec {
                        TerminalShell::Unix(name) => name.clone(),
                        _ => "bash".to_owned(),
                    };
                    (name, vec!["--login", "-i"])
                }
                TerminalShell::Nu => ("nu".to_owned(), Vec::new()),
                TerminalShell::PowerShell | TerminalShell::Pwsh => ("pwsh".to_owned(), Vec::new()),
                TerminalShell::Wsl(_) => ("wsl".to_owned(), Vec::new()),
                TerminalShell::Cmd => ("sh".to_owned(), vec!["-i"]),
            };
            let _ = is_wsl;
            let mut cmd = Command::new(program);
            cmd.args(args);
            cmd
        };
        if !is_wsl {
            if let Some(dir) = cwd.filter(|dir| !dir.trim().is_empty() && Path::new(dir).is_dir()) {
                command.current_dir(dir);
            }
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
            exit_code: None,
            is_wsl,
        })
    }

    pub fn send_line(&mut self, line: &str) -> AppResult<()> {
        let payload = if self.is_wsl {
            format!("{line}\n")
        } else {
            format!("{line}\r\n")
        };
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
        match self.child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                self.exit_code = status.code();
                false
            }
            Err(_) => false,
        }
    }

    pub fn exit_code(&self) -> Option<i32> {
        self.exit_code
    }

    pub fn terminate(&mut self) {
        if self.is_wsl {
            crate::wsl::kill_process_tree(&mut self.child);
        } else {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
        self.closed.store(true, Ordering::SeqCst);
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        if self.is_wsl {
            crate::wsl::kill_process_tree(&mut self.child);
        } else {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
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
    fn normalize_shell_name_falls_back_to_powershell() {
        assert_eq!(normalize_shell_name("PowerShell"), "powershell");
        assert_eq!(normalize_shell_name("pwsh"), "powershell");
        assert_eq!(normalize_shell_name("cmd"), "cmd");
        assert_eq!(normalize_shell_name("git-bash"), "bash");
        assert_eq!(normalize_shell_name("nu"), "nu");
        assert_eq!(normalize_shell_name("evil.exe"), "powershell");
        assert_eq!(normalize_shell_name(""), "powershell");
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

    #[test]
    fn terminal_runs_powershell_shell_commands() {
        if Command::new("powershell.exe")
            .arg("-NoLogo")
            .arg("-Command")
            .arg("exit 0")
            .status()
            .is_err()
        {
            return;
        }
        let mut session =
            TerminalSession::spawn_with_shell(None, "powershell").expect("spawn powershell shell");
        session
            .send_line("Write-Output arcpi_ps_shell_ok")
            .expect("send powershell line");
        let mut output = String::new();
        for _ in 0..100 {
            output.push_str(&session.drain_output());
            if output.contains("arcpi_ps_shell_ok") {
                break;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            output.contains("arcpi_ps_shell_ok"),
            "powershell output missing marker: {output:?}"
        );
        session.terminate();
    }
}
