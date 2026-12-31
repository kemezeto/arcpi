use std::collections::HashMap;

use arcpi_adapters::{
    pi::PiAdapter, AcpAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession,
    ProtocolCodec, PtyTerminalSession, TerminalSession,
};
use arcpi_contract::{
    AgentCommand, AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult, SessionId,
};
use arcpi_ui::{PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification};

use crate::platform::PlatformBridge;

enum TerminalSlot {
    Pty(PtyTerminalSession),
    Pipe(TerminalSession),
}

impl TerminalSlot {
    fn send_line(&mut self, line: &str) -> AppResult<()> {
        match self {
            Self::Pty(s) => s.send_line(line),
            Self::Pipe(s) => s.send_line(line),
        }
    }

    fn write_bytes(&mut self, bytes: &[u8]) -> AppResult<()> {
        match self {
            Self::Pty(s) => s.write_bytes(bytes),
            Self::Pipe(s) => {
                let text = String::from_utf8_lossy(bytes);
                s.send_line(text.trim_end_matches(['\r', '\n']))
            }
        }
    }

    fn resize(&mut self, cols: u16, rows: u16) -> AppResult<()> {
        match self {
            Self::Pty(s) => s.resize(cols, rows),
            Self::Pipe(_) => Ok(()),
        }
    }

    fn scroll(&mut self, delta: isize) {
        if let Self::Pty(s) = self {
            s.scroll(delta);
        }
    }

    fn snapshot(&self) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        match self {
            Self::Pty(s) => Some(s.snapshot()),
            Self::Pipe(_) => None,
        }
    }

    fn snapshot_with_extra(
        &self,
        extra_lines: usize,
    ) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        match self {
            Self::Pty(s) => Some(s.snapshot_with_extra(extra_lines)),
            Self::Pipe(_) => None,
        }
    }

    fn take_events(&mut self) -> Vec<arcpi_contract::TerminalRuntimeEvent> {
        match self {
            Self::Pty(s) => s.take_events(),
            Self::Pipe(_) => Vec::new(),
        }
    }

    fn history_text(&self, max_lines: usize) -> Option<arcpi_contract::TerminalHistoryText> {
        match self {
            Self::Pty(s) => Some(s.history_text(max_lines)),
            Self::Pipe(_) => None,
        }
    }

    fn recent_output(&self) -> Option<Vec<u8>> {
        match self {
            Self::Pty(s) => Some(s.recent_output()),
            Self::Pipe(_) => None,
        }
    }

    fn feed_history(&mut self, bytes: &[u8]) {
        if let Self::Pty(s) = self {
            s.feed_history(bytes);
        }
    }

    fn drain_output(&mut self) -> String {
        match self {
            Self::Pty(s) => s.drain_output(),
            Self::Pipe(s) => s.drain_output(),
        }
    }

    fn terminate(&mut self) {
        match self {
            Self::Pty(s) => s.terminate(),
            Self::Pipe(s) => s.terminate(),
        }
    }

    fn is_running(&mut self) -> bool {
        match self {
            Self::Pty(s) => s.is_running(),
            Self::Pipe(s) => s.is_running(),
        }
    }

    fn exit_code(&self) -> Option<i32> {
        match self {
            Self::Pty(s) => s.exit_code(),
            Self::Pipe(s) => s.exit_code(),
        }
    }
}

type TranscriptTelemetryResult = (String, String, Option<arcpi_contract::TranscriptTelemetry>);
type TranscriptModelUsage = std::collections::BTreeMap<String, arcpi_contract::ModelUsageSnapshot>;
type TranscriptUsageCache =
    std::sync::Arc<std::sync::Mutex<HashMap<(String, String), Option<TranscriptModelUsage>>>>;

fn resolve_inherited_totals(
    cache: &TranscriptUsageCache,
    cwd: &str,
    ext_id: &str,
    reader: impl FnOnce(&str, &str) -> Option<arcpi_contract::TranscriptTelemetry>,
) -> Option<TranscriptModelUsage> {
    let key = (cwd.to_owned(), ext_id.to_owned());
    if let Ok(guard) = cache.lock() {
        if let Some(cached) = guard.get(&key) {
            return cached.clone();
        }
    }
    // WSL 路径严禁在 UI 主线程同步 spawn `wsl.exe`；若后台尚未回填则直接跳过。
    if arcpi_contract::wsl_target_for_path(cwd).is_some() {
        return None;
    }
    let totals = reader(cwd, ext_id).map(|tel| tel.model_usage);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, totals.clone());
    }
    totals
}

