pub mod db;
pub mod models;
pub mod services;
pub mod state_machine;

pub use db::migrator::{apply_migrations, recover_orphans, RecoverySummary};
pub use db::open_database;
pub use models::{
    AgentProfileRecord, ApprovalRecord, LayoutStateRecord, MessageRecord, SessionRecord,
    SpaceRecord, ThemeMode, ToolCallRecord,
};
pub use services::git_service::{
    checkout_or_create_branch, detect_git_repo, parse_status_porcelain, validate_branch_name,
    GitBranchEntry, GitChangeEntry, GitRepoInfo,
};
pub use services::{AppCore, MAX_SPLIT_PANES};
pub use state_machine::{next_session_status, SessionTransitionEvent};
