use arcpi_contract::{AgentCommand, AgentEventEnvelope, AgentKind, AppResult, SessionId};

/// 需要由平台层真实应用的偏好集合（启动项、托盘、后台与通知）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlatformSettings {
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub keep_running_in_bg: bool,
    pub notify_on_approval: bool,
    pub notify_on_complete: bool,
}

/// 系统原生通知请求（不包含任何凭据或环境变量）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SystemNotification {
    pub title: String,
    pub body: String,
    pub session_key: String,
}

/// 平台层回传给 UI 的事件（托盘菜单/通知点击/退出）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlatformEvent {
    ShowMainWindow,
    ShowSettings,
    OpenSession(String),
    QuitRequested,
    Error(String),
}

/// UI 层与进程适配层之间的边界接口（保持 arcpi-ui 不依赖 arcpi-adapters，见 specs/project.md P3）。
pub trait SessionRuntime: Send {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()>;
    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()>;
    fn drain_events(&mut self) -> Vec<AgentEventEnvelope>;
    fn stop_session(&mut self, session_id: &SessionId);
    /// 查询某会话的子进程是否仍存活；默认返回 `true` 以兼容无进程运行时。
    fn session_is_running(&mut self, session_id: &SessionId) -> bool {
        let _ = session_id;
        true
    }
    /// 后台/适配器层检测可执行文件版本，UI 层不直接 spawn 子进程（P3）。
    fn probe_executable(&mut self, executable: &str) -> AppResult<String> {
        let _ = executable;
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持可执行文件检测",
        ))
    }

    /// 异步检测可执行文件版本（后台线程执行，避免阻塞 UI）。
    fn probe_executable_async(&mut self, request_id: &str, executable: &str) {
        let _ = (request_id, executable);
    }

    fn take_probe_results(&mut self) -> Vec<(String, AppResult<String>)> {
        Vec::new()
    }

    /// 异步执行 MCP 服务连接探活与 `tools/list`（后台线程执行，避免阻塞 UI）。
    fn probe_mcp_server_async(&mut self, server_id: &str, transport: arcpi_contract::McpTransport) {
        let _ = (server_id, transport);
    }

    /// 收集已完成异步探活的 MCP 结果。
    fn take_mcp_probe_results(&mut self) -> Vec<arcpi_contract::McpProbeResult> {
        Vec::new()
    }

    /// 异步在线搜索官方 MCP Registry（优先命中 24h 本地缓存）。
    fn search_mcp_registry_async(&mut self, query: &str) {
        let _ = query;
    }

    /// 收集已完成异步搜索的官方 MCP Registry 结果。
    fn take_mcp_registry_results(&mut self) -> Vec<arcpi_contract::RegistrySearchResult> {
        Vec::new()
    }

    /// 同步托管 MCP 列表到本地 OAuth 代理路由表。
    fn mcp_oauth_sync_servers(&mut self, servers: &[arcpi_contract::ManagedMcpServer]) {
        let _ = servers;
    }

    /// 获取当前所有托管 MCP 服务的脱敏 OAuth 连接状态快照。
    fn mcp_oauth_statuses(
        &self,
    ) -> std::collections::HashMap<String, arcpi_contract::McpOAuthState> {
        std::collections::HashMap::new()
    }

    /// 获取已连接 OAuth 服务的本地代理覆盖映射（`server_id -> loopback Http`）。
    fn mcp_proxy_overrides(
        &self,
    ) -> std::collections::BTreeMap<String, arcpi_contract::McpTransport> {
        std::collections::BTreeMap::new()
    }

    /// 发起后台 OAuth 2.1（PKCE + DCR + Loopback）授权登录。
    fn mcp_oauth_connect_async(
        &mut self,
        server_id: &str,
        title: &str,
        url: &str,
        headers: std::collections::BTreeMap<String, String>,
    ) {
        let _ = (server_id, title, url, headers);
    }

    /// 在系统默认浏览器中重新打开指定活跃登录会话的授权链接。
    fn mcp_oauth_reopen_browser(&mut self, server_id: &str) {
        let _ = server_id;
    }

    /// 取消指定服务的活跃 OAuth 登录会话。
    fn mcp_oauth_cancel(&mut self, server_id: &str) {
        let _ = server_id;
    }

    /// 断开指定服务的 OAuth 连接并删除 DPAPI 加密令牌。
    fn mcp_oauth_disconnect(&mut self, server_id: &str) {
        let _ = server_id;
    }

    /// 收集后台 OAuth 状态变更事件。
    fn take_mcp_oauth_updates(&mut self) -> Vec<arcpi_contract::McpOAuthUpdateEvent> {
        Vec::new()
    }

    /// 右侧拓展栏终端：启动、写入、读取与停止均通过运行时代理子进程（P3）。
    fn terminal_start(&mut self, terminal_id: &str, cwd: Option<&str>) -> AppResult<()> {
        let _ = (terminal_id, cwd);
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持终端",
        ))
    }

    /// 按用户设置的 shell（cmd / powershell）启动终端；默认退化为 `terminal_start`。
    fn terminal_start_with_shell(
        &mut self,
        terminal_id: &str,
        cwd: Option<&str>,
        shell: &str,
    ) -> AppResult<()> {
        let _ = shell;
        self.terminal_start(terminal_id, cwd)
    }

    fn terminal_send_line(&mut self, terminal_id: &str, line: &str) -> AppResult<()> {
        let _ = (terminal_id, line);
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持终端",
        ))
    }

    fn terminal_drain(&mut self, terminal_id: &str) -> String {
        let _ = terminal_id;
        String::new()
    }

    fn terminal_stop(&mut self, terminal_id: &str) {
        let _ = terminal_id;
    }

    fn terminal_is_running(&mut self, terminal_id: &str) -> bool {
        let _ = terminal_id;
        false
    }

    fn terminal_exit_code(&mut self, terminal_id: &str) -> Option<i32> {
        let _ = terminal_id;
        None
    }

    /// 向交互式 PTY 终端直接写入原始按键/粘贴字节流。
    fn terminal_write_bytes(&mut self, terminal_id: &str, bytes: &[u8]) -> AppResult<()> {
        let text = String::from_utf8_lossy(bytes);
        self.terminal_send_line(terminal_id, text.trim_end_matches(['\r', '\n']))
    }

    /// 调整交互式 PTY 终端行列尺寸。
    fn terminal_resize(&mut self, terminal_id: &str, cols: u16, rows: u16) -> AppResult<()> {
        let _ = (terminal_id, cols, rows);
        Ok(())
    }

    /// 滚动交互式 PTY 终端回滚缓冲（正数向上翻阅历史，负数向最新回落）。
    fn terminal_scroll(&mut self, terminal_id: &str, delta: isize) {
        let _ = (terminal_id, delta);
    }

    /// 获取交互式 PTY 终端当前屏幕快照（回退管道模式时返回 `None`）。
    fn terminal_snapshot(
        &mut self,
        terminal_id: &str,
    ) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        let _ = terminal_id;
        None
    }

    /// 获取带额外底部历史行的终端快照（供折叠块输出后补齐底部显示行）。
    fn terminal_snapshot_with_extra(
        &mut self,
        terminal_id: &str,
        extra_lines: usize,
    ) -> Option<arcpi_contract::TerminalScreenSnapshot> {
        let _ = extra_lines;
        self.terminal_snapshot(terminal_id)
    }

    /// 取出终端运行时事件（Cwd / Bell / Notify / Clipboard / Link）。
    fn terminal_take_events(
        &mut self,
        terminal_id: &str,
    ) -> Vec<arcpi_contract::TerminalRuntimeEvent> {
        let _ = terminal_id;
        Vec::new()
    }

    /// 读取终端回滚缓冲 + 当前屏幕文本（供全量查找）。
    fn terminal_history_text(
        &mut self,
        terminal_id: &str,
        max_lines: usize,
    ) -> Option<arcpi_contract::TerminalHistoryText> {
        let _ = (terminal_id, max_lines);
        None
    }

    /// 读取终端最近输出（用于恢复上次画面）。
    fn terminal_recent_output(&mut self, terminal_id: &str) -> Option<Vec<u8>> {
        let _ = terminal_id;
        None
    }

    /// 启动终端后预写入上次保存的最近输出。
    fn terminal_feed_history(&mut self, terminal_id: &str, bytes: &[u8]) -> AppResult<()> {
        let _ = (terminal_id, bytes);
        Ok(())
    }

    /// 把设置页中的平台相关偏好同步到宿主（启动项/托盘/后台常驻）。
    fn sync_platform_settings(&mut self, settings: &PlatformSettings) {
        let _ = settings;
    }

    /// 发送系统原生通知（失败时静默降级，不阻塞 UI）。
    fn show_system_notification(&mut self, notification: &SystemNotification) {
        let _ = notification;
    }

    /// 进入桌面悬浮球窗口的系统拖动（平台层按窗口标题定位）。
    fn begin_floating_ball_drag(&mut self, title: &str) {
        let _ = title;
    }

    /// 将桌面悬浮球窗口裁剪为圆形命中区域（透明角落不拦截鼠标）。
    fn set_floating_ball_region(&mut self, title: &str) {
        let _ = title;
    }

    /// 检测系统鼠标指针当前是否位于指定标题的本进程窗口矩形（含容差）内。
    /// 返回 `None` 表示当前平台不支持精确全局指针查询。
    fn is_cursor_over_own_windows(&self, titles: &[&str], margin_px: i32) -> Option<bool> {
        let _ = (titles, margin_px);
        None
    }

    /// 获取平台事件（托盘菜单、通知点击等），由 UI 轮询消费。
    fn take_platform_events(&mut self) -> Vec<PlatformEvent> {
        Vec::new()
    }

    /// 通过系统默认浏览器打开外部链接（仅允许 http/https）。
    fn open_external_url(&mut self, url: &str) -> AppResult<()> {
        let _ = url;
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持打开外部链接",
        ))
    }

    /// 通过系统文件管理器打开本地已存在的目录（UI 层不直接 spawn 子进程）。
    fn open_local_folder(&mut self, path: &str) -> AppResult<()> {
        let _ = path;
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持打开本地目录",
        ))
    }

    /// 在系统外部终端（优先 Windows Terminal）中打开指定目录。
    fn open_external_terminal(&mut self, cwd: &str) -> AppResult<()> {
        let _ = cwd;
        Err(arcpi_contract::AppError::new(
            arcpi_contract::AppErrorCode::AdapterProtocolError,
            "当前运行时不支持打开外部终端",
        ))
    }

    /// 读取本地 Agent 会话日志（如 Claude `.jsonl`）恢复历史真实计量与最近请求明细。
    fn load_transcript_telemetry(
        &self,
        cwd: &str,
        external_session_id: &str,
    ) -> Option<arcpi_contract::TranscriptTelemetry> {
        let _ = (cwd, external_session_id);
        None
    }

    /// 异步读取本地或 WSL Agent 会话日志（如 Claude `.jsonl`），避免在 UI 主线程阻塞 `wsl.exe`。
    fn load_transcript_telemetry_async(
        &mut self,
        tab_key: &str,
        cwd: &str,
        external_session_id: &str,
    ) {
        let _ = (tab_key, cwd, external_session_id);
    }

    /// 消费后台已完成的 transcript 计量回填结果 `(tab_key, external_session_id, telemetry)`。
    fn take_transcript_telemetry_results(
        &mut self,
    ) -> Vec<(String, String, Option<arcpi_contract::TranscriptTelemetry>)> {
        Vec::new()
    }

    /// 异步探测本机 WSL 发行版列表（通过后台线程调用 `wsl.exe`，不阻塞 UI）。
    fn list_wsl_distros_async(&mut self) {}

    /// 消费后台 WSL 发行版探测结果（若有）。
    fn take_wsl_distro_results(&mut self) -> Option<AppResult<Vec<arcpi_contract::WslDistroInfo>>> {
        None
    }

    /// 在指定 WSL 发行版内异步检测 CLI 可执行文件版本（结果经 `take_probe_results` 返回）。
    fn probe_wsl_executable_async(&mut self, request_id: &str, distro: &str, executable: &str) {
        let _ = (request_id, distro, executable);
    }

    /// 异步读取指定 WSL 发行版内的子目录列表（不经过 Windows 原生文件夹对话框）。
    fn list_wsl_dirs_async(&mut self, distro: &str, posix_path: &str) {
        let _ = (distro, posix_path);
    }

    /// 消费后台 WSL 目录列表结果（若有）。
    fn take_wsl_dir_results(&mut self) -> Option<AppResult<arcpi_contract::WslDirListing>> {
        None
    }
}

