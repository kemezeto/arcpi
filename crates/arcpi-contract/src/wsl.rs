use serde::{Deserialize, Serialize};

/// 本机 WSL 发行版运行状态（兼容 Windows 多语言 `wsl.exe --list --verbose` 输出）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WslDistroState {
    Running,
    Stopped,
    Installing,
    Other,
}

impl WslDistroState {
    pub fn label_zh(self) -> &'static str {
        match self {
            Self::Running => "运行中",
            Self::Stopped => "已停止",
            Self::Installing => "安装中",
            Self::Other => "未知",
        }
    }
}

/// 本机已探测到的 WSL 发行版信息（排除 docker-desktop / rancher-desktop 等内部运行时）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslDistroInfo {
    pub name: String,
    pub state: WslDistroState,
    pub version: u8,
    pub is_default: bool,
}

/// WSL 目录浏览器中的单个子文件夹条目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslDirEntry {
    pub name: String,
    pub is_git_repo: bool,
}

/// WSL 目录浏览结果（经 `wsl.exe` 在发行版内真实读取）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WslDirListing {
    pub distro: String,
    pub path: String,
    pub entries: Vec<WslDirEntry>,
}

/// 将 POSIX 绝对路径拆分为面包屑 `(显示名, 完整 POSIX 路径)` 列表。
pub fn wsl_posix_crumbs(path: &str) -> Vec<(String, String)> {
    let mut crumbs = vec![("/".to_owned(), "/".to_owned())];
    let mut acc = String::new();
    for seg in path.split('/') {
        if seg.is_empty() {
            continue;
        }
        acc.push('/');
        acc.push_str(seg);
        crumbs.push((seg.to_owned(), acc.clone()));
    }
    crumbs
}

/// 计算 POSIX 绝对路径的父目录（根目录返回 `None`）。
pub fn wsl_posix_parent(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() || trimmed == "/" {
        return None;
    }
    match trimmed.rfind('/') {
        Some(0) => Some("/".to_owned()),
        Some(idx) => Some(trimmed[..idx].to_owned()),
        None => None,
    }
}

/// 解析后的本地 WSL UNC 路径（`\\wsl.localhost\<distro>\...` 或 `\\wsl$\<distro>\...`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedWslUncPath {
    pub distro: String,
    /// `<distro>` 之后的 Windows 相对路径（反斜杠分隔，根目录为空字符串）。
    pub rest: String,
}

impl ParsedWslUncPath {
    /// 转换为 WSL 内可用的 POSIX 绝对路径（如 `/home/dev/app` 或 `/`）。
    pub fn to_posix_path(&self) -> String {
        if self.rest.is_empty() {
            "/".to_owned()
        } else {
            format!("/{}", self.rest.trim_end_matches('\\').replace('\\', "/"))
        }
    }

    /// 规范化为现代 `\\wsl.localhost\<distro>\...` 形式。
    pub fn to_canonical_unc(&self) -> String {
        let trimmed = self.rest.trim_matches('\\');
        if trimmed.is_empty() {
            format!(r"\\wsl.localhost\{}\", self.distro)
        } else {
            format!(r"\\wsl.localhost\{}\{}", self.distro, trimmed)
        }
    }
}

/// 校验 WSL 发行版名称是否安全可用作 UNC 共享段与 `wsl.exe -d <distro>` 参数。
pub fn is_safe_wsl_distro_name(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed != value {
        return false;
    }
    if trimmed == "." || trimmed == ".." || trimmed.ends_with('.') {
        return false;
    }
    !trimmed.chars().any(|ch| {
        ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    })
}

/// 去除 Windows 扩展长度前缀（`\\?\UNC\` / `\\?\`）。
pub fn strip_windows_extended_prefix(value: &str) -> String {
    if let Some(rest) = value.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = value.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        value.to_owned()
    }
}

