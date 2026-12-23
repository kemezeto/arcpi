//! 本机 WSL2 发行版探测、目录浏览、输出解码、命令参数构造与子进程树清理（参考 Kettu `wsl-distros.ts` / `wsl.ts`）。
//! 不涉及远程 SSH 或 WSL 内 daemon，直接通过 `%SystemRoot%\System32\wsl.exe --exec` 执行。

use std::collections::HashSet;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use arcpi_contract::{
    is_safe_wsl_distro_name, AppError, AppErrorCode, AppResult, WslDirEntry, WslDirListing,
    WslDistroInfo, WslDistroState,
};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 内部容器运行时发行版（非用户开发环境），探测时自动过滤。
const INTERNAL_DISTROS: &[&str] = &[
    "docker-desktop",
    "docker-desktop-data",
    "rancher-desktop",
    "rancher-desktop-data",
];

pub fn is_internal_wsl_distro(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    INTERNAL_DISTROS.contains(&lower.as_str())
}

/// 优先解析受信任的系统 `%SystemRoot%\System32\wsl.exe`，避免被工作目录 PATH 劫持。
pub fn resolve_wsl_executable() -> PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .unwrap_or_else(|| "C:\\Windows".into());
        let candidate = PathBuf::from(root).join("System32").join("wsl.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    PathBuf::from("wsl.exe")
}

/// 解码 `wsl.exe` 原始输出（兼容默认 UTF-16LE 与 Store 版 `WSL_UTF8=1` 的 UTF-8）。
pub fn decode_wsl_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    let has_utf16le_bom = bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE;
    let has_nul = bytes.contains(&0);
    let raw = if has_utf16le_bom || has_nul {
        let slice = if has_utf16le_bom { &bytes[2..] } else { bytes };
        let units: Vec<u16> = slice
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    raw.trim_start_matches('\u{FEFF}')
        .replace('\0', "")
        .replace("\r\n", "\n")
        .replace('\r', "\n")
}

fn classify_wsl_state(
    raw: &str,
    running_names: Option<&HashSet<String>>,
    name: &str,
) -> WslDistroState {
    if let Some(running) = running_names {
        if running.contains(&name.to_ascii_lowercase()) {
            return WslDistroState::Running;
        }
    }
    let norm = raw.trim().to_ascii_lowercase();
    match norm.as_str() {
        "running" | "正在运行" | "実行中" | "실행 중" | "wird ausgeführt" | "en cours" => {
            WslDistroState::Running
        }
        "stopped" | "已停止" | "停止" | "중지됨" | "beendet" | "arrêté" => {
            WslDistroState::Stopped
        }
        "installing" | "正在安装" | "インストール中" | "설치 중" => {
            WslDistroState::Installing
        }
        _ => {
            if running_names.is_some() {
                WslDistroState::Stopped
            } else {
                WslDistroState::Other
            }
        }
    }
}

