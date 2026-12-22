use std::collections::HashMap;

use arcpi_adapters::{
    pi::PiAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession, ProtocolCodec,
};
use arcpi_contract::{
    AgentCommand, AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult, SessionId,
};
use arcpi_ui::SessionRuntime;

/// 将 `arcpi-adapters` 桥接给 `arcpi-ui::SessionRuntime`（保持单向依赖）。
#[derive(Default)]
pub struct ProcessRuntimeBridge {
    sessions: HashMap<SessionId, ProcessSession>,
}

impl ProcessRuntimeBridge {
    pub fn new() -> Self {
        Self::default()
    }

    fn make_codec(kind: AgentKind) -> Box<dyn ProtocolCodec> {
        match kind {
            AgentKind::Claude => Box::new(ClaudeAdapter::new()),
            AgentKind::Codex => Box::new(CodexAdapter::new()),
            AgentKind::Pi => Box::new(PiAdapter::new()),
        }
    }
}

impl SessionRuntime for ProcessRuntimeBridge {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()> {
        let AgentCommand::StartSession { session_id, .. } = start_cmd else {
            return Ok(());
        };
        if self.sessions.contains_key(session_id) {
            return Ok(());
        }
        let codec = Self::make_codec(kind);
        let session = ProcessSession::spawn(session_id.clone(), codec, start_cmd)?;
        self.sessions.insert(session_id.clone(), session);
        Ok(())
    }

    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()> {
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

    fn probe_executable(&mut self, executable: &str) -> AppResult<String> {
        arcpi_adapters::probe::probe_executable_version(executable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn send_command_to_unknown_session_returns_error() {
        let mut bridge = ProcessRuntimeBridge::new();
        let session_id = SessionId::new_v7();
        let err = bridge
            .send_command(
                &session_id,
                AgentCommand::InterruptTurn {
                    session_id: session_id.clone(),
                },
            )
            .expect_err("unknown session must error instead of silently succeeding");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
        assert!(bridge.drain_events().is_empty());
    }
}
