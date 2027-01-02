use std::collections::HashMap;
use std::path::Path;
use std::process::Command;

use arcpi_contract::{AppError, AppErrorCode, AppResult};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitBranchEntry {
    pub name: String,
    pub relative_time: String,
}

/// 工作区中的一条 Git 变更。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChangeEntry {
    pub path: String,
    /// 原始 porcelain XY 状态码（如 ` M` / `A ` / `??`）。
    pub status_code: String,
    pub status_label: String,
    /// 是否存在暂存区（index）改动。
    pub staged: bool,
    /// 文本新增行数（二进制或未跟踪文件为 `None`）。
    pub additions: Option<usize>,
    /// 文本删除行数（二进制或未跟踪文件为 `None`）。
    pub deletions: Option<usize>,
    /// 是否存在合并冲突。
    pub conflicted: bool,
    /// 是否为未跟踪新文件。
    pub untracked: bool,
    /// 单字母状态码（`M` / `A` / `D` / `R` / `C` / `U` / `?`）。
    pub short_code: char,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitSummary {
    pub oid: String,
    pub full_oid: String,
    pub subject: String,
    pub relative_time: String,
    pub author: String,
    pub unpushed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitCommitFile {
    pub path: String,
    pub status_code: String,
    pub additions: Option<usize>,
    pub deletions: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitStashEntry {
    pub stash_ref: String,
    pub message: String,
    pub relative_time: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub branch: String,
    pub upstream: Option<String>,
    pub has_remote: bool,
    pub ahead: usize,
    pub behind: usize,
    pub last_commit_subject: Option<String>,
    pub changes: Vec<GitChangeEntry>,
    pub branches: Vec<GitBranchEntry>,
    pub recent_commits: Vec<GitCommitSummary>,
    pub stashes: Vec<GitStashEntry>,
}

fn wsl_target_for_dir(dir: &Path) -> Option<(String, String)> {
    arcpi_contract::wsl_target_for_path(&dir.to_string_lossy())
}

fn resolve_wsl_executable() -> std::path::PathBuf {
    #[cfg(windows)]
    {
        let root = std::env::var_os("SystemRoot")
            .or_else(|| std::env::var_os("WINDIR"))
            .unwrap_or_else(|| "C:\\Windows".into());
        let candidate = std::path::PathBuf::from(root)
            .join("System32")
            .join("wsl.exe");
        if candidate.is_file() {
            return candidate;
        }
    }
    std::path::PathBuf::from("wsl.exe")
}

fn git_dir_available(dir: &Path) -> bool {
    wsl_target_for_dir(dir).is_some() || dir.is_dir()
}

/// 将仓库内路径参数转换为 git 可理解的路径：WSL 仓库使用发行版内 POSIX 路径。
fn git_path_arg(repo_dir: &Path, target: &Path) -> String {
    let raw = target.to_string_lossy().into_owned();
    if let Some((distro, _)) = wsl_target_for_dir(repo_dir) {
        if let Some(parsed) = arcpi_contract::parse_wsl_unc_path(&raw) {
            if parsed.distro.eq_ignore_ascii_case(&distro) {
                return parsed.to_posix_path();
            }
        }
        if raw.starts_with('/') {
            return raw;
        }
    }
    raw
}

fn git_command_inner(dir: &Path, readonly: bool) -> Command {
    #[cfg_attr(not(windows), allow(unused_mut))]
    let mut cmd = if let Some((distro, posix_cwd)) = wsl_target_for_dir(dir) {
        let mut cmd = Command::new(resolve_wsl_executable());
        cmd.args([
            "-d",
            distro.as_str(),
            "--cd",
            posix_cwd.as_str(),
            "--exec",
            "git",
            "-c",
            "core.quotepath=false",
        ])
        .env("WSL_UTF8", "1");
        if readonly {
            cmd.arg("--no-optional-locks");
        }
        cmd
    } else {
        let mut cmd = Command::new("git");
        cmd.args(["-c", "core.quotepath=false"]);
        if readonly {
            cmd.arg("--no-optional-locks");
        }
        cmd.arg("-C").arg(dir);
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn git_command(dir: &Path) -> Command {
    git_command_inner(dir, false)
}

/// 只读 Git 查询命令：附加 `--no-optional-locks` 避免与后台 Agent 的 git 进程争抢 index.lock。
fn git_readonly_command(dir: &Path) -> Command {
    git_command_inner(dir, true)
}

fn validate_rel_path(raw: &str) -> AppResult<&str> {
    let clean = raw.trim();
    if clean.is_empty() || clean.starts_with('-') {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "无效的文件路径".to_owned(),
        ));
    }
    Ok(clean)
}

fn validate_commit_oid(raw: &str) -> AppResult<&str> {
    let clean = raw.trim();
    if clean.len() < 4 || clean.len() > 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("非法的提交号：{clean}"),
        ));
    }
    Ok(clean)
}

fn validate_stash_ref(raw: &str) -> AppResult<&str> {
    let clean = raw.trim();
    let ok = clean
        .strip_prefix("stash@{")
        .and_then(|s| s.strip_suffix('}'))
        .is_some_and(|idx| !idx.is_empty() && idx.chars().all(|c| c.is_ascii_digit()));
    if !ok {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("非法的储藏引用：{clean}"),
        ));
    }
    Ok(clean)
}

fn ensure_git_dir(dir: &Path) -> AppResult<()> {
    if !git_dir_available(dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", dir.display()),
        ));
    }
    Ok(())
}

fn run_git_checked_inner(
    dir: &Path,
    args: &[&str],
    fallback_err: &str,
    readonly: bool,
) -> AppResult<String> {
    ensure_git_dir(dir)?;
    let out = git_command_inner(dir, readonly)
        .args(args)
        .output()
        .map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("执行 git 失败：{e}"),
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let msg = if !stderr.is_empty() {
            stderr
        } else if !stdout.is_empty() {
            stdout
        } else {
            fallback_err.to_owned()
        };
        return Err(AppError::new(AppErrorCode::AdapterProtocolError, msg));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn run_git_checked(dir: &Path, args: &[&str], fallback_err: &str) -> AppResult<String> {
    run_git_checked_inner(dir, args, fallback_err, false)
}

fn run_git_readonly_checked(dir: &Path, args: &[&str], fallback_err: &str) -> AppResult<String> {
    run_git_checked_inner(dir, args, fallback_err, true)
}

/// 严格校验 Git 分支名，防止参数注入（禁止前导 `-`、空白、`..` 与特殊 ref 字符）。
pub fn validate_branch_name(raw: &str) -> AppResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(AppError::new(AppErrorCode::InputEmpty, "分支名称不能为空"));
    }
    if name.starts_with('-')
        || name.starts_with('/')
        || name.ends_with('/')
        || name.ends_with(".lock")
        || name.contains("..")
        || name.contains("@{")
        || name.contains("//")
        || name.chars().any(|c| {
            c.is_whitespace()
                || c.is_control()
                || matches!(c, '~' | '^' | ':' | '\\' | '?' | '*' | '[')
        })
    {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("非法的 Git 分支名称：{name}"),
        ));
    }
    Ok(name.to_owned())
}