/// 解析 `wsl.exe --list --quiet` 输出。
pub fn parse_wsl_quiet_list(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() && is_safe_wsl_distro_name(trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out
}

/// 解析 `wsl.exe --list --verbose` 输出（跨语言表头/状态词，支持含空格的发行版名）。
pub fn parse_wsl_verbose_output(
    text: &str,
    running_names: Option<&HashSet<String>>,
) -> Vec<WslDistroInfo> {
    let mut distros = Vec::new();
    let mut seen = HashSet::new();

    for raw_line in text.lines() {
        let trimmed_end = raw_line.trim_end();
        if trimmed_end.trim().is_empty() {
            continue;
        }
        let Some((is_default, name, state_raw, version)) = parse_verbose_row(trimmed_end) else {
            continue;
        };
        if !is_safe_wsl_distro_name(name) || is_internal_wsl_distro(name) {
            continue;
        }
        let key = name.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        distros.push(WslDistroInfo {
            name: name.to_owned(),
            state: classify_wsl_state(state_raw, running_names, name),
            version,
            is_default,
        });
    }
    distros
}

fn parse_verbose_row(line: &str) -> Option<(bool, &str, &str, u8)> {
    let trimmed_start = line.trim_start();
    let (is_default, body) = if let Some(rest) = trimmed_start.strip_prefix('*') {
        (true, rest.trim_start())
    } else {
        (false, trimmed_start)
    };
    let (before_ver, ver_token) = body.rsplit_once(char::is_whitespace)?;
    let version = match ver_token.trim() {
        "1" => 1u8,
        "2" => 2u8,
        _ => return None,
    };
    let before_ver = before_ver.trim_end();
    if let Some((name_part, state_part)) = rsplit_multi_space(before_ver) {
        let name = name_part.trim();
        let state = state_part.trim();
        if !name.is_empty() && !state.is_empty() {
            return Some((is_default, name, state, version));
        }
    }
    let (name_part, state_part) = before_ver.rsplit_once(char::is_whitespace)?;
    let name = name_part.trim();
    let state = state_part.trim();
    if name.is_empty() || state.is_empty() {
        return None;
    }
    Some((is_default, name, state, version))
}

fn rsplit_multi_space(s: &str) -> Option<(&str, &str)> {
    let bytes = s.as_bytes();
    let mut i = bytes.len();
    while i > 0 && !bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    let state_start = i;
    while i > 0 && bytes[i - 1].is_ascii_whitespace() {
        i -= 1;
    }
    if state_start - i >= 2 && i > 0 {
        Some((&s[..i], &s[state_start..]))
    } else {
        None
    }
}

/// 当项目位于 WSL 时，把可能来自 Windows Profile 的可执行文件路径/扩展名映射为 WSL 内 CLI 名称。
/// - `C:\...\claude.exe` / `claude.cmd` / `claude.ps1` / 空 -> `"claude"`（按 `AgentKind` 默认名）
/// - `/home/u/.local/bin/claude` / `"claude"` -> 原样保留。
pub fn normalize_wsl_agent_executable(raw_exec: &str, default_name: &str) -> String {
    let trimmed = raw_exec.trim();
    if trimmed.is_empty() {
        return default_name.to_owned();
    }
    let lower = trimmed.to_ascii_lowercase();
    let looks_windows_path = trimmed.contains('\\')
        || (trimmed.len() >= 2 && trimmed.as_bytes()[1] == b':')
        || lower.ends_with(".exe")
        || lower.ends_with(".cmd")
        || lower.ends_with(".ps1")
        || lower.ends_with(".bat");
    if looks_windows_path {
        let base = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed);
        let stem = base
            .strip_suffix(".exe")
            .or_else(|| base.strip_suffix(".EXE"))
            .or_else(|| base.strip_suffix(".cmd"))
            .or_else(|| base.strip_suffix(".CMD"))
            .or_else(|| base.strip_suffix(".ps1"))
            .or_else(|| base.strip_suffix(".PS1"))
            .or_else(|| base.strip_suffix(".bat"))
            .or_else(|| base.strip_suffix(".BAT"))
            .unwrap_or(base)
            .trim();
        if stem.is_empty() {
            default_name.to_owned()
        } else {
            stem.to_owned()
        }
    } else {
        trimmed.to_owned()
    }
}

