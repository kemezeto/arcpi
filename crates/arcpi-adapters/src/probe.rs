use std::process::Command;

use arcpi_contract::{AppError, AppErrorCode, AppResult};

use crate::process::resolve_executable;

/// 安全检测 Agent 可执行文件版本（AC-02-1 / AC-02-2），数组传参无 shell 拼接。
pub fn probe_executable_version(executable: &str) -> AppResult<String> {
    let exec = resolve_executable(executable);
    if exec.is_empty() {
        return Err(AppError::new(
            AppErrorCode::ProfileExecNotFound,
            "未找到可执行文件：路径为空",
        ));
    }

    let mut command = Command::new(&exec);
    command.args(["--version"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().map_err(|err| {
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

    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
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
}
