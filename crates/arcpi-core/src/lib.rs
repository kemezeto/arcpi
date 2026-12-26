pub mod command_safety;
pub mod db;
pub mod models;
pub mod services;
pub mod state_machine;

pub use command_safety::{
    command_steps, inspect_command, safe_subcommands, CommandSafetyVerdict, ShellFlavor,
};
pub use db::migrator::{apply_migrations, recover_orphans, RecoverySummary};
pub use db::open_database;
pub use models::{
    AgentProfileRecord, ApprovalRecord, LayoutStateRecord, MessageRecord, PairedDeviceRecord,
    RemoteIdentityRecord, SessionRecord, SpaceRecord, ThemeMode, ToolCallRecord,
};
pub use services::git_service::{
    batch_file_diffs, checkout_or_create_branch, commit_changes, commit_file_diff, commit_files,
    create_worktree, detect_git_repo, detect_git_repo_fast, discard_path, file_diff, git_fetch,
    git_pull, git_push, git_sync, init_repository, last_commit_message, list_branches,
    list_recent_commits, list_worktrees, parse_commit_files, parse_numstat, parse_recent_commits,
    parse_stash_list, parse_status_porcelain, parse_status_porcelain_v2, parse_worktree_porcelain,
    remove_worktree, split_unified_diff_by_file, stage_all, stage_paths, stash_apply, stash_drop,
    stash_push, undo_last_commit, unstage_all, unstage_paths, validate_branch_name, GitBranchEntry,
    GitChangeEntry, GitCommitFile, GitCommitSummary, GitRepoInfo, GitStashEntry, GitWorktreeInfo,
    PorcelainV2Status,
};
pub use services::usage_service::{
    estimate_record_cost_usd, parse_claude_log_file, parse_codex_log_file, parse_iso_timestamp_ms,
    parse_pi_log_file, scan_local_usage, timestamp_ms_to_day_key, unix_days_to_day_key,
    UsageLogSourceStatus, UsageRecord, UsageScanResult,
};
pub use services::{AppCore, MAX_SPLIT_PANES};
pub use state_machine::{next_session_status, SessionTransitionEvent};