/// 向上检查目录及其有限父级是否包含 `.git` 文件或目录，避免对非 Git 目录无谓启动 `git.exe`。
fn has_dot_git_upwards(dir: &Path, max_depth: usize) -> bool {
    let mut cur = Some(dir);
    let mut depth = 0;
    while let Some(p) = cur {
        if p.join(".git").exists() {
            return true;
        }
        if depth >= max_depth {
            break;
        }
        cur = p.parent();
        depth += 1;
    }
    false
}

/// 将 `git status --porcelain=v1` 输出解析为变更条目。
pub fn parse_status_porcelain(output: &str, limit: usize) -> Vec<GitChangeEntry> {
    let mut out = Vec::new();
    for line in output.lines() {
        if out.len() >= limit || line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let x = bytes[0] as char;
        let y = bytes[1] as char;
        let code = format!("{x}{y}");
        let raw_path = line[3..].trim();
        if raw_path.is_empty() {
            continue;
        }
        let path = raw_path
            .rsplit_once(" -> ")
            .map(|(_, new)| new.trim().to_owned())
            .unwrap_or_else(|| raw_path.to_owned());
        let untracked = code == "??";
        let conflicted = x == 'U' || y == 'U' || code == "AA" || code == "DD";
        let (status_label, short_code) = if untracked {
            ("未跟踪", '?')
        } else if conflicted {
            ("冲突", 'U')
        } else if code.contains('R') {
            ("重命名", 'R')
        } else if code.contains('C') {
            ("复制", 'C')
        } else if code.contains('D') {
            ("删除", 'D')
        } else if code.contains('A') {
            ("新增", 'A')
        } else if code.contains('T') {
            ("类型变更", 'T')
        } else if code.contains('M') {
            ("修改", 'M')
        } else {
            ("变更", 'M')
        };
        out.push(GitChangeEntry {
            path,
            status_label: status_label.to_owned(),
            staged: x != ' ' && x != '?',
            status_code: code,
            additions: None,
            deletions: None,
            conflicted,
            untracked,
            short_code,
        });
    }
    out
}

fn normalize_numstat_path(raw: &str) -> String {
    let trimmed = raw.trim();
    if let (Some(open), Some(close)) = (trimmed.find('{'), trimmed.find('}')) {
        if open < close {
            if let Some((_, rhs)) = trimmed[open + 1..close].split_once(" => ") {
                let mut out = String::with_capacity(trimmed.len());
                out.push_str(&trimmed[..open]);
                out.push_str(rhs.trim());
                out.push_str(&trimmed[close + 1..]);
                return out.replace("//", "/");
            }
        }
    }
    trimmed
        .rsplit_once(" => ")
        .map(|(_, rhs)| rhs.trim().to_owned())
        .unwrap_or_else(|| trimmed.to_owned())
}

/// 解析 `git diff --numstat` 输出，返回 `path -> (additions, deletions)`。
pub fn parse_numstat(output: &str) -> HashMap<String, (usize, usize)> {
    let mut map = HashMap::new();
    for line in output.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(add_s), Some(del_s), Some(raw_path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(add), Ok(del)) = (add_s.parse::<usize>(), del_s.parse::<usize>()) else {
            continue;
        };
        let clean = normalize_numstat_path(raw_path);
        if !clean.is_empty() {
            map.insert(clean, (add, del));
        }
    }
    map
}

/// 解析 `git log --format=%H%x1f%h%x1f%s%x1f%cr%x1f%an` 输出。
pub fn parse_recent_commits(output: &str, unpushed_count: usize) -> Vec<GitCommitSummary> {
    output
        .lines()
        .enumerate()
        .filter_map(|(idx, line)| {
            let mut fields = line.split('\x1f');
            let full_oid = fields.next()?.trim();
            let oid = fields.next()?.trim();
            let subject = fields.next()?.trim();
            let relative_time = fields.next().unwrap_or("").trim();
            let author = fields.next().unwrap_or("").trim();
            if full_oid.is_empty() || oid.is_empty() {
                return None;
            }
            Some(GitCommitSummary {
                oid: oid.to_owned(),
                full_oid: full_oid.to_owned(),
                subject: subject.to_owned(),
                relative_time: relative_time.to_owned(),
                author: author.to_owned(),
                unpushed: idx < unpushed_count,
            })
        })
        .collect()
}

/// 解析 `git stash list --format=%gd%x1f%s%x1f%cr` 输出。
pub fn parse_stash_list(output: &str) -> Vec<GitStashEntry> {
    output
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\x1f');
            let stash_ref = fields.next()?.trim();
            let message = fields.next().unwrap_or("").trim();
            let relative_time = fields.next().unwrap_or("").trim();
            if stash_ref.is_empty() {
                return None;
            }
            Some(GitStashEntry {
                stash_ref: stash_ref.to_owned(),
                message: message.to_owned(),
                relative_time: relative_time.to_owned(),
            })
        })
        .collect()
}

/// 解析 `git show --name-status` 与 `--numstat` 合并后的提交文件列表。
pub fn parse_commit_files(name_status_out: &str, numstat_out: &str) -> Vec<GitCommitFile> {
    let stats = parse_numstat(numstat_out);
    name_status_out
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let code = parts.next()?.trim();
            let p1 = parts.next()?.trim();
            let path = parts.next().map(str::trim).unwrap_or(p1);
            if code.is_empty() || path.is_empty() {
                return None;
            }
            let (additions, deletions) = stats
                .get(path)
                .map(|(a, d)| (Some(*a), Some(*d)))
                .unwrap_or((None, None));
            Some(GitCommitFile {
                path: path.to_owned(),
                status_code: code.chars().next().unwrap_or('M').to_string(),
                additions,
                deletions,
            })
        })
        .collect()
}

/// `git status --porcelain=v2 --branch` 解析结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PorcelainV2Status {
    pub branch: String,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub changes: Vec<GitChangeEntry>,
}

fn change_from_xy(x: char, y: char, path: String) -> GitChangeEntry {
    let nx = if x == '.' { ' ' } else { x };
    let ny = if y == '.' { ' ' } else { y };
    let code = format!("{nx}{ny}");
    let untracked = code == "??";
    let conflicted = nx == 'U' || ny == 'U' || code == "AA" || code == "DD";
    let (status_label, short_code) = if untracked {
        ("未跟踪", '?')
    } else if conflicted {
        ("冲突", 'U')
    } else if code.contains('R') {
        ("重命名", 'R')
    } else if code.contains('C') {
        ("复制", 'C')
    } else if code.contains('D') {
        ("删除", 'D')
    } else if code.contains('A') {
        ("新增", 'A')
    } else if code.contains('T') {
        ("类型变更", 'T')
    } else if code.contains('M') {
        ("修改", 'M')
    } else {
        ("变更", 'M')
    };
    GitChangeEntry {
        path,
        status_label: status_label.to_owned(),
        staged: nx != ' ' && nx != '?',
        status_code: code,
        additions: None,
        deletions: None,
        conflicted,
        untracked,
        short_code,
    }
}