/// 解析 Windows 本地 WSL UNC 路径（支持 `\\wsl.localhost\` 与旧版 `\\wsl$\` 及 `\\?\UNC\` 前缀）。
pub fn parse_wsl_unc_path(value: &str) -> Option<ParsedWslUncPath> {
    if value.is_empty() || value.contains('\0') {
        return None;
    }
    let stripped = strip_windows_extended_prefix(value);
    let after_prefix = stripped.strip_prefix(r"\\")?;
    let (host, after_host) = after_prefix.split_once('\\')?;
    let host_lower = host.to_ascii_lowercase();
    if host_lower != "wsl.localhost" && host_lower != "wsl$" {
        return None;
    }
    let (distro, rest) = match after_host.split_once('\\') {
        Some((d, r)) => (d, r),
        None => (after_host, ""),
    };
    if !is_safe_wsl_distro_name(distro) {
        return None;
    }
    if rest.contains('/') {
        return None;
    }
    Some(ParsedWslUncPath {
        distro: distro.to_owned(),
        rest: rest.trim_end_matches('\\').to_owned(),
    })
}

fn normalized_wsl_posix_segments(wsl_path: &str) -> Option<Vec<&str>> {
    if !wsl_path.starts_with('/')
        || wsl_path.starts_with("//")
        || wsl_path.contains('\0')
        || wsl_path.contains('\\')
    {
        return None;
    }
    let mut segments: Vec<&str> = Vec::new();
    for seg in wsl_path[1..].split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." {
            segments.pop();
            continue;
        }
        segments.push(seg);
    }
    Some(segments)
}

