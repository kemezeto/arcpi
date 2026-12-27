//! 桌面远程访问控制接口：UI 设置页通过它启停远程服务、生成配对、确认配对与撤销设备。
//!
//! 具体实现位于 `arcpi-app`（依赖 `arcpi-remote` 与 SQLite 持久化），
//! 保持 `arcpi-ui` 不直接依赖 `arcpi-remote` 的分层约束。

use arcpi_contract::AppResult;

/// 远程访问服务快照（供设置页轮询渲染）。
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RemoteAccessSnapshot {
    pub running: bool,
    pub listen_addr: Option<String>,
    /// 当前指定的绑定 IPv4（`None` 表示全部网卡 `0.0.0.0`）。
    pub bind_ip: Option<String>,
    /// 探测到的本机可用 IPv4 地址（含 Tailscale / 局域网网卡）。
    pub available_ips: Vec<String>,
    /// 当前主机静态公钥短指纹（便于用户核对身份）。
    pub host_key_fingerprint: String,
    /// 当前配置的自托管中继源地址（`http://host:4568`）。
    pub relay_url: Option<String>,
    /// 桌面宿主与中继的出站隧道是否已连接。
    pub relay_connected: bool,
    /// 最近一次中继连接错误信息。
    pub relay_error: Option<String>,
    pub error: Option<String>,
    pub pairing: Option<RemotePairingOfferView>,
    pub pending_pairings: Vec<RemotePairingRequestView>,
    pub devices: Vec<RemoteDeviceView>,
}

/// 当前一次性配对链接（含秘密，仅在设置页展示，禁止写日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePairingOfferView {
    pub link: String,
    pub short_code: String,
    pub expires_at_ms: i64,
}

/// 等待桌面端人工确认的配对请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePairingRequestView {
    pub id: String,
    pub device_name: String,
    pub verification_code: String,
}

/// 已配对设备公开视图。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDeviceView {
    pub id: String,
    pub name: String,
    pub public_key: String,
    pub added_at_ms: i64,
    pub online: bool,
    pub transport: Option<String>,
    pub last_seen_ms: Option<i64>,
}

/// 远程访问控制接口（`Send` 以便被桌面 shell 持有）。
pub trait RemoteAccessController: Send {
    /// 启用/停用远程服务；`allow_lan` 为真时监听局域网/虚拟网卡地址，否则仅监听 `127.0.0.1`。
    fn set_enabled(&mut self, enabled: bool, allow_lan: bool) -> AppResult<()>;
    /// 指定局域网模式下绑定的 IPv4（`None` 表示 `0.0.0.0` 全部网卡）。
    fn set_bind_ip(&mut self, bind_ip: Option<String>) -> AppResult<()>;
    /// 设置远程服务监听端口（需在 `1024..=65535` 范围内）；运行中会自动切换端口重启监听。
    fn set_port(&mut self, port: u16) -> AppResult<()>;
    /// 重新生成主机身份密钥并清空所有已配对设备与活动连接。
    fn reset_host_identity(&mut self) -> AppResult<()>;
    /// 配置自托管加密中继（传 `None` 表示停用中继）。
    fn set_relay(&mut self, url: Option<String>, access_key: Option<String>) -> AppResult<()>;
    /// 探测当前配置的中继健康状态。
    fn check_relay(&self) -> AppResult<String>;
    /// 生成新的一次性配对链接（短码随附展示）。
    fn issue_pairing(&mut self) -> AppResult<()>;
    /// 确认或拒绝一条待配对请求。
    fn confirm_pairing(&mut self, request_id: &str, accept: bool) -> AppResult<()>;
    /// 撤销已配对设备。
    fn revoke_device(&mut self, device_id: &str) -> AppResult<()>;
    /// 当前服务状态快照。
    fn snapshot(&self) -> RemoteAccessSnapshot;
    /// 取出自上次调用以来变更过的设备列表（供 UI 线程通过 `AppCore` 落盘）。
    fn take_dirty_devices(&mut self) -> Option<Vec<RemoteDeviceView>>;
    /// 取出自上次调用以来重置过的主机身份 `(public_key, private_key)`（供 UI 线程落盘）。
    fn take_dirty_identity(&mut self) -> Option<(String, String)>;
}