/// 构造在 WSL 内通过常见 PATH（`~/.local/bin` / `~/.npm-global/bin` / `nvm` / `.profile`）
/// 查找并 `exec` 目标 CLI 的参数列表（全部走位置参数 `"$1" "$@"`，无 shell 字符串拼接注入风险）。
pub fn wsl_exec_agent_args(
    distro: &str,
    posix_cwd: Option<&str>,
    executable: &str,
    extra_args: &[String],
) -> Vec<String> {
    let shim = r#"
export PATH="$HOME/.local/bin:$HOME/.npm-global/bin:$HOME/.cargo/bin:$HOME/.local/share/pnpm:/usr/local/bin:$PATH"
if [ -d "$HOME/.nvm/versions/node" ]; then
  for d in "$HOME/.nvm/versions/node"/*/bin; do
    [ -d "$d" ] && PATH="$d:$PATH"
  done
fi
exe="$1"
shift
if ! command -v "$exe" >/dev/null 2>&1; then
  [ -f "$HOME/.profile" ] && . "$HOME/.profile" >/dev/null 2>&1
  [ -f "$HOME/.bashrc" ] && . "$HOME/.bashrc" >/dev/null 2>&1
fi
command -v "$exe" >/dev/null 2>&1 || { echo "WSL 中未找到 $exe，请先在 WSL 发行版内安装" >&2; exit 127; }
exec "$exe" "$@"
"#;
    let mut cmd = Vec::with_capacity(extra_args.len() + 5);
    cmd.push("sh".to_owned());
    cmd.push("-c".to_owned());
    cmd.push(shim.to_owned());
    cmd.push("arcpi-exec".to_owned());
    cmd.push(executable.to_owned());
    cmd.extend(extra_args.iter().cloned());
    wsl_exec_args(distro, posix_cwd, &cmd)
}

/// 构造 `wsl.exe` 参数（使用 `--exec` 绕过默认登录 shell，避免二次展开 `$var`）。
pub fn wsl_exec_args(distro: &str, posix_cwd: Option<&str>, command: &[String]) -> Vec<String> {
    let mut args = vec![
        "-d".to_owned(),
        distro.to_owned(),
        "--cd".to_owned(),
        posix_cwd
            .filter(|s| !s.is_empty())
            .unwrap_or("~")
            .to_owned(),
        "--exec".to_owned(),
    ];
    args.extend(command.iter().cloned());
    args
}

fn run_wsl_query(args: &[&str]) -> AppResult<std::process::Output> {
    let exe = resolve_wsl_executable();
    let mut cmd = Command::new(&exe);
    cmd.args(args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            AppError::new(
                AppErrorCode::ProfileExecNotFound,
                "未找到 wsl.exe，请确认本机已安装 WSL2",
            )
        } else {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("调用 wsl.exe 失败: {err}"),
            )
        }
    })
}

/// 探测本机所有用户 WSL 发行版（自动过滤 Docker/Rancher 内部发行版）。
pub fn list_wsl_distros() -> AppResult<Vec<WslDistroInfo>> {
    if !cfg!(windows) {
        return Ok(Vec::new());
    }
    let verbose = run_wsl_query(&["--list", "--verbose"])?;
    let stdout = decode_wsl_output(&verbose.stdout);
    let stderr = decode_wsl_output(&verbose.stderr);
    if !verbose.status.success() {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim()
        } else if !stdout.trim().is_empty() {
            stdout.trim()
        } else {
            "未知错误"
        };
        return Err(AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("探测 WSL 发行版失败: {detail}"),
        ));
    }

    let running_names = run_wsl_query(&["--list", "--running", "--quiet"])
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            parse_wsl_quiet_list(&decode_wsl_output(&o.stdout))
                .into_iter()
                .map(|n| n.to_ascii_lowercase())
                .collect::<HashSet<_>>()
        });

    Ok(parse_wsl_verbose_output(&stdout, running_names.as_ref()))
}

/// 在指定 WSL 发行版内检测 CLI 可执行文件版本（如 `claude --version`）。
pub fn probe_wsl_executable_version(distro: &str, executable: &str) -> AppResult<String> {
    if !is_safe_wsl_distro_name(distro) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("无效的 WSL 发行版名称: {distro}"),
        ));
    }
    let exec_trimmed = executable.trim();
    if exec_trimmed.is_empty() {
        return Err(AppError::new(
            AppErrorCode::ProfileExecNotFound,
            "未指定可执行文件名",
        ));
    }
    let exe = resolve_wsl_executable();
    let normalized = normalize_wsl_agent_executable(exec_trimmed, exec_trimmed);
    let args = wsl_exec_agent_args(distro, Some("~"), &normalized, &["--version".to_owned()]);
    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("在 WSL ({distro}) 中检测 {exec_trimmed} 失败: {err}"),
        )
    })?;
    let stdout = decode_wsl_output(&output.stdout);
    let stderr = decode_wsl_output(&output.stderr);
    if !output.status.success() {
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else {
            format!("WSL ({distro}) 中未找到 {exec_trimmed} 或返回非零退出码")
        };
        return Err(AppError::new(AppErrorCode::ProfileExecNotFound, msg));
    }
    let first_line = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("已检测到（无版本输出）");
    Ok(first_line.to_owned())
}

/// 解析 `list_wsl_directories` 输出的协议文本：
/// 第 1 行：`PWD\t<resolved_abs_path>`
/// 后续行：`DIR\t<0|1>\t<name>`（`1` 表示含 `.git`）。
pub fn parse_wsl_dir_listing(distro: &str, text: &str) -> AppResult<WslDirListing> {
    let mut resolved_path: Option<String> = None;
    let mut entries = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("PWD\t") {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                resolved_path = Some(trimmed.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("DIR\t") {
            if let Some((git_flag, name)) = rest.split_once('\t') {
                let name = name.trim_end_matches('\r');
                if !name.is_empty() && name != "." && name != ".." && !name.starts_with('.') {
                    entries.push(WslDirEntry {
                        name: name.to_owned(),
                        is_git_repo: git_flag == "1",
                    });
                }
            }
        }
    }
    let path = resolved_path.ok_or_else(|| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            "无法解析 WSL 目录列表输出",
        )
    })?;
    entries.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });
    Ok(WslDirListing {
        distro: distro.to_owned(),
        path,
        entries,
    })
}

/// 在指定 WSL 发行版内直接读取子目录列表（仅文件夹，检测 `.git`，不经过 Windows `\\wsl.localhost`）。
pub fn list_wsl_directories(distro: &str, posix_path: &str) -> AppResult<WslDirListing> {
    if !is_safe_wsl_distro_name(distro) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("无效的 WSL 发行版名称: {distro}"),
        ));
    }
    let target = posix_path.trim();
    let target = if target.is_empty() { "~" } else { target };
    let script = r#"
target="$1"
if [ "$target" = "~" ]; then
  target="$HOME"
fi
cd "$target" 2>/dev/null || { echo "无法打开目录: $target" >&2; exit 2; }
printf 'PWD\t%s\n' "$(pwd -P 2>/dev/null || pwd)"
for entry in */; do
  [ -d "$entry" ] || continue
  name="${entry%/}"
  if [ -e "$entry/.git" ]; then
    printf 'DIR\t1\t%s\n' "$name"
  else
    printf 'DIR\t0\t%s\n' "$name"
  fi
done
"#;
    let exe = resolve_wsl_executable();
    let args = wsl_exec_args(
        distro,
        Some("~"),
        &[
            "sh".to_owned(),
            "-c".to_owned(),
            script.to_owned(),
            "arcpi-ls".to_owned(),
            target.to_owned(),
        ],
    );
    let mut cmd = Command::new(&exe);
    cmd.args(&args)
        .env("WSL_UTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let output = cmd.output().map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("读取 WSL ({distro}) 目录失败: {err}"),
        )
    })?;
    let stdout = decode_wsl_output(&output.stdout);
    let stderr = decode_wsl_output(&output.stderr);
    if !output.status.success() {
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else {
            format!("无法读取目录: {target}")
        };
        return Err(AppError::new(AppErrorCode::SessionCwdNotFound, detail));
    }
    parse_wsl_dir_listing(distro, &stdout)
}

