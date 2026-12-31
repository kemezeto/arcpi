pub mod agent;
pub mod command;
pub mod connectors;
pub mod error;
pub mod event;
pub mod extensions;
pub mod ids;
pub mod mcp_registry;
pub mod oauth;
pub mod status;
pub mod terminal;
pub mod wsl;

pub use agent::{
    agent_install_guide, minimum_supported_version, parse_version_triplet, version_compat_warning,
    AgentCapabilities, AgentInstallEnv, AgentInstallGuide, AgentInstallRoute, ImageTransport,
    InstallDepKind, InstallShellKind, MIN_CLAUDE_VERSION, MIN_CODEX_VERSION, MIN_PI_VERSION,
};
pub use command::{AgentAttachment, AgentCommand, PermissionMode, StreamingBehavior};
pub use connectors::{
    build_managed_mcp_from_connector, curated_connector_by_id, filter_connectors,
    find_matching_managed_mcp, ConnectorAuthKind, ConnectorCategory, ConnectorFilterKind,
    ConnectorInputSpec, ConnectorTransportPreset, McpConnectorPreset, CURATED_MCP_CONNECTORS,
};
pub use error::{AppError, AppErrorCode, AppResult};
pub use event::{
    AgentCommandInfo, AgentEvent, AgentEventEnvelope, AgentModelInfo, ApprovalKind, ApprovalOption,
    ContextUsageSnapshot, ModelUsageSnapshot, RequestMetric, TranscriptTelemetry, TurnUsage,
};
pub use extensions::{
    is_env_var_reference, redact_secret_value, redact_url_userinfo_and_query, AgentMcpSyncStatus,
    AgentSkillSyncStatus, DiscoveredMcpServer, DiscoveredSkill, ExtensionAgentTarget,
    ManagedMcpServer, ManagedSkill, McpOverview, McpProbeResult, McpTargetScope, McpToolInfo,
    McpTransport, ProjectMcpDecision, ProjectMcpItem, ProjectMcpReport, SkillOverview,
};
pub use ids::{AgentKind, ApprovalId, MessageId, ProfileId, SessionId, SpaceId, ToolCallId};
pub use mcp_registry::{
    build_managed_mcp_from_registry, find_matching_managed_for_registry, RegistryInputSpec,
    RegistryMcpEntry, RegistrySearchResult,
};
pub use oauth::{McpOAuthState, McpOAuthUpdateEvent};
pub use status::{ApprovalDecision, PinState, SessionStatus, ToolCallStatus};
pub use terminal::{
    TerminalBlock, TerminalColor, TerminalCursorShape, TerminalGraphicsEvent, TerminalHistoryLine,
    TerminalHistoryText, TerminalImageDelete, TerminalImageFormat, TerminalImagePlacement,
    TerminalLinkEntry, TerminalProgramStatus, TerminalRowSnapshot, TerminalRun,
    TerminalRuntimeEvent, TerminalScreenSnapshot, TerminalShell, TerminalStatusKind,
    TerminalStatusState, TerminalStyle, TerminalUnderlineStyle,
};
pub use wsl::{
    is_safe_wsl_distro_name, map_windows_path_to_wsl, map_wsl_path_to_canonical_unc,
    map_wsl_path_to_windows, normalize_wsl_agent_executable, normalize_wsl_project_input,
    parse_wsl_unc_path, strip_windows_extended_prefix, wsl_posix_crumbs, wsl_posix_parent,
    wsl_target_for_path, ParsedWslUncPath, WslDirEntry, WslDirListing, WslDistroInfo,
    WslDistroState,
};
