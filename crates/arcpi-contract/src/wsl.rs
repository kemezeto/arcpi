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

/// 将 WSL 内 POSIX 绝对路径映射为 Windows 路径：
/// - `/mnt/<drive>/...` -> `<DRIVE>:\...`
/// - 其余 `/...` -> `\\wsl.localhost\<distro>\...`
pub fn map_wsl_path_to_windows(wsl_path: &str, distro: &str) -> Option<String> {
    if !is_safe_wsl_distro_name(distro) {
        return None;
    }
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

/// 规范化用户在「添加 WSL 项目」弹窗中输入的路径：
/// - 已是 `\\wsl.localhost\<d>\...` 或 `\\wsl$\<d>\...` -> 统一为 `\\wsl.localhost\<d>\...`
/// - 以 `/` 开头的 POSIX 路径 -> 结合 `selected_distro` 映射为 Windows 路径
/// - 其余文本保持原样（向后兼容旧项目名/占位路径输入）。
pub fn normalize_wsl_project_input(raw: &str, selected_distro: Option<&str>) -> String {
    let trimmed = raw.trim();
    if let Some(parsed) = parse_wsl_unc_path(trimmed) {
        return parsed.to_canonical_unc();
    }
    if trimmed.starts_with('/') {
        if let Some(distro) = selected_distro.filter(|d| is_safe_wsl_distro_name(d)) {
            if let Some(mapped) = map_wsl_path_to_windows(trimmed, distro) {
                return mapped;
            }
        }
    }
    trimmed.to_owned()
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
