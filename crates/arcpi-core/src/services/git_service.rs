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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitRepoInfo {
    pub branch: String,
    pub ahead: usize,
    pub branches: Vec<GitBranchEntry>,
}

fn git_command(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(dir);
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

/// 探测指定目录是否为本地 Git 仓库，并读取当前分支、ahead 计数及最近分支列表。
/// 若目录不存在、非 Git 仓库或系统未安装 `git`，优雅返回 `None`。
pub fn detect_git_repo(dir: &Path) -> Option<GitRepoInfo> {
    if !dir.is_dir() || !has_dot_git_upwards(dir, 6) {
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

    let ahead = git_command(dir)
        .args(["rev-list", "--count", "@{u}..HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .parse::<usize>()
                .ok()
        })
        .unwrap_or(0);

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
        branches,
    })
}

/// 在本地 Git 仓库中切换分支，或从当前 HEAD 创建并切换到新分支。
pub fn checkout_or_create_branch(dir: &Path, raw_name: &str, create: bool) -> AppResult<()> {
    if !dir.is_dir() {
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
        assert!(info.branches.iter().any(|b| b.name == "main"));

        checkout_or_create_branch(&dir, "feat/test-branch", true).unwrap();
        let after = detect_git_repo(&dir).expect("should detect after checkout");
        assert_eq!(after.branch, "feat/test-branch");

        checkout_or_create_branch(&dir, "main", false).unwrap();
        let back = detect_git_repo(&dir).expect("should detect back on main");
        assert_eq!(back.branch, "main");

        let _ = fs::remove_dir_all(&dir);
    }
}
