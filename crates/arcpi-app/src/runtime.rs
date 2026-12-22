use std::collections::HashMap;

use arcpi_adapters::{
    pi::PiAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession, ProtocolCodec,
};
use arcpi_contract::{AgentCommand, AgentEventEnvelope, AgentKind, AppResult, SessionId};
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
        if let Some(session) = self.sessions.get_mut(session_id) {
            session.send(cmd)?;
        }
        Ok(())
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
}