/// 解析 `git status --porcelain=v2 --branch` 输出，1 次命令提取分支、上游、ahead/behind 与变更。
pub fn parse_status_porcelain_v2(output: &str, limit: usize) -> Option<PorcelainV2Status> {
    let mut oid: Option<String> = None;
    let mut head: Option<String> = None;
    let mut upstream: Option<String> = None;
    let mut ahead = 0usize;
    let mut behind = 0usize;
    let mut changes = Vec::new();

    for line in output.lines() {
        if let Some(rest) = line.strip_prefix("# branch.oid ") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() && trimmed != "(initial)" {
                oid = Some(trimmed.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.head ") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                head = Some(trimmed.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.upstream ") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                upstream = Some(trimmed.to_owned());
            }
        } else if let Some(rest) = line.strip_prefix("# branch.ab ") {
            for tok in rest.split_whitespace() {
                if let Some(n) = tok.strip_prefix('+') {
                    ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = tok.strip_prefix('-') {
                    behind = n.parse().unwrap_or(0);
                }
            }
        } else if changes.len() >= limit {
            continue;
        } else if let Some(rest) = line.strip_prefix("1 ") {
            let mut it = rest.splitn(8, ' ');
            let Some(xy) = it.next() else { continue };
            let Some(path) = it.nth(6) else { continue };
            let mut chars = xy.chars();
            let (Some(x), Some(y)) = (chars.next(), chars.next()) else {
                continue;
            };
            if !path.is_empty() {
                changes.push(change_from_xy(x, y, path.to_owned()));
            }
        } else if let Some(rest) = line.strip_prefix("2 ") {
            let mut it = rest.splitn(9, ' ');
            let Some(xy) = it.next() else { continue };
            let Some(paths) = it.nth(7) else { continue };
            let new_path = paths.split('\t').next().unwrap_or(paths);
            let mut chars = xy.chars();
            let (Some(x), Some(y)) = (chars.next(), chars.next()) else {
                continue;
            };
            if !new_path.is_empty() {
                changes.push(change_from_xy(x, y, new_path.to_owned()));
            }
        } else if let Some(rest) = line.strip_prefix("u ") {
            let mut it = rest.splitn(10, ' ');
            let Some(xy) = it.next() else { continue };
            let Some(path) = it.nth(8) else { continue };
            let mut chars = xy.chars();
            let (Some(x), Some(y)) = (chars.next(), chars.next()) else {
                continue;
            };
            if !path.is_empty() {
                changes.push(change_from_xy(x, y, path.to_owned()));
            }
        } else if let Some(path) = line.strip_prefix("? ") {
            if !path.is_empty() {
                changes.push(change_from_xy('?', '?', path.to_owned()));
            }
        }
    }

    let branch = match head.as_deref() {
        Some("(detached)") => {
            let short = oid
                .as_deref()
                .map(|s| s.chars().take(7).collect::<String>())
                .unwrap_or_else(|| "HEAD".to_owned());
            format!("({short})")
        }
        Some(name) => name.to_owned(),
        None => return None,
    };

    Some(PorcelainV2Status {
        branch,
        upstream,
        ahead,
        behind,
        changes,
    })
}

/// 按需读取最近分支列表（供分支切换菜单懒加载）。
pub fn list_branches(dir: &Path) -> AppResult<Vec<GitBranchEntry>> {
    let out = run_git_readonly_checked(
        dir,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--count=20",
            "--format=%(refname:short)|%(committerdate:relative)",
            "refs/heads",
        ],
        "获取分支列表失败",
    )?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let (name, rel) = line.split_once('|')?;
            let name = name.trim();
            if name.is_empty() {
                return None;
            }
            Some(GitBranchEntry {
                name: name.to_owned(),
                relative_time: rel.trim().to_owned(),
            })
        })
        .collect())
}

/// 按需读取最近提交历史（供提交历史抽屉展开时懒加载）。
pub fn list_recent_commits(
    dir: &Path,
    unpushed_count: usize,
    limit: usize,
) -> AppResult<Vec<GitCommitSummary>> {
    let lim = limit.clamp(1, 100).to_string();
    let out = run_git_readonly_checked(
        dir,
        &["log", "-n", &lim, "--format=%H%x1f%h%x1f%s%x1f%cr%x1f%an"],
        "读取提交历史失败",
    )?;
    Ok(parse_recent_commits(&out, unpushed_count))
}

