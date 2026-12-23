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

/// 工作区中的一条 Git 变更（只读状态视图，不执行暂存/提交）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitChangeEntry {
    pub path: String,
    /// 原始 porcelain XY 状态码（如 ` M` / `A ` / `??`）。
    pub status_code: String,
    pub status_label: String,
    /// 是否存在暂存区（index）改动。
    pub staged: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub branch: String,
    pub ahead: usize,
    pub behind: usize,
    pub changes: Vec<GitChangeEntry>,
    pub branches: Vec<GitBranchEntry>,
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

fn git_command(dir: &Path) -> Command {
    let mut cmd = if let Some((distro, posix_cwd)) = wsl_target_for_dir(dir) {
        let mut cmd = Command::new(resolve_wsl_executable());
        cmd.args([
            "-d",
            distro.as_str(),
            "--cd",
            posix_cwd.as_str(),
            "--exec",
            "git",
        ])
        .env("WSL_UTF8", "1");
        cmd
    } else {
        let mut cmd = Command::new("git");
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

/// 将 `git status --porcelain=v1` 输出解析为只读变更条目。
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
        let status_label = if code == "??" {
            "未跟踪"
        } else if x == 'U' || y == 'U' || code == "AA" || code == "DD" {
            "冲突"
        } else if code.contains('R') {
            "重命名"
        } else if code.contains('C') {
            "复制"
        } else if code.contains('D') {
            "删除"
        } else if code.contains('A') {
            "新增"
        } else if code.contains('T') {
            "类型变更"
        } else if code.contains('M') {
            "修改"
        } else {
            "变更"
        };
        out.push(GitChangeEntry {
            path,
            status_label: status_label.to_owned(),
            staged: x != ' ' && x != '?',
            status_code: code,
        });
    }
    out
}

/// 探测指定目录是否为本地 Git 仓库，并读取当前分支、ahead/behind 计数、工作区变更及最近分支列表。
/// 若目录不存在、非 Git 仓库或系统未安装 `git`，优雅返回 `None`。
pub fn detect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    if !git_dir_available(dir) {
        return None;
    }
    if wsl_target_for_dir(dir).is_none() && !has_dot_git_upwards(dir, 6) {
        return None;
    }
    let head_out = git_command(dir)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !head_out.status.success() {
        return None;
    }
    let branch = String::from_utf8_lossy(&head_out.stdout).trim().to_owned();
    if branch.is_empty() {
        return None;
    }

    let parse_count = |args: &[&str]| {
        git_command(dir)
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                String::from_utf8_lossy(&o.stdout)
                    .trim()
                    .parse::<usize>()
                    .ok()
            })
            .unwrap_or(0)
    };
    let ahead = parse_count(&["rev-list", "--count", "@{u}..HEAD"]);
    let behind = parse_count(&["rev-list", "--count", "HEAD..@{u}"]);

    let changes = git_command(dir)
        .args(["status", "--porcelain=v1", "--untracked-files=normal"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| parse_status_porcelain(&String::from_utf8_lossy(&o.stdout), 200))
        .unwrap_or_default();

    let refs_out = git_command(dir)
        .args([
            "for-each-ref",
            "--sort=-committerdate",
            "--count=20",
            "--format=%(refname:short)|%(committerdate:relative)",
            "refs/heads",
        ])
        .output()
        .ok();
    let branches = refs_out
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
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
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    Some(GitRepoInfo {
        branch,
        ahead,
        behind,
        changes,
        branches,
    })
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
    let mut cmd = git_command(dir);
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
}
