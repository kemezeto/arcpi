//! 无头宿主 `arcpi-hostd` 的跨平台 Agent 子进程运行时实现（零 GPUI 依赖）。

use std::collections::HashMap;

use arcpi_adapters::{
    pi::PiAdapter, AcpAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession,
    ProtocolCodec,
};
use arcpi_contract::{
    AgentCommand, AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult, SessionId,
};
use arcpi_host::AgentRuntime;

/// 管理原生运行在当前主机（WSL2 / Linux / macOS / Windows）上的 Agent 子进程。
#[derive(Default)]
pub struct HeadlessRuntime {
    sessions: HashMap<SessionId, ProcessSession>,
}

impl HeadlessRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    fn make_codec(kind: AgentKind) -> Box<dyn ProtocolCodec> {
        match kind {
            AgentKind::Claude => Box::new(ClaudeAdapter::new()),
            AgentKind::Codex => Box::new(CodexAdapter::new()),
            AgentKind::Pi => Box::new(PiAdapter::new()),
            other if other.is_acp() => Box::new(AcpAdapter::new(other)),
            _ => Box::new(AcpAdapter::new(kind)),
        }
    }
}

impl AgentRuntime for HeadlessRuntime {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()> {
        let AgentCommand::StartSession { session_id, .. } = start_cmd else {
            return Ok(());
        };
        if let Some(existing) = self.sessions.get_mut(session_id) {
            if existing.is_running() {
                return Ok(());
            }
            self.sessions.remove(session_id);
        }
        let codec = Self::make_codec(kind);
        let session = ProcessSession::spawn(session_id.clone(), codec, start_cmd)?;
        self.sessions.insert(session_id.clone(), session);
        Ok(())
    }

    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()> {
        let alive = match self.sessions.get_mut(session_id) {
            Some(session) => session.is_running(),
            None => {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    format!("会话进程未启动或已退出：{session_id}"),
                ));
            }
        };
        if !alive {
            self.sessions.remove(session_id);
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("会话进程已退出：{session_id}"),
            ));
        }
        match self.sessions.get_mut(session_id) {
            Some(session) => session.send(cmd),
            None => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("会话进程未启动或已退出：{session_id}"),
            )),
        }
    }

    fn drain_events(&mut self) -> Vec<AgentEventEnvelope> {
        let mut all = Vec::new();
        for session in self.sessions.values_mut() {
            all.extend(session.try_recv_events());
        }
        all
    }

    fn stop_session(&mut self, session_id: &SessionId) {
        if let Some(mut session) = self.sessions.remove(session_id) {
            session.terminate();
        }
    }

    fn session_is_running(&mut self, session_id: &SessionId) -> bool {
        self.sessions
            .get_mut(session_id)
            .is_some_and(ProcessSession::is_running)
    }
}

impl Drop for HeadlessRuntime {
    fn drop(&mut self) {
        for (_, mut session) in self.sessions.drain() {
            session.terminate();
        }
    }
}