fn read_numstat(dir: &Path, cached: bool) -> HashMap<String, (usize, usize)> {
    let mut cmd = git_readonly_command(dir);
    cmd.arg("diff");
    if cached {
        cmd.arg("--cached");
    }
    cmd.arg("--numstat");
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_numstat(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}

fn merge_numstat(
    changes: &mut [GitChangeEntry],
    unstaged: &HashMap<String, (usize, usize)>,
    staged: &HashMap<String, (usize, usize)>,
) {
    for entry in changes {
        let stats = if entry.staged {
            staged
                .get(&entry.path)
                .or_else(|| unstaged.get(&entry.path))
        } else {
            unstaged.get(&entry.path)
        };
        if let Some(&(add, del)) = stats {
            entry.additions = Some(add);
            entry.deletions = Some(del);
        }
    }
}

/// 极速探测 Git 状态：1 次 `porcelain=v2 --branch` 拿齐分支/上游/ab/变更，
/// 仅在有变更或无上游时并行补 `numstat` / `remote`（不跑 `log`/`stash`/`for-each-ref`/`worktree`）。
pub fn detect_git_repo_fast(dir: &Path) -> Option<GitRepoInfo> {
    if !git_dir_available(dir) {
        return None;
    }
    if wsl_target_for_dir(dir).is_none() && !has_dot_git_upwards(dir, 6) {
        return None;
    }
    let out = git_readonly_command(dir)
        .args([
            "status",
            "--porcelain=v2",
            "--branch",
            "--untracked-files=normal",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let mut parsed = parse_status_porcelain_v2(&String::from_utf8_lossy(&out.stdout), 300)?;
    let need_unstaged = parsed.changes.iter().any(|c| !c.staged && !c.untracked);
    let need_staged = parsed.changes.iter().any(|c| c.staged);
    let need_remote = parsed.upstream.is_none();

    let (unstaged, staged, has_remote) = std::thread::scope(|s| {
        let u = need_unstaged.then(|| s.spawn(|| read_numstat(dir, false)));
        let st = need_staged.then(|| s.spawn(|| read_numstat(dir, true)));
        let r = need_remote.then(|| {
            s.spawn(|| {
                git_readonly_command(dir)
                    .arg("remote")
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .is_some_and(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
            })
        });
        (
            u.and_then(|h| h.join().ok()).unwrap_or_default(),
            st.and_then(|h| h.join().ok()).unwrap_or_default(),
            r.and_then(|h| h.join().ok()).unwrap_or(true),
        )
    });
    merge_numstat(&mut parsed.changes, &unstaged, &staged);

    Some(GitRepoInfo {
        branch: parsed.branch,
        upstream: parsed.upstream,
        has_remote,
        ahead: parsed.ahead,
        behind: parsed.behind,
        last_commit_subject: None,
        changes: parsed.changes,
        branches: Vec::new(),
        recent_commits: Vec::new(),
        stashes: Vec::new(),
    })
}

/// 探测指定目录是否为本地 Git 仓库，并行读取分支、历史与储藏（完整版）。
/// 若目录不存在、非 Git 仓库或系统未安装 `git`，优雅返回 `None`。
pub fn detect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    let mut info = detect_git_repo_fast(dir)?;
    let ahead = info.ahead;
    let (branches, recent_commits, stashes) = std::thread::scope(|s| {
        let b = s.spawn(|| list_branches(dir).unwrap_or_default());
        let c = s.spawn(|| list_recent_commits(dir, ahead, 20).unwrap_or_default());
        let st = s.spawn(|| {
            git_command(dir)
                .args(["stash", "list", "--format=%gd%x1f%s%x1f%cr"])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| parse_stash_list(&String::from_utf8_lossy(&o.stdout)))
                .unwrap_or_default()
        });
        (
            b.join().unwrap_or_default(),
            c.join().unwrap_or_default(),
            st.join().unwrap_or_default(),
        )
    });
    info.last_commit_subject = recent_commits.first().map(|c| c.subject.clone());
    info.branches = branches;
    info.recent_commits = recent_commits;
    info.stashes = stashes;
    Some(info)
}

/// 在本地 Git 仓库中切换分支，或从当前 HEAD 创建并切换到新分支。
pub fn checkout_or_create_branch(dir: &Path, raw_name: &str, create: bool) -> AppResult<()> {
    if !git_dir_available(dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", dir.display()),
        ));
    }
    let name = validate_branch_name(raw_name)?;
    let mut cmd = git_command(dir);
    cmd.arg("checkout");
    if create {
        cmd.arg("-b").arg(&name);
    } else {
        cmd.arg(&name).arg("--");
    }
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行 git checkout 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                format!("切换分支 {name} 失败")
            } else {
                stderr
            },
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeInfo {
    pub path: String,
    pub head: String,
    pub branch: Option<String>,
    pub detached: bool,
}

/// 解析 `git worktree list --porcelain` 输出。
pub fn parse_worktree_porcelain(output: &str) -> Vec<GitWorktreeInfo> {
    let mut items = Vec::new();
    let mut cur_path: Option<String> = None;
    let mut cur_head = String::new();
    let mut cur_branch: Option<String> = None;
    let mut cur_detached = false;

    let flush = |items: &mut Vec<GitWorktreeInfo>,
                 path: &mut Option<String>,
                 head: &mut String,
                 branch: &mut Option<String>,
                 detached: &mut bool| {
        if let Some(p) = path.take() {
            items.push(GitWorktreeInfo {
                path: p,
                head: std::mem::take(head),
                branch: branch.take(),
                detached: *detached,
            });
            *detached = false;
        }
    };

    for raw in output.lines() {
        let line = raw.trim();
        if line.is_empty() {
            flush(
                &mut items,
                &mut cur_path,
                &mut cur_head,
                &mut cur_branch,
                &mut cur_detached,
            );
            continue;
        }
        if let Some(p) = line.strip_prefix("worktree ") {
            flush(
                &mut items,
                &mut cur_path,
                &mut cur_head,
                &mut cur_branch,
                &mut cur_detached,
            );
            cur_path = Some(p.trim().to_owned());
        } else if let Some(h) = line.strip_prefix("HEAD ") {
            cur_head = h.trim().to_owned();
        } else if let Some(b) = line.strip_prefix("branch ") {
            let trimmed = b.trim();
            let short = trimmed
                .strip_prefix("refs/heads/")
                .unwrap_or(trimmed)
                .to_owned();
            cur_branch = Some(short);
        } else if line == "detached" {
            cur_detached = true;
        }
    }
    flush(
        &mut items,
        &mut cur_path,
        &mut cur_head,
        &mut cur_branch,
        &mut cur_detached,
    );
    items
}

fn extract_patch_path(chunk: &str) -> Option<String> {
    let mut header_fallback: Option<String> = None;
    let mut minus_fallback: Option<String> = None;
    for raw_line in chunk.lines() {
        let line = raw_line.trim_end_matches('\r');
        if let Some(rest) = line.strip_prefix("+++ ") {
            if rest != "/dev/null" {
                let path = rest.strip_prefix("b/").unwrap_or(rest);
                if !path.is_empty() {
                    return Some(path.to_owned());
                }
            }
        } else if let Some(rest) = line.strip_prefix("--- ") {
            if rest != "/dev/null" {
                let path = rest.strip_prefix("a/").unwrap_or(rest);
                if !path.is_empty() {
                    minus_fallback = Some(path.to_owned());
                }
            }
        } else if header_fallback.is_none() {
            if let Some(rest) = line.strip_prefix("diff --git ") {
                if let Some((_, b_side)) = rest.rsplit_once(" b/") {
                    if !b_side.is_empty() {
                        header_fallback = Some(b_side.to_owned());
                    }
                }
            }
        } else if line.starts_with("@@") {
            break;
        }
    }
    minus_fallback.or(header_fallback)
}

/// 将整仓 `git diff` 输出按 `diff --git ` 边界拆分为 `相对路径 -> 单文件 unified patch`。
pub fn split_unified_diff_by_file(raw: &str) -> std::collections::HashMap<String, String> {
    let mut map = std::collections::HashMap::new();
    let mut start: Option<usize> = None;
    let mut offset = 0usize;
    for segment in raw.split_inclusive('\n') {
        if segment.starts_with("diff --git ") {
            if let Some(prev) = start {
                let chunk = &raw[prev..offset];
                if let Some(path) = extract_patch_path(chunk) {
                    map.insert(path, chunk.to_owned());
                }
            }
            start = Some(offset);
        }
        offset += segment.len();
    }
    if let Some(prev) = start {
        let chunk = &raw[prev..];
        if let Some(path) = extract_patch_path(chunk) {
            map.insert(path, chunk.to_owned());
        }
    }
    map
}

const MAX_BATCH_DIFF_BYTES: usize = 4 * 1024 * 1024;

