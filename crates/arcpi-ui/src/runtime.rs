use arcpi_contract::{AgentCommand, AgentEventEnvelope, AgentKind, AppResult, SessionId};

/// UI 层与进程适配层之间的边界接口（保持 arcpi-ui 不依赖 arcpi-adapters，见 specs/project.md P3）。
pub trait SessionRuntime: Send {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()>;
    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()>;
    fn drain_events(&mut self) -> Vec<AgentEventEnvelope>;
    fn stop_session(&mut self, session_id: &SessionId);
    /// 后台/适配器层检测可执行文件版本，UI 层不直接 spawn 子进程（P3）。
    fn probe_executable(&mut self, executable: &str) -> AppResult<String> {
        let _ = executable;
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持可执行文件检测",
        ))
    }
}

/// 测试/离线占位运行时。
#[derive(Default)]
pub struct NoopRuntime;

impl SessionRuntime for NoopRuntime {
    fn ensure_started(&mut self, _kind: AgentKind, _start_cmd: &AgentCommand) -> AppResult<()> {
        Ok(())
    }

    fn send_command(&mut self, _session_id: &SessionId, _cmd: AgentCommand) -> AppResult<()> {
        Ok(())
    }

    fn drain_events(&mut self) -> Vec<AgentEventEnvelope> {
        Vec::new()
    }

    fn stop_session(&mut self, _session_id: &SessionId) {}
}
