//! 远程访问设置页的 UI 状态（由 `ArcPiShell` 轮询远程控制器快照刷新）。

/// 设置页展示的远程访问状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteAccessUiState {
    pub running: bool,
    pub listen_addr: Option<String>,
    pub bind_ip: Option<String>,
    pub available_ips: Vec<String>,
    pub host_key_fingerprint: String,
    pub relay_url: Option<String>,
    pub relay_connected: bool,
    pub relay_error: Option<String>,
    pub error: Option<String>,
    pub pairing_link: Option<String>,
    pub pairing_code: Option<String>,
    pub pairing_expires_at_ms: Option<i64>,
    pub pending_pairings: Vec<RemotePairingRequestUi>,
    pub devices: Vec<RemoteDeviceUi>,
    /// 重置主机身份按钮的二次确认武装状态（瞬态）。
    pub confirm_reset_identity: bool,
}

/// 等待确认的配对请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemotePairingRequestUi {
    pub id: String,
    pub device_name: String,
    pub verification_code: String,
}

/// 已配对设备。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteDeviceUi {
    pub id: String,
    pub name: String,
    pub added_at_ms: i64,
    pub online: bool,
    pub transport: Option<String>,
    pub last_seen_ms: Option<i64>,
}

impl RemoteAccessUiState {
    /// 用控制器快照覆盖当前展示状态。
    pub fn apply_snapshot(&mut self, snapshot: arcpi_host::RemoteAccessSnapshot) {
        self.running = snapshot.running;
        self.listen_addr = snapshot.listen_addr;
        self.bind_ip = snapshot.bind_ip;
        self.available_ips = snapshot.available_ips;
        self.host_key_fingerprint = snapshot.host_key_fingerprint;
        self.relay_url = snapshot.relay_url;
        self.relay_connected = snapshot.relay_connected;
        self.relay_error = snapshot.relay_error;
        self.error = snapshot.error;
        self.pairing_link = snapshot.pairing.as_ref().map(|offer| offer.link.clone());
        self.pairing_code = snapshot
            .pairing
            .as_ref()
            .map(|offer| offer.short_code.clone());
        self.pairing_expires_at_ms = snapshot.pairing.as_ref().map(|offer| offer.expires_at_ms);
        self.pending_pairings = snapshot
            .pending_pairings
            .into_iter()
            .map(|request| RemotePairingRequestUi {
                id: request.id,
                device_name: request.device_name,
                verification_code: request.verification_code,
            })
            .collect();
        self.devices = snapshot
            .devices
            .into_iter()
            .map(|device| RemoteDeviceUi {
                id: device.id,
                name: device.name,
                added_at_ms: device.added_at_ms,
                online: device.online,
                transport: device.transport,
                last_seen_ms: device.last_seen_ms,
            })
            .collect();
    }
}