/// 单次启动 `git diff [--cached]` 批量读取并按文件拆分（超过 4 MiB 时返回空映射，改由单文件按需读取）。
pub fn batch_file_diffs(
    dir: &Path,
    staged: bool,
) -> AppResult<std::collections::HashMap<String, String>> {
    if !git_dir_available(dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", dir.display()),
        ));
    }
    let mut cmd = git_readonly_command(dir);
    cmd.args(["-c", "core.quotepath=false", "diff"]);
    if staged {
        cmd.arg("--cached");
    }
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行批量 git diff 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                "批量读取文件差异失败".to_owned()
            } else {
                stderr
            },
        ));
    }
    if out.stdout.len() > MAX_BATCH_DIFF_BYTES {
        return Ok(std::collections::HashMap::new());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    Ok(split_unified_diff_by_file(&text))
}

/// 读取单个工作区/暂存区文件的 `git diff` 文本（供右侧 Git 面板内联预览）。
pub fn file_diff(dir: &Path, rel_path: &str, staged: bool) -> AppResult<String> {
    if !git_dir_available(dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", dir.display()),
        ));
    }
    let clean = rel_path.trim();
    if clean.is_empty() || clean.starts_with('-') {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "无效的文件路径".to_owned(),
        ));
    }
    let mut cmd = git_readonly_command(dir);
    cmd.arg("diff");
    if staged {
        cmd.arg("--cached");
    }
    cmd.arg("--").arg(clean);
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行 git diff 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                format!("读取 {clean} 差异失败")
            } else {
                stderr
            },
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// 列出当前仓库关联的全部 Git Worktree。
pub fn list_worktrees(repo_dir: &Path) -> AppResult<Vec<GitWorktreeInfo>> {
    if !git_dir_available(repo_dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", repo_dir.display()),
        ));
    }
    let out = git_command(repo_dir)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("执行 git worktree list 失败：{e}"),
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                "获取 worktree 列表失败".to_owned()
            } else {
                stderr
            },
        ));
    }
    Ok(parse_worktree_porcelain(&String::from_utf8_lossy(
        &out.stdout,
    )))
}

fn ensure_worktree_parent(repo_dir: &Path, target_dir: &Path) -> AppResult<()> {
    let Some(parent) = target_dir.parent() else {
        return Ok(());
    };
    if let Some((distro, _)) = wsl_target_for_dir(repo_dir) {
        let parent_arg = git_path_arg(repo_dir, parent);
        let mut cmd = Command::new(resolve_wsl_executable());
        cmd.args([
            "-d",
            distro.as_str(),
            "--exec",
            "mkdir",
            "-p",
            parent_arg.as_str(),
        ])
        .env("WSL_UTF8", "1");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output().map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("在 WSL 中创建 worktree 父目录失败：{e}"),
            )
        })?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
            return Err(AppError::new(
                AppErrorCode::SessionCwdNotFound,
                if stderr.is_empty() {
                    format!("创建 worktree 父目录失败：{parent_arg}")
                } else {
                    stderr
                },
            ));
        }
        return Ok(());
    }
    if !parent.exists() {
        std::fs::create_dir_all(parent).map_err(|e| {
            AppError::new(
                AppErrorCode::SessionCwdNotFound,
                format!("创建 worktree 父目录失败：{e}"),
            )
        })?;
    }
    Ok(())
}

/// 在目标目录创建新分支的独立 Git Worktree（供并行会话隔离工作区）。
pub fn create_worktree(repo_dir: &Path, raw_branch: &str, target_dir: &Path) -> AppResult<()> {
    if !git_dir_available(repo_dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", repo_dir.display()),
        ));
    }
    let is_wsl = wsl_target_for_dir(repo_dir).is_some();
    if !is_wsl && target_dir.exists() {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("目标 worktree 目录已存在：{}", target_dir.display()),
        ));
    }
    let branch = validate_branch_name(raw_branch)?;
    ensure_worktree_parent(repo_dir, target_dir)?;
    let target_arg = git_path_arg(repo_dir, target_dir);
    let out = git_command(repo_dir)
        .args(["worktree", "add", "-b", &branch])
        .arg(&target_arg)
        .output()
        .map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("执行 git worktree add 失败：{e}"),
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                format!("创建 worktree 分支 {branch} 失败")
            } else {
                stderr
            },
        ));
    }
    Ok(())
}

/// 安全移除 Git Worktree（不传递 `--force`，拒绝强删包含未提交改动的目录）。
pub fn remove_worktree(repo_dir: &Path, target_dir: &Path) -> AppResult<()> {
    if !git_dir_available(repo_dir) {
        return Err(AppError::new(
            AppErrorCode::SessionCwdNotFound,
            format!("项目目录不存在：{}", repo_dir.display()),
        ));
    }
    let target_arg = git_path_arg(repo_dir, target_dir);
    let out = git_command(repo_dir)
        .args(["worktree", "remove"])
        .arg(&target_arg)
        .output()
        .map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("执行 git worktree remove 失败：{e}"),
            )
        })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                "移除 worktree 失败（请确认目录无未提交改动）".to_owned()
            } else {
                stderr
            },
        ));
    }
    Ok(())
}

/// 暂存指定相对路径列表（使用 `--` 分隔防止参数注入）。
pub fn stage_paths(dir: &Path, paths: &[String]) -> AppResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    ensure_git_dir(dir)?;
    let mut cmd = git_command(dir);
    cmd.arg("add").arg("--");
    for p in paths {
        cmd.arg(validate_rel_path(p)?);
    }
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行 git add 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if stderr.is_empty() {
                "暂存文件失败".to_owned()
            } else {
                stderr
            },
        ));
    }
    Ok(())
}

/// 暂存工作区全部更改。
pub fn stage_all(dir: &Path) -> AppResult<()> {
    run_git_checked(dir, &["add", "-A"], "暂存全部更改失败")?;
    Ok(())
}

/// 取消暂存指定相对路径列表。
pub fn unstage_paths(dir: &Path, paths: &[String]) -> AppResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    ensure_git_dir(dir)?;
    let mut cmd = git_command(dir);
    cmd.args(["reset", "HEAD", "--"]);
    for p in paths {
        cmd.arg(validate_rel_path(p)?);
    }
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行 git reset 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        // 尚无任何提交时回退到 git rm --cached
        let mut fallback = git_command(dir);
        fallback.args(["rm", "--cached", "-r", "--"]);
        for p in paths {
            fallback.arg(validate_rel_path(p)?);
        }
        let fb_out = fallback.output().map_err(|e| {
            AppError::new(
                AppErrorCode::AdapterSpawnFailed,
                format!("取消暂存失败：{e}"),
            )
        })?;
        if !fb_out.status.success() {
            let stderr = String::from_utf8_lossy(&fb_out.stderr).trim().to_owned();
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                if stderr.is_empty() {
                    "取消暂存失败".to_owned()
                } else {
                    stderr
                },
            ));
        }
    }
    Ok(())
}

/// 取消暂存区全部更改。
pub fn unstage_all(dir: &Path) -> AppResult<()> {
    let _ = run_git_checked(dir, &["reset", "HEAD"], "取消暂存失败")?;
    Ok(())
}

