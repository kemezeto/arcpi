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
    checkout_or_create_branch, create_worktree, detect_git_repo, file_diff, list_worktrees,
    parse_status_porcelain, parse_worktree_porcelain, remove_worktree, validate_branch_name,
    GitBranchEntry, GitChangeEntry, GitRepoInfo, GitWorktreeInfo,
};
pub use services::{AppCore, MAX_SPLIT_PANES};
pub use state_machine::{next_session_status, SessionTransitionEvent};