/// 将 `arcpi-adapters` 桥接给 `arcpi-ui::SessionRuntime`（保持单向依赖）。
pub struct ProcessRuntimeBridge {
    sessions: HashMap<SessionId, ProcessSession>,
    terminals: HashMap<String, TerminalSlot>,
    probe_tx: std::sync::mpsc::Sender<(String, AppResult<String>)>,
    probe_rx: std::sync::mpsc::Receiver<(String, AppResult<String>)>,
    mcp_probe_tx: std::sync::mpsc::Sender<arcpi_contract::McpProbeResult>,
    mcp_probe_rx: std::sync::mpsc::Receiver<arcpi_contract::McpProbeResult>,
    mcp_registry_tx: std::sync::mpsc::Sender<arcpi_contract::RegistrySearchResult>,
    mcp_registry_rx: std::sync::mpsc::Receiver<arcpi_contract::RegistrySearchResult>,
    mcp_oauth_rx: std::sync::mpsc::Receiver<arcpi_contract::McpOAuthUpdateEvent>,
    mcp_oauth_proxy: Option<arcpi_adapters::McpOAuthProxyService>,
    wsl_tx: std::sync::mpsc::Sender<AppResult<Vec<arcpi_contract::WslDistroInfo>>>,
    wsl_rx: std::sync::mpsc::Receiver<AppResult<Vec<arcpi_contract::WslDistroInfo>>>,
    wsl_dir_tx: std::sync::mpsc::Sender<AppResult<arcpi_contract::WslDirListing>>,
    wsl_dir_rx: std::sync::mpsc::Receiver<AppResult<arcpi_contract::WslDirListing>>,
    transcript_tx: std::sync::mpsc::Sender<TranscriptTelemetryResult>,
    transcript_rx: std::sync::mpsc::Receiver<TranscriptTelemetryResult>,
    transcript_cache: TranscriptUsageCache,
    platform: PlatformBridge,
}

impl Default for ProcessRuntimeBridge {
    fn default() -> Self {
        let (probe_tx, probe_rx) = std::sync::mpsc::channel();
        let (mcp_probe_tx, mcp_probe_rx) = std::sync::mpsc::channel();
        let (mcp_registry_tx, mcp_registry_rx) = std::sync::mpsc::channel();
        let (mcp_oauth_tx, mcp_oauth_rx) = std::sync::mpsc::channel();
        let store_path = arcpi_core::default_extensions_root().join("oauth-store.json");
        let protect: arcpi_adapters::ProtectFn = std::sync::Arc::new(|bytes| {
            crate::platform::dpapi_protect(bytes).map_err(|e| e.message)
        });
        let unprotect: arcpi_adapters::UnprotectFn = std::sync::Arc::new(|bytes| {
            crate::platform::dpapi_unprotect(bytes).map_err(|e| e.message)
        });
        let opener: arcpi_adapters::OpenBrowserFn = std::sync::Arc::new(|url| {
            crate::platform::platform_open_url(url).map_err(|e| e.message)
        });
        let mcp_oauth_proxy = match arcpi_adapters::McpOAuthProxyService::start(
            store_path,
            protect,
            unprotect,
            opener,
            mcp_oauth_tx,
        ) {
            Ok(svc) => Some(svc),
            Err(err) => {
                tracing::warn!(error = %err, "failed to start local MCP OAuth proxy");
                None
            }
        };
        let (wsl_tx, wsl_rx) = std::sync::mpsc::channel();
        let (wsl_dir_tx, wsl_dir_rx) = std::sync::mpsc::channel();
        let (transcript_tx, transcript_rx) = std::sync::mpsc::channel();
        Self {
            sessions: HashMap::new(),
            terminals: HashMap::new(),
            probe_tx,
            probe_rx,
            mcp_probe_tx,
            mcp_probe_rx,
            mcp_registry_tx,
            mcp_registry_rx,
            mcp_oauth_rx,
            mcp_oauth_proxy,
            wsl_tx,
            wsl_rx,
            wsl_dir_tx,
            wsl_dir_rx,
            transcript_tx,
            transcript_rx,
            transcript_cache: std::sync::Arc::new(std::sync::Mutex::new(HashMap::new())),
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
            other if other.is_acp() => Box::new(AcpAdapter::new(other)),
            _ => Box::new(AcpAdapter::new(kind)),
        }
    }

