use std::process::Command;

use arcpi_contract::{AppError, AppErrorCode, AppResult};

use crate::process::resolve_command;

/// 根据目标可执行文件构造版本探测的数组参数（Windows PowerShell 5.1 不支持 `--version`）。
pub(crate) fn build_probe_args(executable: &str) -> Vec<String> {
    let stem = std::path::Path::new(executable.trim())
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(executable.trim())
        .to_ascii_lowercase();
    if stem == "powershell" {
        vec![
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            "$PSVersionTable.PSVersion.ToString()".to_owned(),
        ]
    } else {
        vec!["--version".to_owned()]
    }
}

/// 安全检测 Agent 或前置依赖可执行文件版本（AC-02-1 / AC-02-2），数组传参无 shell 拼接。
pub fn probe_executable_version(executable: &str) -> AppResult<String> {
    if executable.trim().is_empty() {
        return Err(AppError::new(
            AppErrorCode::ProfileExecNotFound,
            "未找到可执行文件：路径为空",
        ));
    }
    let probe_args = build_probe_args(executable);
    let (exec, args) = resolve_command(executable, &probe_args);

    let mut command = Command::new(&exec);
    command
        .args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::new(
                AppErrorCode::ProfileExecNotFound,
                format!("未找到可执行文件: {exec}"),
            )
        } else {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("检测可执行文件失败: {err}"),
            )
        }
    })?;
    let started = std::time::Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() >= std::time::Duration::from_secs(3) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(AppError::new(
                    AppErrorCode::AdapterSpawnFailed,
                    format!("检测可执行文件超时（3s）: {exec}"),
                ));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(25)),
            Err(err) => {
                let _ = child.kill();
                return Err(AppError::new(
                    AppErrorCode::AdapterSpawnFailed,
                    format!("检测可执行文件失败: {err}"),
                ));
            }
        }
    };
    use std::io::Read as _;
    let mut stdout_buf = Vec::new();
    let mut stderr_buf = Vec::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = stdout.read_to_end(&mut stdout_buf);
    }
    if let Some(mut stderr) = child.stderr.take() {
        let _ = stderr.read_to_end(&mut stderr_buf);
    }
    if !status.success() && stdout_buf.is_empty() && stderr_buf.is_empty() {
        return Err(AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("检测可执行文件失败（退出码：{status:?}）: {exec}"),
        ));
    }
    let stdout = String::from_utf8_lossy(&stdout_buf).trim().to_owned();
    let stderr = String::from_utf8_lossy(&stderr_buf).trim().to_owned();
    let text = if !stdout.is_empty() { stdout } else { stderr };
    let first_line = text.lines().next().unwrap_or("unknown").trim().to_owned();
    Ok(first_line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_missing_executable_returns_profile_exec_not_found() {
        let err = probe_executable_version("__arcpi_missing_cli_xyz__")
            .expect_err("missing cli must return error");
        assert_eq!(err.code, AppErrorCode::ProfileExecNotFound);
    }

    #[test]
    fn probe_args_use_psversion_for_powershell_and_version_otherwise() {
        let ps_args = build_probe_args("powershell");
        assert_eq!(
            ps_args,
            vec![
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "$PSVersionTable.PSVersion.ToString()",
            ]
        );
        let ps_exe_args =
            build_probe_args(r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe");
        assert_eq!(ps_exe_args, ps_args);
        assert_eq!(build_probe_args("node"), vec!["--version"]);
        assert_eq!(build_probe_args("winget"), vec!["--version"]);
    }

    #[cfg(windows)]
    #[test]
    fn probe_powershell_returns_non_empty_version_on_windows() {
        let version = probe_executable_version("powershell").expect("powershell probe");
        assert!(!version.trim().is_empty());
    }
}