/// 回滚单个文件的未暂存更改（未跟踪文件使用 `git clean -f --` 清理）。
pub fn discard_path(dir: &Path, rel_path: &str, untracked: bool) -> AppResult<()> {
    let clean = validate_rel_path(rel_path)?;
    if untracked {
        run_git_checked(dir, &["clean", "-f", "--", clean], "清理未跟踪文件失败")?;
    } else {
        run_git_checked(dir, &["checkout", "--", clean], "回滚文件更改失败")?;
    }
    Ok(())
}

/// 读取最近一次提交的完整说明（用于 Amend 回填）。
pub fn last_commit_message(dir: &Path) -> AppResult<String> {
    let out = run_git_readonly_checked(dir, &["log", "-1", "--format=%B"], "读取上次提交信息失败")?;
    Ok(out.trim_end().to_owned())
}

/// 提交更改，返回 `(short_oid, subject)`。
pub fn commit_changes(
    dir: &Path,
    message: &str,
    amend: bool,
    stage_all_if_empty: bool,
) -> AppResult<(String, String)> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            AppErrorCode::InputEmpty,
            "请先填写提交信息".to_owned(),
        ));
    }
    ensure_git_dir(dir)?;
    if stage_all_if_empty && !amend {
        let has_staged = git_command(dir)
            .args(["diff", "--cached", "--quiet"])
            .status()
            .map_err(|e| {
                AppError::new(
                    AppErrorCode::AdapterSpawnFailed,
                    format!("检查暂存区失败：{e}"),
                )
            })?;
        // exit 0 表示暂存区为空
        if has_staged.success() {
            stage_all(dir)?;
        }
    }
    let mut cmd = git_command(dir);
    cmd.arg("commit");
    if amend {
        cmd.arg("--amend");
    }
    cmd.args(["-m", trimmed]);
    let out = cmd.output().map_err(|e| {
        AppError::new(
            AppErrorCode::AdapterSpawnFailed,
            format!("执行 git commit 失败：{e}"),
        )
    })?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_owned();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let msg = if !stderr.is_empty() { stderr } else { stdout };
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            if msg.is_empty() {
                "提交失败".to_owned()
            } else {
                msg
            },
        ));
    }
    let oid = run_git_checked(dir, &["rev-parse", "--short", "HEAD"], "读取提交号失败")?
        .trim()
        .to_owned();
    let subject = trimmed.lines().next().unwrap_or(trimmed).trim().to_owned();
    Ok((oid, subject))
}

/// 安全撤销最近一次提交（`git reset --soft HEAD~1`，改动保留在暂存区），返回原提交说明。
pub fn undo_last_commit(dir: &Path) -> AppResult<String> {
    let msg = last_commit_message(dir)?;
    run_git_checked(dir, &["reset", "--soft", "HEAD~1"], "撤销上次提交失败")?;
    Ok(msg)
}

/// 获取远程更新（`git fetch`）。
pub fn git_fetch(dir: &Path) -> AppResult<()> {
    run_git_checked(dir, &["fetch"], "获取远程更新失败")?;
    Ok(())
}

/// 拉取当前分支上游更新（`git pull`）。
pub fn git_pull(dir: &Path) -> AppResult<()> {
    run_git_checked(dir, &["pull"], "拉取失败")?;
    Ok(())
}

/// 推送当前分支（严禁 `--force`；`set_upstream` 为真时执行 `git push -u origin HEAD`）。
pub fn git_push(dir: &Path, set_upstream: bool) -> AppResult<()> {
    if set_upstream {
        run_git_checked(dir, &["push", "-u", "origin", "HEAD"], "发布分支失败")?;
    } else {
        run_git_checked(dir, &["push"], "推送失败")?;
    }
    Ok(())
}

/// 与上游同步：先拉取再推送（严禁 `--force`）。
pub fn git_sync(dir: &Path) -> AppResult<()> {
    git_pull(dir)?;
    git_push(dir, false)?;
    Ok(())
}

/// 初始化新的本地 Git 仓库（`git init`）。
pub fn init_repository(dir: &Path) -> AppResult<()> {
    run_git_checked(dir, &["init"], "初始化 Git 仓库失败")?;
    Ok(())
}

/// 读取指定提交变更的文件列表与增删行数。
pub fn commit_files(dir: &Path, raw_oid: &str) -> AppResult<Vec<GitCommitFile>> {
    let oid = validate_commit_oid(raw_oid)?;
    let name_status = run_git_readonly_checked(
        dir,
        &["show", "--pretty=format:", "--name-status", oid],
        "读取提交文件列表失败",
    )?;
    let numstat = run_git_readonly_checked(
        dir,
        &["show", "--pretty=format:", "--numstat", oid],
        "读取提交增删行数失败",
    )?;
    Ok(parse_commit_files(&name_status, &numstat))
}

/// 读取指定提交中单个文件的差异文本。
pub fn commit_file_diff(dir: &Path, raw_oid: &str, raw_path: &str) -> AppResult<String> {
    let oid = validate_commit_oid(raw_oid)?;
    let clean = validate_rel_path(raw_path)?;
    run_git_readonly_checked(
        dir,
        &["show", "--pretty=format:", oid, "--", clean],
        "读取提交差异失败",
    )
}

/// 储藏当前工作区更改（含未跟踪文件）。
pub fn stash_push(dir: &Path, message: Option<&str>) -> AppResult<()> {
    let msg = message.map(str::trim).filter(|s| !s.is_empty());
    if let Some(m) = msg {
        run_git_checked(dir, &["stash", "push", "-u", "-m", m], "储藏更改失败")?;
    } else {
        run_git_checked(dir, &["stash", "push", "-u"], "储藏更改失败")?;
    }
    Ok(())
}

/// 应用或弹出指定储藏。
pub fn stash_apply(dir: &Path, raw_ref: &str, pop: bool) -> AppResult<()> {
    let stash_ref = validate_stash_ref(raw_ref)?;
    let sub = if pop { "pop" } else { "apply" };
    run_git_checked(dir, &["stash", sub, stash_ref], "应用储藏失败")?;
    Ok(())
}

