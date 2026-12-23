use std::collections::HashMap;

use arcpi_adapters::{
    pi::PiAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession, ProtocolCodec,
    TerminalSession,
};
use arcpi_contract::{
    AgentCommand, AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult, SessionId,
};
use arcpi_ui::{PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification};

use crate::platform::PlatformBridge;

/// 将 `arcpi-adapters` 桥接给 `arcpi-ui::SessionRuntime`（保持单向依赖）。
pub struct ProcessRuntimeBridge {
    sessions: HashMap<SessionId, ProcessSession>,
    terminals: HashMap<String, TerminalSession>,
    probe_tx: std::sync::mpsc::Sender<(String, AppResult<String>)>,
    probe_rx: std::sync::mpsc::Receiver<(String, AppResult<String>)>,
    platform: PlatformBridge,
}

impl Default for ProcessRuntimeBridge {
    fn default() -> Self {
        let (probe_tx, probe_rx) = std::sync::mpsc::channel();
        Self {
            sessions: HashMap::new(),
            terminals: HashMap::new(),
            probe_tx,
            probe_rx,
            platform: PlatformBridge::new(),
        }
    }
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
        let AgentCommand::StartSession {
            session_id,
            cwd,
            resume_external_id,
            ..
        } = start_cmd
        else {
            return Ok(());
        };
        if self.sessions.contains_key(session_id) {
            return Ok(());
        }
        let codec: Box<dyn ProtocolCodec> = match kind {
            AgentKind::Claude => {
                let mut adapter = ClaudeAdapter::new();
                if let Some(ext_id) = resume_external_id
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let cwd_str = cwd.to_string_lossy();
                    if let Some(tel) =
                        arcpi_adapters::claude_transcript::read_claude_transcript_telemetry(
                            &cwd_str, ext_id,
                        )
                    {
                        adapter = adapter.with_inherited_totals(tel.model_usage);
                    }
                }
                Box::new(adapter)
            }
            _ => Self::make_codec(kind),
        };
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

    fn probe_executable_async(&mut self, request_id: &str, executable: &str) {
        let request_id = request_id.to_owned();
        let executable = executable.to_owned();
        let tx = self.probe_tx.clone();
        std::thread::spawn(move || {
            let result = arcpi_adapters::probe::probe_executable_version(&executable);
            let _ = tx.send((request_id, result));
        });
    }

    fn take_probe_results(&mut self) -> Vec<(String, AppResult<String>)> {
        self.probe_rx.try_iter().collect()
    }

    fn terminal_start(&mut self, terminal_id: &str, cwd: Option<&str>) -> AppResult<()> {
        self.terminal_start_with_shell(terminal_id, cwd, "cmd")
    }

    fn terminal_start_with_shell(
        &mut self,
        terminal_id: &str,
        cwd: Option<&str>,
        shell: &str,
    ) -> AppResult<()> {
        if let Some(session) = self.terminals.get_mut(terminal_id) {
            if session.is_running() {
                return Ok(());
            }
            self.terminals.remove(terminal_id);
        }
        let session = TerminalSession::spawn_with_shell(cwd, shell)?;
        self.terminals.insert(terminal_id.to_owned(), session);
        Ok(())
    }

    fn terminal_send_line(&mut self, terminal_id: &str, line: &str) -> AppResult<()> {
        let session = self.terminals.get_mut(terminal_id).ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterProtocolError, "终端未启动或已退出")
        })?;
        session.send_line(line)
    }

    fn terminal_drain(&mut self, terminal_id: &str) -> String {
        self.terminals
            .get_mut(terminal_id)
            .map(TerminalSession::drain_output)
            .unwrap_or_default()
    }

    fn terminal_stop(&mut self, terminal_id: &str) {
        if let Some(mut session) = self.terminals.remove(terminal_id) {
            session.terminate();
        }
    }

    fn terminal_is_running(&mut self, terminal_id: &str) -> bool {
        self.terminals
            .get_mut(terminal_id)
            .is_some_and(TerminalSession::is_running)
    }

    fn terminal_exit_code(&mut self, terminal_id: &str) -> Option<i32> {
        self.terminals
            .get(terminal_id)
            .and_then(TerminalSession::exit_code)
    }

    fn sync_platform_settings(&mut self, settings: &PlatformSettings) {
        self.platform.sync_settings(settings);
    }

    fn show_system_notification(&mut self, notification: &SystemNotification) {
        self.platform.show_notification(notification);
    }

    fn take_platform_events(&mut self) -> Vec<PlatformEvent> {
        self.platform.take_events()
    }

    fn open_external_url(&mut self, url: &str) -> AppResult<()> {
        self.platform.open_url(url)
    }

    fn open_local_folder(&mut self, path: &str) -> AppResult<()> {
        self.platform.open_folder(path)
    }

    fn load_transcript_telemetry(
        &self,
        cwd: &str,
        external_session_id: &str,
    ) -> Option<arcpi_contract::TranscriptTelemetry> {
        arcpi_adapters::claude_transcript::read_claude_transcript_telemetry(
            cwd,
            external_session_id,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_bridge_runs_command_and_drains_output() {
        let mut bridge = ProcessRuntimeBridge::new();
        let id = "test-terminal";
        bridge.terminal_start(id, None).expect("start terminal");
        bridge
            .terminal_send_line(id, "echo arcpi_bridge_terminal_ok")
            .expect("send line");
        let mut output = String::new();
        for _ in 0..80 {
            output.push_str(&bridge.terminal_drain(id));
            if output.contains("arcpi_bridge_terminal_ok") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            output.contains("arcpi_bridge_terminal_ok"),
            "terminal output missing marker: {output:?}"
        );
        assert!(bridge.terminal_is_running(id));
        bridge.terminal_stop(id);
        assert!(!bridge.terminal_is_running(id));
    }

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
