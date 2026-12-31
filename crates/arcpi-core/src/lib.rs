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
pub use services::mcp_config_io::{
    agent_mcp_config_path, build_mcp_discovery_sources, mcp_transport_digest,
    parse_mcp_json_snippet, read_codex_toml_servers, read_discovered_from_source, McpConfigFormat,
    McpConfigSource,
};
pub use services::mcp_service::{
    default_extensions_root, default_home_dir, delete_managed_mcp, import_discovered_mcp,
    import_mcp_from_json, load_mcp_overview, set_agent_mcp_sync, set_agent_mcp_sync_with_overrides,
    set_managed_mcp_enabled, set_managed_mcp_scope, sync_all_enabled_mcp_agents,
    sync_all_enabled_mcp_agents_with_overrides, upsert_managed_mcp, validate_mcp_server,
};
pub use services::project_mcp_service::{
    load_project_mcp_report, normalize_project_folder_key, reset_project_mcp_decisions,
    set_project_mcp_decision,
};
pub use services::skill_frontmatter::{
    parse_skill_frontmatter, validate_skill_name, SkillFrontmatter,
};
pub use services::skill_service::{
    agent_skill_dir, create_blank_skill, delete_managed_skill, import_skill_from_dir,
    load_skill_overview, set_agent_skill_sync, set_managed_skill_enabled, set_managed_skill_scope,
    sync_all_enabled_skill_agents,
};
pub use services::usage_service::{
    estimate_record_cost_usd, parse_claude_log_file, parse_codex_log_file, parse_iso_timestamp_ms,
    parse_pi_log_file, scan_local_usage, timestamp_ms_to_day_key, unix_days_to_day_key,
    UsageLogSourceStatus, UsageRecord, UsageScanResult,
};
pub use services::{AppCore, MAX_SPLIT_PANES};
pub use state_machine::{next_session_status, SessionTransitionEvent};