/// 仅终止当前 `wsl.exe` 子进程树（绝不调用 `wsl --shutdown` / `--terminate` 影响其他应用）。
pub fn kill_process_tree(child: &mut Child) {
    #[cfg(windows)]
    {
        let pid = child.id();
        if pid > 0 {
            let root = std::env::var_os("SystemRoot")
                .or_else(|| std::env::var_os("WINDIR"))
                .unwrap_or_else(|| "C:\\Windows".into());
            let taskkill = PathBuf::from(root).join("System32").join("taskkill.exe");
            let mut cmd = Command::new(taskkill);
            cmd.args(["/T", "/F", "/PID", &pid.to_string()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            use std::os::windows::process::CommandExt as _;
            cmd.creation_flags(CREATE_NO_WINDOW);
            let _ = cmd.status();
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf16le_with_bom_and_utf8() {
        let mut utf16 = vec![0xFFu8, 0xFEu8];
        for unit in "  Ubuntu  Running  2\r\n".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_wsl_output(&utf16), "  Ubuntu  Running  2\n");
        assert_eq!(decode_wsl_output(b"\xEF\xBB\xBFUbuntu\r\n"), "Ubuntu\n");
    }

    #[test]
    fn parses_multilingual_verbose_output_and_filters_internal() {
        let sample = "\
  名称                   状态           版本\n\
* Ubuntu-24.04          正在运行         2\n\
  Debian                已停止           2\n\
  Ubuntu Custom         Stopped          1\n\
  docker-desktop        Running          2\n\
  docker-desktop-data   Stopped          2\n";
        let distros = parse_wsl_verbose_output(sample, None);
        assert_eq!(distros.len(), 3);
        assert_eq!(distros[0].name, "Ubuntu-24.04");
        assert!(distros[0].is_default);
        assert_eq!(distros[0].state, WslDistroState::Running);
        assert_eq!(distros[0].version, 2);
        assert_eq!(distros[1].name, "Debian");
        assert_eq!(distros[1].state, WslDistroState::Stopped);
        assert_eq!(distros[2].name, "Ubuntu Custom");
        assert_eq!(distros[2].version, 1);
    }

    #[test]
    fn builds_safe_wsl_exec_args() {
        let args = wsl_exec_args(
            "Ubuntu-24.04",
            Some("/home/dev/arcpi"),
            &["claude".to_owned(), "--print".to_owned()],
        );
        assert_eq!(
            args,
            vec![
                "-d",
                "Ubuntu-24.04",
                "--cd",
                "/home/dev/arcpi",
                "--exec",
                "claude",
                "--print"
            ]
        );
    }

    #[test]
    fn parses_wsl_dir_listing_and_sorts_entries() {
        let raw = "PWD\t/home/dev\nDIR\t0\tzed-notes\nDIR\t1\tarcpi\nDIR\t0\t.hidden\n";
        let listing = parse_wsl_dir_listing("Ubuntu-24.04", raw).unwrap();
        assert_eq!(listing.distro, "Ubuntu-24.04");
        assert_eq!(listing.path, "/home/dev");
        assert_eq!(listing.entries.len(), 2);
        assert_eq!(listing.entries[0].name, "arcpi");
        assert!(listing.entries[0].is_git_repo);
        assert_eq!(listing.entries[1].name, "zed-notes");
        assert!(!listing.entries[1].is_git_repo);
    }

    #[test]
    fn normalizes_windows_agent_paths_for_wsl() {
        assert_eq!(
            normalize_wsl_agent_executable(
                r"C:\Users\dev\AppData\Roaming\npm\claude.cmd",
                "claude"
            ),
            "claude"
        );
        assert_eq!(
            normalize_wsl_agent_executable("claude.exe", "claude"),
            "claude"
        );
        assert_eq!(
            normalize_wsl_agent_executable("/home/dev/.local/bin/claude", "claude"),
            "/home/dev/.local/bin/claude"
        );
        assert_eq!(normalize_wsl_agent_executable("", "codex"), "codex");
    }

    #[test]
    fn builds_path_aware_wsl_agent_args() {
        let args = wsl_exec_agent_args(
            "Ubuntu-24.04",
            Some("/home/dev/proj"),
            "claude",
            &["--print".to_owned()],
        );
        assert_eq!(args[0], "-d");
        assert_eq!(args[1], "Ubuntu-24.04");
        assert_eq!(args[2], "--cd");
        assert_eq!(args[3], "/home/dev/proj");
        assert_eq!(args[4], "--exec");
        assert_eq!(args[5], "sh");
        assert_eq!(args[6], "-c");
        assert_eq!(args[8], "arcpi-exec");
        assert_eq!(args[9], "claude");
        assert_eq!(args[10], "--print");
    }
}