    /// 把新会话放入运行时槽位；若槽位中是已退出的旧进程则先清理再替换。
    fn spawn_into_slot(
        &mut self,
        session_id: SessionId,
        codec: Box<dyn ProtocolCodec>,
        start_cmd: &AgentCommand,
    ) -> AppResult<()> {
        if let Some(existing) = self.sessions.get_mut(&session_id) {
            if existing.is_running() {
                return Ok(());
            }
            self.sessions.remove(&session_id);
        }
        let session = ProcessSession::spawn(session_id.clone(), codec, start_cmd)?;
        self.sessions.insert(session_id, session);
        Ok(())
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
        if let Some(existing) = self.sessions.get_mut(session_id) {
            if existing.is_running() {
                return Ok(());
            }
            self.sessions.remove(session_id);
        }
        let codec: Box<dyn ProtocolCodec> = match kind {
            AgentKind::Claude => {
                let mut adapter = ClaudeAdapter::new();
                if let Some(ext_id) = resume_external_id
                    .as_deref()
                    .filter(|s| !s.trim().is_empty())
                {
                    let cwd_str = cwd.to_string_lossy();
                    if let Some(totals) = resolve_inherited_totals(
                        &self.transcript_cache,
                        &cwd_str,
                        ext_id,
                        arcpi_adapters::claude_transcript::read_claude_transcript_telemetry,
                    ) {
                        adapter = adapter.with_inherited_totals(totals);
                    }
                }
                Box::new(adapter)
            }
            _ => Self::make_codec(kind),
        };
        self.spawn_into_slot(session_id.clone(), codec, start_cmd)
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

    fn probe_mcp_server_async(&mut self, server_id: &str, transport: arcpi_contract::McpTransport) {
        let server_id = server_id.to_owned();
        let tx = self.mcp_probe_tx.clone();
        std::thread::spawn(move || {
            let res = arcpi_adapters::probe_mcp_server(
                &server_id,
                &transport,
                std::time::Duration::from_secs(8),
            );
            let _ = tx.send(res);
        });
    }

    fn take_mcp_probe_results(&mut self) -> Vec<arcpi_contract::McpProbeResult> {
        self.mcp_probe_rx.try_iter().collect()
    }

    fn search_mcp_registry_async(&mut self, query: &str) {
        let query = query.to_owned();
        let tx = self.mcp_registry_tx.clone();
        std::thread::spawn(move || {
            let cache_dir = arcpi_core::default_extensions_root();
            let res = arcpi_adapters::search_mcp_registry(
                &query,
                &cache_dir,
                std::time::Duration::from_secs(12),
            );
            let _ = tx.send(res);
        });
    }

    fn take_mcp_registry_results(&mut self) -> Vec<arcpi_contract::RegistrySearchResult> {
        self.mcp_registry_rx.try_iter().collect()
    }

    fn mcp_oauth_sync_servers(&mut self, servers: &[arcpi_contract::ManagedMcpServer]) {
        if let Some(proxy) = &self.mcp_oauth_proxy {
            proxy.register_servers(servers);
        }
    }

    fn mcp_oauth_statuses(
        &self,
    ) -> std::collections::HashMap<String, arcpi_contract::McpOAuthState> {
        self.mcp_oauth_proxy
            .as_ref()
            .map(arcpi_adapters::McpOAuthProxyService::status_snapshot)
            .unwrap_or_default()
    }

    fn mcp_proxy_overrides(
        &self,
    ) -> std::collections::BTreeMap<String, arcpi_contract::McpTransport> {
        self.mcp_oauth_proxy
            .as_ref()
            .map(arcpi_adapters::McpOAuthProxyService::proxy_transport_overrides)
            .unwrap_or_default()
    }

    fn mcp_oauth_connect_async(
        &mut self,
        server_id: &str,
        title: &str,
        url: &str,
        headers: std::collections::BTreeMap<String, String>,
    ) {
        if let Some(proxy) = &self.mcp_oauth_proxy {
            proxy.start_connect(server_id, title, url, headers);
        }
    }

    fn mcp_oauth_reopen_browser(&mut self, server_id: &str) {
        if let Some(proxy) = &self.mcp_oauth_proxy {
            let _ = proxy.reopen_browser(server_id);
        }
    }

    fn mcp_oauth_cancel(&mut self, server_id: &str) {
        if let Some(proxy) = &self.mcp_oauth_proxy {
            proxy.cancel_connect(server_id);
        }
    }

    fn mcp_oauth_disconnect(&mut self, server_id: &str) {
        if let Some(proxy) = &self.mcp_oauth_proxy {
            proxy.disconnect(server_id);
        }
    }

    fn take_mcp_oauth_updates(&mut self) -> Vec<arcpi_contract::McpOAuthUpdateEvent> {
        self.mcp_oauth_rx.try_iter().collect()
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
        let slot = match PtyTerminalSession::spawn(cwd, shell, 120, 32) {
            Ok(pty) => TerminalSlot::Pty(pty),
            Err(err) => {
                tracing::warn!(error = %err.message, "ConPTY unavailable, falling back to pipe terminal");
                TerminalSlot::Pipe(TerminalSession::spawn_with_shell(cwd, shell)?)
            }
        };
        self.terminals.insert(terminal_id.to_owned(), slot);
        Ok(())
    }

    fn terminal_send_line(&mut self, terminal_id: &str, line: &str) -> AppResult<()> {
        let session = self.terminals.get_mut(terminal_id).ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterProtocolError, "终端未启动或已退出")
        })?;
        session.send_line(line)
    }

    fn terminal_write_bytes(&mut self, terminal_id: &str, bytes: &[u8]) -> AppResult<()> {
        let session = self.terminals.get_mut(terminal_id).ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterProtocolError, "终端未启动或已退出")
        })?;
        session.write_bytes(bytes)
    }

    fn terminal_resize(&mut self, terminal_id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let session = self.terminals.get_mut(terminal_id).ok_or_else(|| {
            AppError::new(AppErrorCode::AdapterProtocolError, "终端未启动或已退出")
        })?;
        session.resize(cols, rows)
    }

    fn terminal_scroll(&mut self, terminal_id: &str, delta: isize) {
        if let Some(session) = self.terminals.get_mut(terminal_id) {
            session.scroll(delta);
        }
    }

    fn terminal_snapshot(
        &mut self,
        terminal_id: &str,
    ) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        self.terminals
            .get(terminal_id)
            .and_then(TerminalSlot::snapshot)
    }

    fn terminal_snapshot_with_extra(
        &mut self,
        terminal_id: &str,
        extra_lines: usize,
    ) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        self.terminals
            .get(terminal_id)
            .and_then(|slot| slot.snapshot_with_extra(extra_lines))
    }

    fn terminal_take_events(
        &mut self,
        terminal_id: &str,
    ) -> Vec<arcpi_contract::TerminalRuntimeEvent> {
        self.terminals
            .get_mut(terminal_id)
            .map(TerminalSlot::take_events)
            .unwrap_or_default()
    }

    fn terminal_history_text(
        &mut self,
        terminal_id: &str,
        max_lines: usize,
    ) -> Option<arcpi_contract::TerminalHistoryText> {
        self.terminals
            .get(terminal_id)
            .and_then(|slot| slot.history_text(max_lines))
    }

    fn terminal_recent_output(&mut self, terminal_id: &str) -> Option<Vec<u8>> {
        self.terminals
            .get(terminal_id)
            .and_then(|slot| slot.recent_output())
    }

    fn terminal_feed_history(&mut self, terminal_id: &str, bytes: &[u8]) -> AppResult<()> {
        if let Some(slot) = self.terminals.get_mut(terminal_id) {
            slot.feed_history(bytes);
        }
        Ok(())
    }

    fn terminal_drain(&mut self, terminal_id: &str) -> String {
        self.terminals
            .get_mut(terminal_id)
            .map(TerminalSlot::drain_output)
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
            .is_some_and(TerminalSlot::is_running)
    }

    fn terminal_exit_code(&mut self, terminal_id: &str) -> Option<i32> {
        self.terminals
            .get(terminal_id)
            .and_then(TerminalSlot::exit_code)
    }

    fn sync_platform_settings(&mut self, settings: &PlatformSettings) {
        self.platform.sync_settings(settings);
    }

    fn show_system_notification(&mut self, notification: &SystemNotification) {
        self.platform.show_notification(notification);
    }

    fn begin_floating_ball_drag(&mut self, title: &str) {
        self.platform.begin_floating_ball_drag(title);
    }

    fn set_floating_ball_region(&mut self, title: &str) {
        self.platform.set_floating_ball_region(title);
    }

    fn is_cursor_over_own_windows(&self, titles: &[&str], margin_px: i32) -> Option<bool> {
        self.platform.is_cursor_over_own_windows(titles, margin_px)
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

    fn open_external_terminal(&mut self, cwd: &str) -> AppResult<()> {
        self.platform.open_terminal(cwd)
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

    fn load_transcript_telemetry_async(
        &mut self,
        tab_key: &str,
        cwd: &str,
        external_session_id: &str,
    ) {
        let tx = self.transcript_tx.clone();
        let cache = self.transcript_cache.clone();
        let tab_key = tab_key.to_owned();
        let cwd = cwd.to_owned();
        let ext_id = external_session_id.to_owned();
        std::thread::spawn(move || {
            let result =
                arcpi_adapters::claude_transcript::read_claude_transcript_telemetry(&cwd, &ext_id);
            if let Ok(mut guard) = cache.lock() {
                guard.insert(
                    (cwd.clone(), ext_id.clone()),
                    result.as_ref().map(|t| t.model_usage.clone()),
                );
            }
            let _ = tx.send((tab_key, ext_id, result));
        });
    }

    fn take_transcript_telemetry_results(
        &mut self,
    ) -> Vec<(String, String, Option<arcpi_contract::TranscriptTelemetry>)> {
        self.transcript_rx.try_iter().collect()
    }

    fn list_wsl_distros_async(&mut self) {
        let tx = self.wsl_tx.clone();
        std::thread::spawn(move || {
            let result = arcpi_adapters::wsl::list_wsl_distros();
            let _ = tx.send(result);
        });
    }

    fn take_wsl_distro_results(&mut self) -> Option<AppResult<Vec<arcpi_contract::WslDistroInfo>>> {
        let mut latest = None;
        while let Ok(res) = self.wsl_rx.try_recv() {
            latest = Some(res);
        }
        latest
    }

    fn probe_wsl_executable_async(&mut self, request_id: &str, distro: &str, executable: &str) {
        let request_id = request_id.to_owned();
        let distro = distro.to_owned();
        let executable = executable.to_owned();
        let tx = self.probe_tx.clone();
        std::thread::spawn(move || {
            let result = arcpi_adapters::wsl::probe_wsl_executable_version(&distro, &executable);
            let _ = tx.send((request_id, result));
        });
    }

    fn list_wsl_dirs_async(&mut self, distro: &str, posix_path: &str) {
        let distro = distro.to_owned();
        let posix_path = posix_path.to_owned();
        let tx = self.wsl_dir_tx.clone();
        std::thread::spawn(move || {
            let result = arcpi_adapters::wsl::list_wsl_directories(&distro, &posix_path);
            let _ = tx.send(result);
        });
    }

    fn take_wsl_dir_results(&mut self) -> Option<AppResult<arcpi_contract::WslDirListing>> {
        let mut latest = None;
        while let Ok(res) = self.wsl_dir_rx.try_recv() {
            latest = Some(res);
        }
        latest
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
    fn terminal_bridge_runs_powershell_command() {
        let mut bridge = ProcessRuntimeBridge::new();
        let id = "test-terminal-ps";
        bridge
            .terminal_start_with_shell(id, None, "powershell")
            .expect("start powershell terminal");
        bridge
            .terminal_send_line(id, "Write-Output arcpi_ps_conpty_ok")
            .expect("send powershell line");
        let mut output = String::new();
        for _ in 0..160 {
            output.push_str(&bridge.terminal_drain(id));
            if output.contains("arcpi_ps_conpty_ok") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(
            output.contains("arcpi_ps_conpty_ok"),
            "powershell terminal output missing marker: {output:?}"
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

    struct ShortLivedCodec {
        spawns: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }

    impl ProtocolCodec for ShortLivedCodec {
        fn kind(&self) -> AgentKind {
            AgentKind::Claude
        }

        fn build_spawn_args(&self, _cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
            self.spawns
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            #[cfg(windows)]
            {
                Ok((
                    "cmd".to_owned(),
                    vec!["/C".to_owned(), "exit".to_owned(), "3".to_owned()],
                ))
            }
            #[cfg(not(windows))]
            {
                Ok(("sh".to_owned(), vec!["-c".to_owned(), "exit 3".to_owned()]))
            }
        }

        fn encode_command(&mut self, _cmd: &AgentCommand) -> AppResult<Vec<String>> {
            Ok(Vec::new())
        }

        fn parse_line(&mut self, _line: &str) -> Vec<arcpi_contract::AgentEvent> {
            Vec::new()
        }
    }

    fn runtime_test_start_cmd(session_id: &SessionId) -> AgentCommand {
        AgentCommand::StartSession {
            session_id: session_id.clone(),
            cwd: std::env::current_dir().expect("cwd"),
            executable: "ignored".to_owned(),
            model: None,
            permission_mode: arcpi_contract::PermissionMode::Manual,
            extra_args: Vec::new(),
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: false,
        }
    }

    #[test]
    fn dead_session_is_replaced_and_removed_from_runtime() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let mut bridge = ProcessRuntimeBridge::new();
        let session_id = SessionId::new_v7();
        let cmd = runtime_test_start_cmd(&session_id);
        let spawns = Arc::new(AtomicUsize::new(0));

        bridge
            .spawn_into_slot(
                session_id.clone(),
                Box::new(ShortLivedCodec {
                    spawns: Arc::clone(&spawns),
                }),
                &cmd,
            )
            .expect("first spawn");
        assert_eq!(spawns.load(Ordering::SeqCst), 1);

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && bridge.session_is_running(&session_id) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!bridge.session_is_running(&session_id));

        bridge
            .spawn_into_slot(
                session_id.clone(),
                Box::new(ShortLivedCodec {
                    spawns: Arc::clone(&spawns),
                }),
                &cmd,
            )
            .expect("respawn dead session");
        assert_eq!(spawns.load(Ordering::SeqCst), 2);

        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline && bridge.session_is_running(&session_id) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let err = bridge
            .send_command(
                &session_id,
                AgentCommand::InterruptTurn {
                    session_id: session_id.clone(),
                },
            )
            .expect_err("dead session must reject commands");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
        assert!(!bridge.sessions.contains_key(&session_id));
    }

    #[test]
    fn resolve_inherited_totals_caches_local_and_skips_sync_wsl_miss() {
        let cache: TranscriptUsageCache =
            std::sync::Arc::new(std::sync::Mutex::new(HashMap::new()));
        let mut calls = 0usize;

        // WSL 路径未命中缓存时不得触发同步 reader
        let wsl = r"\\wsl.localhost\Ubuntu\home\dev\proj";
        let res = resolve_inherited_totals(&cache, wsl, "ext-1", |_, _| {
            calls += 1;
            None
        });
        assert!(res.is_none());
        assert_eq!(calls, 0);

        // 后台写入缓存后 WSL 可直接命中
        let mut sample = std::collections::BTreeMap::new();
        sample.insert(
            "claude-sonnet".to_owned(),
            arcpi_contract::ModelUsageSnapshot {
                input_tokens: 42,
                ..Default::default()
            },
        );
        cache
            .lock()
            .unwrap()
            .insert((wsl.to_owned(), "ext-1".to_owned()), Some(sample.clone()));
        let hit = resolve_inherited_totals(&cache, wsl, "ext-1", |_, _| {
            calls += 1;
            None
        });
        assert_eq!(hit, Some(sample));
        assert_eq!(calls, 0);

        // 本机路径未命中时读取一次并缓存
        let local = r"E:\work\proj";
        let _ = resolve_inherited_totals(&cache, local, "ext-2", |_, _| {
            calls += 1;
            None
        });
        let _ = resolve_inherited_totals(&cache, local, "ext-2", |_, _| {
            calls += 1;
            None
        });
        assert_eq!(calls, 1);
    }
}