/// 把 UI 的 `SessionRuntime` 适配为宿主编排（`arcpi_host::AgentRuntime`）所需的最小接口。
pub struct AgentRuntimeAdapter<'a> {
    runtime: &'a mut dyn SessionRuntime,
}

impl<'a> AgentRuntimeAdapter<'a> {
    pub fn new(runtime: &'a mut dyn SessionRuntime) -> Self {
        Self { runtime }
    }
}

impl arcpi_host::AgentRuntime for AgentRuntimeAdapter<'_> {
    fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()> {
        self.runtime.ensure_started(kind, start_cmd)
    }

    fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()> {
        self.runtime.send_command(session_id, cmd)
    }

    fn drain_events(&mut self) -> Vec<AgentEventEnvelope> {
        self.runtime.drain_events()
    }

    fn stop_session(&mut self, session_id: &SessionId) {
        self.runtime.stop_session(session_id);
    }

    fn session_is_running(&mut self, session_id: &SessionId) -> bool {
        self.runtime.session_is_running(session_id)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noop_runtime_platform_hooks_degrade_gracefully() {
        let mut runtime = NoopRuntime;
        runtime.sync_platform_settings(&PlatformSettings::default());
        runtime.show_system_notification(&SystemNotification {
            title: "t".to_owned(),
            body: "b".to_owned(),
            session_key: "k".to_owned(),
        });
        assert!(runtime.take_platform_events().is_empty());
        assert!(runtime.open_external_url("https://example.com").is_err());
    }
}
