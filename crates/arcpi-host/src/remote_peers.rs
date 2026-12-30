//! 桌面端多主机互连（主控端）接口定义（ADR-028 Phase 2）：
//! UI 设置页与侧栏主机切换器通过此 trait 管理已配对的远端 ArcPi 主机，
//! 具体网络与 Noise 客户端实现位于 `arcpi-app`（依赖 `arcpi-remote`），
//! 保持 `arcpi-ui` 不直接依赖 `arcpi-remote` 的分层约束。

use arcpi_contract::{AgentEventEnvelope, AgentKind, AppResult, ApprovalDecision};
use serde::{Deserialize, Serialize};

/// 远端主机当前连接状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RemotePeerStatus {
    Online,
    Connecting,
    #[default]
    Offline,
}

/// 持久化在本地的已配对远端主机记录（不含任何私钥或凭证）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePeerRecord {
    pub host_id: String,
    pub name: String,
    #[serde(default)]
    pub os: String,
    #[serde(default)]
    pub arch: String,
    /// 对端静态 Noise 公钥（32 字节，Base64URL 无填充）。
    pub public_key: String,
    #[serde(default)]
    pub addresses: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay_url: Option<String>,
}

/// 远端主机上的工作空间摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePeerSpaceView {
    pub id: String,
    pub name: String,
    pub root_path: String,
}

/// 远端主机上的会话摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePeerSessionView {
    pub id: String,
    pub space_id: String,
    pub title: String,
    pub agent_kind: String,
    pub status: String,
    pub updated_at_ms: i64,
}

/// 远端主机上的单条历史消息摘要。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemotePeerMessageView {
    pub id: String,
    pub role: String,
    pub content: String,
    #[serde(default)]
    pub thinking: String,
    pub created_at_ms: i64,
}

/// 远端主机实时状态快照（供设置页与侧栏主机切换器渲染）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePeerView {
    pub record: RemotePeerRecord,
    pub status: RemotePeerStatus,
    pub connected_addr: Option<String>,
    pub last_error: Option<String>,
    pub spaces: Vec<RemotePeerSpaceView>,
    pub sessions: Vec<RemotePeerSessionView>,
    pub running_sessions: usize,
}

/// 远端主机异步 RPC 回调结果（由后台线程产出，UI 轮询线程无阻塞消费）。
#[derive(Debug, Clone)]
pub enum RemotePeerRpcOutcome {
    MessagesLoaded {
        host_id: String,
        session_id: String,
        result: AppResult<Vec<RemotePeerMessageView>>,
    },
    MessageSent {
        host_id: String,
        session_id: String,
        result: AppResult<()>,
    },
    SessionCreated {
        host_id: String,
        space_id: String,
        space_name: String,
        result: AppResult<RemotePeerSessionView>,
    },
    ActionFailed {
        host_id: String,
        session_id: String,
        message: String,
    },
}

/// 多主机互连主控端管理接口（`Send` 以便被桌面 shell 持有）。
pub trait RemotePeerManager: Send {
    /// 启动时恢复持久化的远端主机记录并异步尝试重连。
    fn restore_peers(&mut self, peers: Vec<RemotePeerRecord>);
    /// 通过 `arcpi://pair#...` 配对链接向对端发起配对并连接。
    fn pair_with_link(&mut self, link: &str) -> AppResult<()>;
    /// 一键在本地 WSL2 发行版内拉起 `~/.local/bin/arcpi-hostd` 并自动配对连接。
    fn connect_local_wsl_hostd(
        &mut self,
        distro: Option<String>,
        spaces: Vec<String>,
    ) -> AppResult<()>;
    /// 重新连接指定已配对远端主机。
    fn connect_peer(&mut self, host_id: &str) -> AppResult<()>;
    /// 主动断开指定远端主机连接（保留配对记录）。
    fn disconnect_peer(&mut self, host_id: &str);
    /// 断开并移除指定远端主机记录。
    fn remove_peer(&mut self, host_id: &str);
    /// 刷新已连接远端主机的空间与会话摘要。
    fn refresh_peer(&mut self, host_id: &str) -> AppResult<()>;
    /// 获取全部远端主机实时快照。
    fn snapshot(&self) -> Vec<RemotePeerView>;
    /// 取出自上次调用以来变更过的持久化远端主机列表。
    fn take_dirty_peers(&mut self) -> Option<Vec<RemotePeerRecord>>;
    /// 取出全部已连接远端主机新收到的实时事件 `(host_id, envelope)`。
    fn drain_peer_events(&mut self) -> Vec<(String, AgentEventEnvelope)>;
    /// 拉取远端会话的最近历史消息。
    fn fetch_session_messages(
        &self,
        host_id: &str,
        session_id: &str,
        limit: usize,
    ) -> AppResult<Vec<RemotePeerMessageView>>;
    /// 向远端会话发送一条用户消息。
    fn send_session_message(&self, host_id: &str, session_id: &str, text: &str) -> AppResult<()>;
    /// 中断远端会话当前回合。
    fn interrupt_session(&self, host_id: &str, session_id: &str) -> AppResult<()>;
    /// 提交远端会话的审批决议（按 `external_request_id` 幂等）。
    fn resolve_approval(
        &self,
        host_id: &str,
        session_id: &str,
        external_request_id: &str,
        decision: ApprovalDecision,
        feedback: Option<String>,
    ) -> AppResult<()>;
    /// 在远端主机指定工作空间下新建会话。
    fn create_session(
        &self,
        host_id: &str,
        cwd: &str,
        project_name: &str,
        kind: AgentKind,
        title: &str,
    ) -> AppResult<RemotePeerSessionView>;
    /// 异步拉取远端会话历史（不阻塞 UI 线程）。
    fn fetch_session_messages_async(&self, host_id: &str, session_id: &str, limit: usize);
    /// 异步发送远端会话用户消息（不阻塞 UI 线程）。
    fn send_session_message_async(&self, host_id: &str, session_id: &str, text: &str);
    /// 异步中断远端会话回合（不阻塞 UI 线程）。
    fn interrupt_session_async(&self, host_id: &str, session_id: &str);
    /// 异步提交远端审批决议（不阻塞 UI 线程）。
    fn resolve_approval_async(
        &self,
        host_id: &str,
        session_id: &str,
        external_request_id: &str,
        decision: ApprovalDecision,
        feedback: Option<String>,
    );
    /// 异步在远端工作空间新建会话（不阻塞 UI 线程）。
    fn create_session_async(
        &self,
        host_id: &str,
        space_id: &str,
        cwd: &str,
        project_name: &str,
        kind: AgentKind,
        title: &str,
    );
    /// 取出全部已完成的异步 RPC 结果。
    fn drain_rpc_outcomes(&mut self) -> Vec<RemotePeerRpcOutcome>;
}