/// 删除指定储藏。
pub fn stash_drop(dir: &Path, raw_ref: &str) -> AppResult<()> {
    let stash_ref = validate_stash_ref(raw_ref)?;
    run_git_checked(dir, &["stash", "drop", stash_ref], "删除储藏失败")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("arcpi-git-{tag}-{nanos}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn wsl_git_paths_map_to_distro_posix_paths() {
        let repo = Path::new(r"\\wsl.localhost\Ubuntu-24.04\home\dev\app");
        let target = Path::new(r"\\wsl.localhost\Ubuntu-24.04\home\dev\app-worktrees\s1");
        assert_eq!(
            wsl_target_for_dir(repo),
            Some(("Ubuntu-24.04".to_owned(), "/home/dev/app".to_owned()))
        );
        assert_eq!(git_path_arg(repo, target), "/home/dev/app-worktrees/s1");
        assert_eq!(
            git_path_arg(repo, Path::new("/home/dev/other")),
            "/home/dev/other"
        );
        assert_eq!(
            git_path_arg(Path::new(r"C:\repo"), Path::new(r"C:\repo-wt")),
            r"C:\repo-wt"
        );
        // 不存在的 WSL 路径交由发行版内 git 判定，不因 Windows 侧 is_dir 预检被拒。
        assert!(git_dir_available(Path::new(
            r"\\wsl.localhost\Ubuntu-24.04\definitely-missing"
        )));
    }

    #[test]
    fn parse_status_porcelain_handles_modified_added_untracked_and_rename() {
        let out = " M README.md\nA  src/new.rs\n?? notes.txt\nR  old.rs -> new.rs\nMM both.rs\n";
        let changes = parse_status_porcelain(out, 200);
        assert_eq!(changes.len(), 5);
        assert_eq!(changes[0].status_label, "修改");
        assert!(!changes[0].staged);
        assert_eq!(changes[1].status_label, "新增");
        assert!(changes[1].staged);
        assert_eq!(changes[2].status_label, "未跟踪");
        assert_eq!(changes[3].path, "new.rs");
        assert_eq!(changes[3].status_label, "重命名");
        assert!(changes[4].staged && changes[4].status_label == "修改");
        assert_eq!(parse_status_porcelain(out, 2).len(), 2);
    }

    #[test]
    fn validate_branch_name_rejects_injection_and_invalid_refs() {
        assert_eq!(
            validate_branch_name("feat/git-ui").unwrap(),
            "feat/git-ui".to_owned()
        );
        for bad in [
            "",
            "   ",
            "-b",
            "--force",
            "a..b",
            "bad branch",
            "bad:name",
            "refs/x.lock",
            "/leading",
            "trailing/",
            "a@{0}",
        ] {
            assert!(
                validate_branch_name(bad).is_err(),
                "expected invalid branch: {bad:?}"
            );
        }
    }

    #[test]
    fn detect_git_repo_on_non_repo_returns_none() {
        let dir = make_temp_dir("non-repo");
        assert!(detect_git_repo(&dir).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detect_and_switch_branch_in_temp_git_repo() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = make_temp_dir("repo");
        let run = |args: &[&str]| {
            let status = git_command(&dir).args(args).status().unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "test@arcpi.local"]);
        run(&["config", "user.name", "ArcPi Test"]);
        fs::write(dir.join("README.md"), "hello\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "init"]);

        let info = detect_git_repo(&dir).expect("should detect git repo");
        assert_eq!(info.branch, "main");
        assert_eq!(info.ahead, 0);
        assert_eq!(info.behind, 0);
        assert!(info.changes.is_empty());
        assert!(info.branches.iter().any(|b| b.name == "main"));

        // 工作区修改与未跟踪文件应进入只读变更列表（不执行暂存/提交）
        fs::write(dir.join("README.md"), "hello changed\n").unwrap();
        fs::write(dir.join("new-file.txt"), "new\n").unwrap();
        let dirty = detect_git_repo(&dir).expect("detect dirty repo");
        assert!(dirty
            .changes
            .iter()
            .any(|c| c.path == "README.md" && c.status_label == "修改"));
        assert!(dirty
            .changes
            .iter()
            .any(|c| c.path == "new-file.txt" && c.status_label == "未跟踪"));
        run(&["add", "new-file.txt"]);
        let staged = detect_git_repo(&dir).expect("detect staged repo");
        assert!(staged
            .changes
            .iter()
            .any(|c| c.path == "new-file.txt" && c.staged && c.status_label == "新增"));

        checkout_or_create_branch(&dir, "feat/test-branch", true).unwrap();
        let after = detect_git_repo(&dir).expect("should detect after checkout");
        assert_eq!(after.branch, "feat/test-branch");

        checkout_or_create_branch(&dir, "main", false).unwrap();
        let back = detect_git_repo(&dir).expect("should detect back on main");
        assert_eq!(back.branch, "main");

        let diff_out = file_diff(&dir, "README.md", false).unwrap();
        assert!(diff_out.contains("+hello changed"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_worktree_porcelain_extracts_entries() {
        let sample = "worktree E:/repo\nHEAD abcdef1\nbranch refs/heads/main\n\nworktree E:/repo-wt\nHEAD 1234567\ndetached\n";
        let list = parse_worktree_porcelain(sample);
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].branch.as_deref(), Some("main"));
        assert!(!list[0].detached);
        assert!(list[1].detached);
        assert!(list[1].branch.is_none());
    }

    #[test]
    fn create_list_and_remove_worktree_in_temp_git_repo() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = make_temp_dir("wt-repo");
        let wt_dir = make_temp_dir("wt-parent").join("session-1");
        let run = |args: &[&str]| {
            let status = git_command(&dir).args(args).status().unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["init", "-b", "main"]);
        run(&["config", "user.email", "test@arcpi.local"]);
        run(&["config", "user.name", "ArcPi Test"]);
        fs::write(dir.join("README.md"), "hello\n").unwrap();
        run(&["add", "."]);
        run(&["commit", "-m", "init"]);

        create_worktree(&dir, "feat/wt-session", &wt_dir).unwrap();
        assert!(wt_dir.is_dir());
        let list = list_worktrees(&dir).unwrap();
        assert!(list
            .iter()
            .any(|w| w.branch.as_deref() == Some("feat/wt-session")));

        // 有未提交改动时拒绝静默强删
        let orig_bytes = fs::read(wt_dir.join("README.md")).unwrap();
        fs::write(wt_dir.join("README.md"), "dirty\n").unwrap();
        assert!(remove_worktree(&dir, &wt_dir).is_err());

        fs::write(wt_dir.join("README.md"), orig_bytes).unwrap();
        remove_worktree(&dir, &wt_dir).unwrap();
        assert!(!wt_dir.exists());

        let _ = fs::remove_dir_all(&dir);
        if let Some(parent) = wt_dir.parent() {
            let _ = fs::remove_dir_all(parent);
        }
    }

    #[test]
    fn parse_status_porcelain_v2_branch_and_entries() {
        let sample = "\
# branch.oid 05015d179b2679a4015196ecb3680bf5506ca1ce
# branch.head main
# branch.upstream origin/main
# branch.ab +2 -1
1 .M N... 100644 100644 100644 aaaa bbbb src/main.rs
2 R. N... 100644 100644 100644 aaaa bbbb R100 src/new.rs\tsrc/old.rs
u UU N... 100644 100644 100644 100644 aa bb cc src/conflict.rs
? notes.txt
";
        let parsed = parse_status_porcelain_v2(sample, 100).expect("should parse v2");
        assert_eq!(parsed.branch, "main");
        assert_eq!(parsed.upstream.as_deref(), Some("origin/main"));
        assert_eq!((parsed.ahead, parsed.behind), (2, 1));
        assert_eq!(parsed.changes.len(), 4);
        assert_eq!(parsed.changes[0].path, "src/main.rs");
        assert!(!parsed.changes[0].staged);
        assert_eq!(parsed.changes[0].short_code, 'M');
        assert_eq!(parsed.changes[1].path, "src/new.rs");
        assert!(parsed.changes[1].staged);
        assert_eq!(parsed.changes[1].short_code, 'R');
        assert!(parsed.changes[2].conflicted);
        assert!(parsed.changes[3].untracked);

        let detached = "# branch.oid abcdef123456\n# branch.head (detached)\n";
        let d = parse_status_porcelain_v2(detached, 10).expect("detached");
        assert_eq!(d.branch, "(abcdef1)");
        assert!(d.upstream.is_none());
    }

    #[test]
    fn parse_numstat_and_commit_stash_parsers() {
        let num =
            parse_numstat("12\t3\tsrc/main.rs\n-\t-\tassets/logo.png\n5\t0\t{old => new}.rs\n");
        assert_eq!(num.get("src/main.rs"), Some(&(12, 3)));
        assert_eq!(num.get("assets/logo.png"), None);
        assert_eq!(num.get("new.rs"), Some(&(5, 0)));

        let log = "0123456789abcdef\x1f0123456\x1ffeat: ui\x1f2 hours ago\x1fAlice\nfedcba9876543210\x1ffedcba9\x1ffix: core\x1f1 day ago\x1fBob\n";
        let commits = parse_recent_commits(log, 1);
        assert_eq!(commits.len(), 2);
        assert!(commits[0].unpushed);
        assert!(!commits[1].unpushed);
        assert_eq!(commits[0].subject, "feat: ui");

        let stashes = parse_stash_list("stash@{0}\x1fWIP on main\x1f5 minutes ago\n");
        assert_eq!(stashes.len(), 1);
        assert_eq!(stashes[0].stash_ref, "stash@{0}");
        assert_eq!(stashes[0].message, "WIP on main");

        let files = parse_commit_files("M\tsrc/main.rs\nA\tsrc/new.rs\n", "12\t3\tsrc/main.rs\n");
        assert_eq!(files.len(), 2);
        assert_eq!(files[0].additions, Some(12));
        assert_eq!(files[0].deletions, Some(3));
        assert_eq!(files[1].status_code, "A");
    }

    #[test]
    fn git_stage_commit_amend_undo_stash_and_history_work() {
        if Command::new("git").arg("--version").output().is_err() {
            return;
        }
        let dir = make_temp_dir("workflow");
        init_repository(&dir).unwrap();
        let run = |args: &[&str]| {
            let status = git_command(&dir).args(args).status().unwrap();
            assert!(status.success(), "git {args:?} failed");
        };
        run(&["config", "user.email", "test@arcpi.local"]);
        run(&["config", "user.name", "ArcPi Test"]);
        fs::write(dir.join("a.txt"), "one\n").unwrap();
        stage_all(&dir).unwrap();
        let (oid1, _) = commit_changes(&dir, "initial commit", false, false).unwrap();
        assert!(!oid1.is_empty());

        fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        let dirty = detect_git_repo(&dir).unwrap();
        assert_eq!(dirty.changes[0].additions, Some(1));
        assert_eq!(dirty.changes[0].deletions, Some(0));

        // 暂存 -> 取消暂存 -> 回滚
        stage_paths(&dir, &["a.txt".to_owned()]).unwrap();
        assert!(detect_git_repo(&dir).unwrap().changes[0].staged);
        unstage_paths(&dir, &["a.txt".to_owned()]).unwrap();
        assert!(!detect_git_repo(&dir).unwrap().changes[0].staged);
        discard_path(&dir, "a.txt", false).unwrap();
        assert!(detect_git_repo(&dir).unwrap().changes.is_empty());

        // 储藏 -> 应用并删除
        fs::write(dir.join("b.txt"), "wip\n").unwrap();
        stash_push(&dir, Some("save wip")).unwrap();
        let with_stash = detect_git_repo(&dir).unwrap();
        assert!(with_stash.changes.is_empty());
        assert_eq!(with_stash.stashes.len(), 1);
        stash_apply(&dir, "stash@{0}", true).unwrap();
        assert!(dir.join("b.txt").is_file());

        // 提交 -> Amend -> 历史查看 -> 撤销
        let (_, subj) = commit_changes(&dir, "second commit", false, true).unwrap();
        assert_eq!(subj, "second commit");
        commit_changes(&dir, "second amended", true, false).unwrap();
        assert_eq!(last_commit_message(&dir).unwrap(), "second amended");

        let info = detect_git_repo(&dir).unwrap();
        assert_eq!(info.recent_commits.len(), 2);
        let files = commit_files(&dir, &info.recent_commits[0].oid).unwrap();
        assert!(files.iter().any(|f| f.path == "b.txt"));
        let diff = commit_file_diff(&dir, &info.recent_commits[0].oid, "b.txt").unwrap();
        assert!(diff.contains("+wip"));

        let undone_msg = undo_last_commit(&dir).unwrap();
        assert_eq!(undone_msg, "second amended");
        assert!(detect_git_repo(&dir)
            .unwrap()
            .changes
            .iter()
            .any(|c| c.path == "b.txt" && c.staged));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parse_porcelain_v2_detached_non_ascii_oid_does_not_panic() {
        let raw = "# branch.oid 中文哈希测试值\n# branch.head (detached)\n";
        let parsed = parse_status_porcelain_v2(raw, 50);
        assert!(parsed.is_some());
        assert_eq!(parsed.unwrap().branch, "(中文哈希测试值)");
    }

    #[test]
    fn split_unified_diff_by_file_splits_multiple_files_cleanly() {
        let raw = concat!(
            "diff --git a/src/a.rs b/src/a.rs\n",
            "index 111..222 100644\n",
            "--- a/src/a.rs\n",
            "+++ b/src/a.rs\n",
            "@@ -1 +1 @@\n",
            "-old\n",
            "+new\n",
            "diff --git a/src/deleted.rs b/src/deleted.rs\n",
            "deleted file mode 100644\n",
            "--- a/src/deleted.rs\n",
            "+++ /dev/null\n",
            "@@ -1 +0,0 @@\n",
            "-bye\n",
        );
        let map = split_unified_diff_by_file(raw);
        assert_eq!(map.len(), 2);
        assert!(map["src/a.rs"].contains("+new"));
        assert!(map["src/deleted.rs"].contains("-bye"));
    }

    #[test]
    fn git_command_disables_quotepath_for_non_ascii_filenames() {
        let dir = std::env::temp_dir().join(format!(
            "arcpi-git-utf8-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let init = git_command(&dir).args(["init"]).output().unwrap();
        assert!(init.status.success(), "git init failed");
        let name = "说明文档.md";
        fs::write(dir.join(name), "你好\n").unwrap();
        let info = detect_git_repo(&dir).expect("detect_git_repo");
        assert!(
            info.changes.iter().any(|c| c.path == name),
            "expected unquoted utf8 filename {name}, got {:?}",
            info.changes.iter().map(|c| &c.path).collect::<Vec<_>>()
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
