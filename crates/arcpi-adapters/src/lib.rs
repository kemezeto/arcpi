pub mod acp;
pub mod attachments;
pub mod claude;
pub mod claude_transcript;
pub mod codex;
mod common;
mod job;
pub mod mcp_oauth;
pub mod mcp_probe;
pub mod mcp_proxy;
pub mod mcp_registry;
pub mod pi;
pub mod probe;
pub mod process;
pub mod pty;
pub mod terminal;
pub mod winhttp_client;
pub mod wsl;

pub use acp::AcpAdapter;
pub use claude::ClaudeAdapter;
pub use codex::CodexAdapter;
pub use mcp_oauth::{
    build_authorize_url, discover_oauth, generate_pkce_pair, generate_random_token_b64url,
    OAuthStoredSignIn, OAuthTokenStore, ProtectFn, UnprotectFn,
};
pub use mcp_probe::probe_mcp_server;
pub use mcp_proxy::{McpOAuthProxyService, OpenBrowserFn};
pub use mcp_registry::{
    parse_mcp_registry_search_response, search_mcp_registry, MCP_REGISTRY_SERVERS_URL,
    REGISTRY_CACHE_TTL_MS,
};
pub use probe::probe_executable_version;
pub use process::ProcessSession;
pub use pty::PtyTerminalSession;
pub use terminal::TerminalSession;
pub use wsl::{list_wsl_distros, probe_wsl_executable_version};

use arcpi_contract::{AgentCommand, AgentEvent, AgentKind, AppResult};

/// 统一 Agent 协议编解码抽象（纯逻辑，便于离线 fixture 回放与进程解耦）。
pub trait ProtocolCodec: Send {
    fn kind(&self) -> AgentKind;
    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)>;
    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>>;
    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent>;
    /// 适配器在收到异步握手响应后延迟发送的帧（如 Codex 等待 thread 建立后再发送 turn/start）。
    fn take_pending_frames(&mut self) -> Vec<String> {
        Vec::new()
    }

    /// 子进程启动时需要注入的环境变量（如 Pi 权限门控扩展读取的会话模式文件路径）。
    fn spawn_env(&self) -> Vec<(String, String)> {
        Vec::new()
    }

    /// 启动握手是否已完成；默认无握手协议直接视为完成（用于启动握手超时 watchdog）。
    fn handshake_complete(&self) -> bool {
        true
    }
}

/// 统一 Agent 运行时会话接口。
pub trait AgentAdapter: Send {
    fn kind(&self) -> AgentKind;
    fn send(&mut self, command: AgentCommand) -> AppResult<()>;
}
