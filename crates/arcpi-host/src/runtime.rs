//! 宿主与 Agent 运行时之间的最小接口。

use arcpi_contract::{AgentCommand, AgentEventEnvelope, AgentKind, AppResult, SessionId};

/// 仅包含 Agent 会话生命周期的运行时接口；平台/终端/探测等 UI 能力仍由 `arcpi-ui::SessionRuntime` 提供。
pub trait AgentRuntime: Send {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()>;
    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()>;
    fn drain_events(&mut self) -> Vec<AgentEventEnvelope>;
    fn stop_session(&mut self, session_id: &SessionId);
    /// 查询会话子进程是否仍存活；无进程运行时默认返回 `true`。
    fn session_is_running(&mut self, session_id: &SessionId) -> bool {
        let _ = session_id;
        true
    }
}
