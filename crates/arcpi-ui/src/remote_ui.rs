//! 远程访问设置页的 UI 状态（由 `ArcPiShell` 轮询远程控制器快照刷新）。

/// 设置页展示的远程访问状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RemoteAccessUiState {
    pub running: bool,
    pub listen_addr: Option<String>,
    pub error: Option<String>,
    pub pairing_link: Option<String>,
    pub pairing_code: Option<String>,
    pub pairing_expires_at_ms: Option<i64>,
    pub pending_pairings: Vec<RemotePairingRequestUi>,
    pub devices: Vec<RemoteDeviceUi>,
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
}

impl RemoteAccessUiState {
    /// 用控制器快照覆盖当前展示状态。
    pub fn apply_snapshot(&mut self, snapshot: arcpi_host::RemoteAccessSnapshot) {
        self.running = snapshot.running;
        self.listen_addr = snapshot.listen_addr;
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
            })
            .collect();
    }
}
