//! Winc 风格 Git 侧栏纯逻辑模型：变更分组、平铺/目录树构建、同步状态推导、提交提示与按钮文案。

use std::collections::{BTreeMap, HashSet};

use arcpi_core::GitChangeEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GitGroupKind {
    Conflicts,
    Staged,
    Changes,
    Untracked,
}

impl GitGroupKind {
    pub const ALL: [Self; 4] = [
        Self::Conflicts,
        Self::Staged,
        Self::Changes,
        Self::Untracked,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::Conflicts => "conflicts",
            Self::Staged => "staged",
            Self::Changes => "changes",
            Self::Untracked => "untracked",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Conflicts => "冲突",
            Self::Staged => "暂存的更改",
            Self::Changes => "更改",
            Self::Untracked => "未跟踪",
        }
    }

    pub fn classify(entry: &GitChangeEntry) -> Self {
        if entry.conflicted {
            Self::Conflicts
        } else if entry.staged {
            Self::Staged
        } else if entry.untracked {
            Self::Untracked
        } else {
            Self::Changes
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GitSyncAction {
    Fetch,
    Pull,
    Push,
    Publish,
    Sync,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitSyncNextStep {
    pub action: GitSyncAction,
    pub compact_label: String,
    pub empty_button_label: Option<&'static str>,
    pub relation: Option<String>,
    pub tooltip: String,
}

/// 根据远程与上游分叉状态推导同步控件与空状态「下一步」按钮。
pub fn compute_sync_next_step(
    has_remote: bool,
    upstream: Option<&str>,
    ahead: usize,
    behind: usize,
    clean: bool,
) -> GitSyncNextStep {
    if !has_remote {
        return GitSyncNextStep {
            action: GitSyncAction::Fetch,
            compact_label: "无远程".to_owned(),
            empty_button_label: None,
            relation: None,
            tooltip: "此仓库尚未配置远程仓库".to_owned(),
        };
    }
    let Some(up) = upstream.filter(|s| !s.trim().is_empty()) else {
        return GitSyncNextStep {
            action: GitSyncAction::Publish,
            compact_label: "发布分支".to_owned(),
            empty_button_label: Some("发布分支"),
            relation: Some("此分支尚未发布到远程".to_owned()),
            tooltip: "发布当前分支到远程并设置上游".to_owned(),
        };
    };
    if ahead > 0 && behind > 0 {
        let label = if clean {
            format!("↓{behind} ↑{ahead}")
        } else {
            format!("↓{behind} ↑{ahead} 同步")
        };
        return GitSyncNextStep {
            action: GitSyncAction::Sync,
            compact_label: label,
            empty_button_label: Some("同步"),
            relation: Some(format!("比上游分支领先 {ahead} 个、落后 {behind} 个提交")),
            tooltip: format!("与 {up} 同步：拉取 {behind} 个，推送 {ahead} 个"),
        };
    }
    if ahead > 0 {
        let label = if clean {
            format!("↑{ahead}")
        } else {
            format!("↑{ahead} 推送")
        };
        return GitSyncNextStep {
            action: GitSyncAction::Push,
            compact_label: label,
            empty_button_label: Some("推送"),
            relation: Some(format!("比上游分支领先 {ahead} 个提交")),
            tooltip: format!("推送 {ahead} 个提交到 {up}"),
        };
    }
    if behind > 0 {
        let label = if clean {
            format!("↓{behind}")
        } else {
            format!("↓{behind} 拉取")
        };
        return GitSyncNextStep {
            action: GitSyncAction::Pull,
            compact_label: label,
            empty_button_label: Some("拉取"),
            relation: Some(format!("比上游分支落后 {behind} 个提交")),
            tooltip: format!("从 {up} 拉取 {behind} 个提交"),
        };
    }
    GitSyncNextStep {
        action: GitSyncAction::Fetch,
        compact_label: "获取".to_owned(),
        empty_button_label: None,
        relation: Some("已与上游分支同步".to_owned()),
        tooltip: format!("获取远程更新（已与 {up} 同步）"),
    }
}

/// 将相对路径拆分为 `(parent_dir, file_name)`，统一用 `/` 分隔。
pub fn split_rel_path(path: &str) -> (String, String) {
    let normalized = path.replace('\\', "/");
    match normalized.rsplit_once('/') {
        Some((dir, name)) => (dir.to_owned(), name.to_owned()),
        None => (String::new(), normalized),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitTreeRow {
    Dir {
        key: String,
        label: String,
        depth: usize,
        expanded: bool,
        file_indices: Vec<usize>,
    },
    File {
        index: usize,
        depth: usize,
        file_name: String,
        parent_dir: String,
    },
}

/// 按分组生成平铺行或可折叠目录树行。
pub fn build_group_rows(
    changes: &[GitChangeEntry],
    indices: &[usize],
    tree_mode: bool,
    collapsed_dirs: &HashSet<String>,
    group_key: &str,
) -> Vec<GitTreeRow> {
    if !tree_mode {
        return indices
            .iter()
            .copied()
            .filter_map(|index| {
                let entry = changes.get(index)?;
                let (parent_dir, file_name) = split_rel_path(&entry.path);
                Some(GitTreeRow::File {
                    index,
                    depth: 0,
                    file_name,
                    parent_dir,
                })
            })
            .collect();
    }

    let mut dir_groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut root_files: Vec<usize> = Vec::new();
    for &idx in indices {
        let Some(entry) = changes.get(idx) else {
            continue;
        };
        let (parent, _) = split_rel_path(&entry.path);
        if parent.is_empty() {
            root_files.push(idx);
        } else {
            dir_groups.entry(parent).or_default().push(idx);
        }
    }

    let mut rows = Vec::new();
    for (dir_path, file_indices) in dir_groups {
        let key = format!("{group_key}:{dir_path}");
        let expanded = !collapsed_dirs.contains(&key);
        rows.push(GitTreeRow::Dir {
            key,
            label: dir_path.clone(),
            depth: 0,
            expanded,
            file_indices: file_indices.clone(),
        });
        if expanded {
            for idx in file_indices {
                if let Some(entry) = changes.get(idx) {
                    let (_, file_name) = split_rel_path(&entry.path);
                    rows.push(GitTreeRow::File {
                        index: idx,
                        depth: 1,
                        file_name,
                        parent_dir: String::new(),
                    });
                }
            }
        }
    }
    for idx in root_files {
        if let Some(entry) = changes.get(idx) {
            let (_, file_name) = split_rel_path(&entry.path);
            rows.push(GitTreeRow::File {
                index: idx,
                depth: 0,
                file_name,
                parent_dir: String::new(),
            });
        }
    }
    rows
}

/// 统计一组变更文件的文本增删总行数。
pub fn group_line_totals(changes: &[GitChangeEntry], indices: &[usize]) -> (usize, usize) {
    let mut add = 0usize;
    let mut del = 0usize;
    for &idx in indices {
        if let Some(entry) = changes.get(idx) {
            add += entry.additions.unwrap_or(0);
            del += entry.deletions.unwrap_or(0);
        }
    }
    (add, del)
}

/// 复刻 Winc 首行格式提示：超 72 字符或第二行未空行。
pub fn commit_message_hint(message: &str) -> Option<String> {
    let mut lines = message.lines();
    let first = lines.next().unwrap_or("");
    let len = first.chars().count();
    if len > 72 {
        return Some(format!("首行 {len}/72"));
    }
    if let Some(second) = lines.next() {
        if !second.trim().is_empty() {
            return Some("首行后应空一行".to_owned());
        }
    }
    None
}

/// 动态主提交按钮文案（参考 Winc `commit_button_text`）。
pub fn commit_button_label(
    staged_count: usize,
    total_count: usize,
    amend: bool,
    busy: bool,
) -> String {
    if busy {
        return "正在提交…".to_owned();
    }
    if amend {
        return "修改提交".to_owned();
    }
    if staged_count > 0 {
        return format!("提交 {staged_count} 个文件");
    }
    if total_count > 0 {
        return "提交全部".to_owned();
    }
    "暂无更改".to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_change(
        path: &str,
        staged: bool,
        conflicted: bool,
        untracked: bool,
    ) -> GitChangeEntry {
        GitChangeEntry {
            path: path.to_owned(),
            status_code: " M".to_owned(),
            status_label: "修改".to_owned(),
            staged,
            additions: Some(4),
            deletions: Some(1),
            conflicted,
            untracked,
            short_code: if untracked {
                '?'
            } else if conflicted {
                'U'
            } else {
                'M'
            },
        }
    }

    #[test]
    fn group_classify_and_tree_rows_respect_collapse() {
        let changes = vec![
            sample_change("src/ui/a.rs", false, false, false),
            sample_change("src/ui/b.rs", false, false, false),
            sample_change("README.md", false, false, false),
            sample_change("new.rs", false, false, true),
            sample_change("staged.rs", true, false, false),
            sample_change("conflict.rs", false, true, false),
        ];
        assert_eq!(GitGroupKind::classify(&changes[3]), GitGroupKind::Untracked);
        assert_eq!(GitGroupKind::classify(&changes[4]), GitGroupKind::Staged);
        assert_eq!(GitGroupKind::classify(&changes[5]), GitGroupKind::Conflicts);

        let indices = vec![0, 1, 2];
        let flat = build_group_rows(&changes, &indices, false, &HashSet::new(), "changes");
        assert_eq!(flat.len(), 3);
        assert!(
            matches!(&flat[0], GitTreeRow::File { parent_dir, file_name, .. } if parent_dir == "src/ui" && file_name == "a.rs")
        );

        let expanded = build_group_rows(&changes, &indices, true, &HashSet::new(), "changes");
        assert_eq!(expanded.len(), 4);
        assert!(
            matches!(&expanded[0], GitTreeRow::Dir { label, expanded: true, .. } if label == "src/ui")
        );

        let mut collapsed = HashSet::new();
        collapsed.insert("changes:src/ui".to_owned());
        let folded = build_group_rows(&changes, &indices, true, &collapsed, "changes");
        assert_eq!(folded.len(), 2);
        assert!(matches!(
            &folded[0],
            GitTreeRow::Dir {
                expanded: false,
                ..
            }
        ));
        assert_eq!(group_line_totals(&changes, &indices), (12, 3));
    }

    #[test]
    fn sync_next_step_and_commit_helpers_match_winc_rules() {
        let no_rem = compute_sync_next_step(false, None, 0, 0, true);
        assert!(no_rem.empty_button_label.is_none());

        let pub_step = compute_sync_next_step(true, None, 0, 0, true);
        assert_eq!(pub_step.action, GitSyncAction::Publish);
        assert_eq!(pub_step.empty_button_label, Some("发布分支"));

        let both = compute_sync_next_step(true, Some("origin/main"), 2, 3, false);
        assert_eq!(both.action, GitSyncAction::Sync);
        assert_eq!(both.compact_label, "↓3 ↑2 同步");

        assert!(commit_message_hint("short subject\n\nbody").is_none());
        assert!(commit_message_hint("short\nsecond line").is_some());
        assert!(commit_message_hint(&"a".repeat(75)).is_some());

        assert_eq!(commit_button_label(3, 5, false, false), "提交 3 个文件");
        assert_eq!(commit_button_label(0, 5, false, false), "提交全部");
        assert_eq!(commit_button_label(0, 0, true, false), "修改提交");
        assert_eq!(commit_button_label(2, 2, false, true), "正在提交…");
    }
}