/// 将 WSL 内 POSIX 绝对路径映射为 Windows 路径：
/// - `/mnt/<drive>/...` -> `<DRIVE>:\...`
/// - 其余 `/...` -> `\\wsl.localhost\<distro>\...`
pub fn map_wsl_path_to_windows(wsl_path: &str, distro: &str) -> Option<String> {
    if !is_safe_wsl_distro_name(distro) {
        return None;
    }
    let segments = normalized_wsl_posix_segments(wsl_path)?;
    if segments.first() == Some(&"mnt") && segments.len() >= 2 {
        let drive = segments[1];
        if drive.len() == 1 && drive.as_bytes()[0].is_ascii_alphabetic() {
            let letter = drive.to_ascii_uppercase();
            let rest = &segments[2..];
            return if rest.is_empty() {
                Some(format!("{letter}:\\"))
            } else {
                Some(format!("{letter}:\\{}", rest.join("\\")))
            };
        }
    }
    if segments.is_empty() {
        Some(format!(r"\\wsl.localhost\{distro}\"))
    } else {
        Some(format!(r"\\wsl.localhost\{distro}\{}", segments.join("\\")))
    }
}

/// 将 WSL 内 POSIX 绝对路径直接映射为规范 UNC 路径 `\\wsl.localhost\<distro>\...`。
/// 与 `map_wsl_path_to_windows` 不同，`/mnt/<drive>/...` 仍保持在 WSL 发行版内访问，
/// 供 WSL 项目路径持久化与 `wsl.exe -d <distro> --cd <posix>` 启动使用。
pub fn map_wsl_path_to_canonical_unc(wsl_path: &str, distro: &str) -> Option<String> {
    if !is_safe_wsl_distro_name(distro) {
        return None;
    }
    let segments = normalized_wsl_posix_segments(wsl_path)?;
    if segments.is_empty() {
        Some(format!(r"\\wsl.localhost\{distro}\"))
    } else {
        Some(format!(r"\\wsl.localhost\{distro}\{}", segments.join("\\")))
    }
}

/// 将 Windows 路径映射为 WSL 发行版内 POSIX 路径：
/// - `\\wsl.localhost\<distro>\...` / `\\wsl$\<distro>\...`（同一发行版）→ `/...`
/// - `C:\...` → `/mnt/c/...`
/// - 其他路径或非本发行版 UNC 返回 `None`。
pub fn map_windows_path_to_wsl(path: &str, distro: &str) -> Option<String> {
    if !is_safe_wsl_distro_name(distro) {
        return None;
    }
    let trimmed = path.trim();
    if let Some(parsed) = parse_wsl_unc_path(trimmed) {
        if parsed.distro.eq_ignore_ascii_case(distro) {
            return Some(parsed.to_posix_path());
        }
        return None;
    }
    let stripped = trimmed.strip_prefix(r"\\?\").unwrap_or(trimmed);
    let bytes = stripped.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return None;
    }
    let drive = (bytes[0] as char).to_ascii_lowercase();
    let rest = stripped[2..].trim_start_matches(['\\', '/']);
    if rest.is_empty() {
        return Some(format!("/mnt/{drive}"));
    }
    let segments: Vec<&str> = rest
        .split(['\\', '/'])
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect();
    if segments.contains(&"..") {
        return None;
    }
    if segments.is_empty() {
        Some(format!("/mnt/{drive}"))
    } else {
        Some(format!("/mnt/{drive}/{}", segments.join("/")))
    }
}

/// 规范化用户在「添加 WSL 项目」弹窗中输入的路径：
/// - 已是 `\\wsl.localhost\<d>\...` 或 `\\wsl$\<d>\...` -> 统一为 `\\wsl.localhost\<d>\...`
/// - 以 `/` 开头的 POSIX 路径（含 `/mnt/<drive>/...`）-> 结合 `selected_distro` 映射为规范 WSL UNC 路径
/// - 其余文本保持原样（向后兼容旧项目名/占位路径输入）。
pub fn normalize_wsl_project_input(raw: &str, selected_distro: Option<&str>) -> String {
    let trimmed = raw.trim();
    if let Some(parsed) = parse_wsl_unc_path(trimmed) {
        return parsed.to_canonical_unc();
    }
    if trimmed.starts_with('/') {
        if let Some(distro) = selected_distro.filter(|d| is_safe_wsl_distro_name(d)) {
            if let Some(mapped) = map_wsl_path_to_canonical_unc(trimmed, distro) {
                return mapped;
            }
        }
    }
    trimmed.to_owned()
}

/// 当项目位于 WSL 时，把可能来自 Windows Profile 的可执行文件路径/扩展名映射为 WSL 内 CLI 名称。
/// - `C:\...\claude.exe` / `claude.cmd` / `claude.ps1` / 空 -> `"claude"`（按 AgentKind 默认名）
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

/// 从任意路径提取用于 `wsl.exe -d <distro> --cd <posix_cwd>` 的 `(distro, posix_cwd)`。
pub fn wsl_target_for_path(path: &str) -> Option<(String, String)> {
    let parsed = parse_wsl_unc_path(path)?;
    let posix = parsed.to_posix_path();
    Some((parsed.distro, posix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distro_name_safety_checks_invalid_chars_and_traversal() {
        assert!(is_safe_wsl_distro_name("Ubuntu-24.04"));
        assert!(is_safe_wsl_distro_name("Debian GNU Linux"));
        assert!(!is_safe_wsl_distro_name(""));
        assert!(!is_safe_wsl_distro_name(" Ubuntu"));
        assert!(!is_safe_wsl_distro_name(".."));
        assert!(!is_safe_wsl_distro_name("Ubuntu."));
        assert!(!is_safe_wsl_distro_name("Ubuntu/24"));
        assert!(!is_safe_wsl_distro_name(r"Ubuntu\24"));
    }

    #[test]
    fn maps_posix_paths_and_mnt_drives() {
        assert_eq!(
            map_wsl_path_to_windows("/home/dev/arcpi", "Ubuntu-24.04").as_deref(),
            Some(r"\\wsl.localhost\Ubuntu-24.04\home\dev\arcpi")
        );
        assert_eq!(
            map_wsl_path_to_windows("/mnt/e/bio_inf/arcpi", "Ubuntu-24.04").as_deref(),
            Some(r"E:\bio_inf\arcpi")
        );
        assert_eq!(
            map_wsl_path_to_windows("/mnt/c", "Ubuntu-24.04").as_deref(),
            Some(r"C:\")
        );
        assert_eq!(
            map_wsl_path_to_windows("/home/dev/a/../b", "Ubuntu-24.04").as_deref(),
            Some(r"\\wsl.localhost\Ubuntu-24.04\home\dev\b")
        );
        assert!(map_wsl_path_to_windows("relative/path", "Ubuntu-24.04").is_none());
    }

    #[test]
    fn maps_posix_paths_to_canonical_wsl_unc() {
        assert_eq!(
            map_wsl_path_to_canonical_unc("/home/dev/arcpi", "Ubuntu-24.04").as_deref(),
            Some(r"\\wsl.localhost\Ubuntu-24.04\home\dev\arcpi")
        );
        assert_eq!(
            map_wsl_path_to_canonical_unc("/mnt/e/bio_inf/arcpi", "Ubuntu-24.04").as_deref(),
            Some(r"\\wsl.localhost\Ubuntu-24.04\mnt\e\bio_inf\arcpi")
        );
        assert_eq!(
            map_wsl_path_to_canonical_unc("/", "Ubuntu-24.04").as_deref(),
            Some(r"\\wsl.localhost\Ubuntu-24.04\")
        );
        assert!(map_wsl_path_to_canonical_unc("relative/path", "Ubuntu-24.04").is_none());
        assert!(map_wsl_path_to_canonical_unc("/home/dev", "Ubuntu/24").is_none());
    }

    #[test]
    fn maps_windows_paths_into_wsl_posix() {
        assert_eq!(
            map_windows_path_to_wsl(
                r"C:\Users\dev\AppData\Local\ArcPi\paste-1.png",
                "Ubuntu-24.04"
            )
            .as_deref(),
            Some("/mnt/c/Users/dev/AppData/Local/ArcPi/paste-1.png")
        );
        assert_eq!(
            map_windows_path_to_wsl(r"D:\", "Ubuntu-24.04").as_deref(),
            Some("/mnt/d")
        );
        assert_eq!(
            map_windows_path_to_wsl(
                r"\\wsl.localhost\Ubuntu-24.04\home\dev\a.png",
                "Ubuntu-24.04"
            )
            .as_deref(),
            Some("/home/dev/a.png")
        );
        assert!(
            map_windows_path_to_wsl(r"\\wsl.localhost\Debian\home\dev\a.png", "Ubuntu-24.04")
                .is_none()
        );
        assert!(map_windows_path_to_wsl(r"C:\tmp\..\secret", "Ubuntu-24.04").is_none());
        assert!(map_windows_path_to_wsl("relative/path", "Ubuntu-24.04").is_none());
        assert!(map_windows_path_to_wsl(r"C:\tmp\x", "").is_none());
    }

    #[test]
    fn normalizes_project_input_keeps_mnt_projects_inside_wsl() {
        assert_eq!(
            normalize_wsl_project_input("/home/dev/arcpi", Some("Ubuntu-24.04")),
            r"\\wsl.localhost\Ubuntu-24.04\home\dev\arcpi"
        );
        let mnt = normalize_wsl_project_input("/mnt/e/bio_inf/arcpi", Some("Ubuntu-24.04"));
        assert_eq!(mnt, r"\\wsl.localhost\Ubuntu-24.04\mnt\e\bio_inf\arcpi");
        assert!(wsl_target_for_path(&mnt).is_some());
        assert_eq!(
            normalize_wsl_project_input(r"\\wsl$\Debian\root\app\", Some("Ubuntu-24.04")),
            r"\\wsl.localhost\Debian\root\app"
        );
        assert_eq!(
            normalize_wsl_project_input("/home/dev/arcpi", None),
            "/home/dev/arcpi"
        );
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
    fn parses_and_canonicalizes_wsl_unc_paths() {
        let p1 = parse_wsl_unc_path(r"\\wsl.localhost\Ubuntu-24.04\home\dev\app").unwrap();
        assert_eq!(p1.distro, "Ubuntu-24.04");
        assert_eq!(p1.to_posix_path(), "/home/dev/app");
        assert_eq!(
            p1.to_canonical_unc(),
            r"\\wsl.localhost\Ubuntu-24.04\home\dev\app"
        );

        let p2 = parse_wsl_unc_path(r"\\?\UNC\wsl$\Debian\root\proj\").unwrap();
        assert_eq!(p2.distro, "Debian");
        assert_eq!(p2.to_posix_path(), "/root/proj");
        assert_eq!(p2.to_canonical_unc(), r"\\wsl.localhost\Debian\root\proj");

        assert!(parse_wsl_unc_path(r"\\server\share\folder").is_none());
        assert!(parse_wsl_unc_path(r"C:\Users\dev").is_none());
    }

    #[test]
    fn posix_crumbs_and_parent_work() {
        let crumbs = wsl_posix_crumbs("/home/dev/arcpi");
        assert_eq!(
            crumbs,
            vec![
                ("/".to_owned(), "/".to_owned()),
                ("home".to_owned(), "/home".to_owned()),
                ("dev".to_owned(), "/home/dev".to_owned()),
                ("arcpi".to_owned(), "/home/dev/arcpi".to_owned()),
            ]
        );
        assert_eq!(
            wsl_posix_parent("/home/dev/arcpi").as_deref(),
            Some("/home/dev")
        );
        assert_eq!(wsl_posix_parent("/home").as_deref(), Some("/"));
        assert_eq!(wsl_posix_parent("/"), None);
    }
}
