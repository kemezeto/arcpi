//! 桌面端多主机互连运行时（ADR-028 Phase 2）：
//! 持有本机静态 Noise 密钥对与已配对远端主机的后台 `RemotePeerClient` 会话，
//! 向 `arcpi-ui` 暴露 `arcpi_host::RemotePeerManager` 接口。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use arcpi_contract::{
    AgentEventEnvelope, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
};
use arcpi_host::{
    RemotePeerManager, RemotePeerMessageView, RemotePeerRecord, RemotePeerRpcOutcome,
    RemotePeerSessionView, RemotePeerSpaceView, RemotePeerStatus, RemotePeerView,
};
use arcpi_remote::{
    decode_pairing_link, ChannelKeyPair, PeerConnectionState, PeerTarget, RemoteClientConfig,
    RemotePeerClient,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};

/// 后台连接/RPC 超时时间。
const PEER_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const PEER_REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// 本地 WSL `arcpi-hostd` 专用回环端口（避免与 Windows 端 `4567` 及中继 `4568` 冲突）。
const WSL_HOSTD_PORT: u16 = 4569;

struct PeerEntry {
    record: RemotePeerRecord,
    status: RemotePeerStatus,
    connected_addr: Option<String>,
    last_error: Option<String>,
    spaces: Vec<RemotePeerSpaceView>,
    sessions: Vec<RemotePeerSessionView>,
    last_seen_seq: u64,
    /// 单调递增的连接代次：用于丢弃已断开/已删除主机的迟到后台连接结果。
    generation: u64,
    client: Option<Arc<RemotePeerClient>>,
}

impl PeerEntry {
    fn from_record(record: RemotePeerRecord) -> Self {
        Self {
            record,
            status: RemotePeerStatus::Offline,
            connected_addr: None,
            last_error: None,
            spaces: Vec::new(),
            sessions: Vec::new(),
            last_seen_seq: 0,
            generation: 0,
            client: None,
        }
    }

    fn view(&self) -> RemotePeerView {
        let mut status = self.status;
        let mut last_error = self.last_error.clone();
        if let Some(client) = self.client.as_ref() {
            if client.state() == PeerConnectionState::Closed {
                status = RemotePeerStatus::Offline;
                if last_error.is_none() {
                    last_error = client.last_error();
                }
            }
        }
        let running_sessions = self
            .sessions
            .iter()
            .filter(|s| s.status.eq_ignore_ascii_case("running"))
            .count();
        RemotePeerView {
            record: self.record.clone(),
            status,
            connected_addr: self.connected_addr.clone(),
            last_error,
            spaces: self.spaces.clone(),
            sessions: self.sessions.clone(),
            running_sessions,
        }
    }
}

#[derive(Default)]
struct PeerManagerState {
    order: Vec<String>,
    entries: HashMap<String, PeerEntry>,
    dirty: bool,
}

impl PeerManagerState {
    fn upsert_record(&mut self, record: RemotePeerRecord) -> &mut PeerEntry {
        let id = record.host_id.clone();
        if !self.entries.contains_key(&id) {
            self.order.push(id.clone());
            self.entries
                .insert(id.clone(), PeerEntry::from_record(record));
        } else if let Some(entry) = self.entries.get_mut(&id) {
            entry.record = record;
        }
        self.entries.get_mut(&id).expect("inserted peer entry")
    }

    fn records(&self) -> Vec<RemotePeerRecord> {
        self.order
            .iter()
            .filter_map(|id| self.entries.get(id).map(|entry| entry.record.clone()))
            .collect()
    }
}

/// 桌面端多主机互连运行时实现。
pub struct RemotePeerRuntime {
    device_keys: ChannelKeyPair,
    device_name: String,
    state: Arc<Mutex<PeerManagerState>>,
    outcomes: Arc<Mutex<Vec<RemotePeerRpcOutcome>>>,
}

impl RemotePeerRuntime {
    pub fn new(device_keys: ChannelKeyPair) -> Self {
        let device_name = std::env::var("COMPUTERNAME")
            .ok()
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "ArcPi Desktop".to_owned());
        Self {
            device_keys,
            device_name,
            state: Arc::new(Mutex::new(PeerManagerState::default())),
            outcomes: Arc::new(Mutex::new(Vec::new())),
        }
    }

    fn client_config(&self) -> RemoteClientConfig {
        let mut cfg = RemoteClientConfig::new(self.device_keys.clone(), self.device_name.clone());
        cfg.connect_timeout = PEER_CONNECT_TIMEOUT;
        cfg.request_timeout = PEER_REQUEST_TIMEOUT;
        cfg
    }

    fn connected_client(&self, host_id: &str) -> AppResult<Arc<RemotePeerClient>> {
        let state = self
            .state
            .lock()
            .map_err(|_| peer_error("远程主机状态锁损坏"))?;
        let Some(entry) = state.entries.get(host_id) else {
            return Err(peer_error("未找到指定远程主机"));
        };
        entry
            .client
            .as_ref()
            .filter(|c| c.state() == PeerConnectionState::Connected)
            .cloned()
            .ok_or_else(|| peer_error("远程主机未连接"))
    }
}

impl RemotePeerManager for RemotePeerRuntime {
    fn restore_peers(&mut self, peers: Vec<RemotePeerRecord>) {
        let ids: Vec<String> = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let mut ids = Vec::new();
            for record in peers {
                let id = record.host_id.trim().to_owned();
                if id.is_empty() || id == URL_SAFE_NO_PAD.encode(self.device_keys.public_key()) {
                    continue;
                }
                if !state.entries.contains_key(&id) {
                    state.order.push(id.clone());
                    state
                        .entries
                        .insert(id.clone(), PeerEntry::from_record(record));
                    ids.push(id);
                }
            }
            ids
        };
        for host_id in ids {
            let _ = self.connect_peer(&host_id);
        }
    }

    fn pair_with_link(&mut self, link: &str) -> AppResult<()> {
        let payload = decode_pairing_link(link)?;
        payload.validate()?;
        let host_pk = payload.host_public_key_bytes()?;
        if host_pk == self.device_keys.public_key() {
            return Err(peer_error("拒绝连接到本机自身（检测到主机公钥环路）"));
        }
        let host_id = URL_SAFE_NO_PAD.encode(host_pk);
        let placeholder = RemotePeerRecord {
            host_id: host_id.clone(),
            name: payload.host_name.clone(),
            os: String::new(),
            arch: String::new(),
            public_key: host_id.clone(),
            addresses: payload.addresses.clone(),
            relay_url: payload.relay.clone(),
        };
        let expected_gen = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| peer_error("远程主机状态锁损坏"))?;
            let entry = state.upsert_record(placeholder);
            entry.generation = entry.generation.wrapping_add(1);
            entry.status = RemotePeerStatus::Connecting;
            entry.last_error = None;
            if let Some(old) = entry.client.take() {
                close_client_async(old);
            }
            entry.generation
        };

        let cfg = self.client_config();
        let state_ref = Arc::clone(&self.state);
        thread::Builder::new()
            .name("arcpi-peer-pair".to_owned())
            .spawn(move || run_pair_and_store(state_ref, host_id, expected_gen, payload, cfg))
            .map_err(|err| peer_error(format!("启动配对线程失败：{err}")))?;
        Ok(())
    }

    fn connect_local_wsl_hostd(
        &mut self,
        distro: Option<String>,
        spaces: Vec<String>,
    ) -> AppResult<()> {
        let display_name = match distro.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(d) => format!("WSL · {d}"),
            None => "WSL · 默认".to_owned(),
        };
        let placeholder_id = format!(
            "wsl-hostd-pending:{}",
            distro.as_deref().unwrap_or("default")
        );
        {
            let mut state = self
                .state
                .lock()
                .map_err(|_| peer_error("远程主机状态锁损坏"))?;
            let entry = state.upsert_record(RemotePeerRecord {
                host_id: placeholder_id.clone(),
                name: display_name.clone(),
                os: "linux".to_owned(),
                arch: String::new(),
                public_key: String::new(),
                addresses: vec![format!("127.0.0.1:{WSL_HOSTD_PORT}")],
                relay_url: None,
            });
            entry.status = RemotePeerStatus::Connecting;
            entry.last_error = None;
        }
        let cfg = self.client_config();
        let state_ref = Arc::clone(&self.state);
        thread::Builder::new()
            .name("arcpi-wsl-hostd-boot".to_owned())
            .spawn(move || {
                match bootstrap_local_wsl_hostd(distro.as_deref(), &display_name, &spaces) {
                    Ok(link) => match decode_pairing_link(&link) {
                        Ok(payload) => {
                            let host_id = match payload.host_public_key_bytes() {
                                Ok(pk) => URL_SAFE_NO_PAD.encode(pk),
                                Err(err) => {
                                    set_peer_error(&state_ref, &placeholder_id, err.message);
                                    return;
                                }
                            };
                            if let Ok(mut state) = state_ref.lock() {
                                state.entries.remove(&placeholder_id);
                                state.order.retain(|id| id != &placeholder_id);
                            }
                            run_pair_and_store(state_ref, host_id, 0, payload, cfg);
                        }
                        Err(err) => set_peer_error(&state_ref, &placeholder_id, err.message),
                    },
                    Err(err) => set_peer_error(&state_ref, &placeholder_id, err.message),
                }
            })
            .map_err(|err| peer_error(format!("启动 WSL 宿主引导线程失败：{err}")))?;
        Ok(())
    }

    fn connect_peer(&mut self, host_id: &str) -> AppResult<()> {
        if let Some(rest) = host_id.strip_prefix("wsl-hostd-pending:") {
            let distro = (rest != "default" && !rest.is_empty()).then(|| rest.to_owned());
            return self.connect_local_wsl_hostd(distro, Vec::new());
        }
        let (record, since_seq, expected_gen) = {
            let mut state = self
                .state
                .lock()
                .map_err(|_| peer_error("远程主机状态锁损坏"))?;
            let Some(entry) = state.entries.get_mut(host_id) else {
                return Err(peer_error("未找到指定远程主机"));
            };
            if entry.status == RemotePeerStatus::Connecting {
                return Ok(());
            }
            if let Some(old) = entry.client.take() {
                entry.last_seen_seq = entry.last_seen_seq.max(old.last_seen_seq());
                close_client_async(old);
            }
            entry.generation = entry.generation.wrapping_add(1);
            entry.status = RemotePeerStatus::Connecting;
            entry.last_error = None;
            (entry.record.clone(), entry.last_seen_seq, entry.generation)
        };

        let pk_vec = URL_SAFE_NO_PAD
            .decode(record.public_key.trim())
            .map_err(|err| peer_error(format!("远端主机公钥非法：{err}")))?;
        if pk_vec.len() != 32 {
            return Err(peer_error("远端主机公钥长度必须为 32 字节"));
        }
        let mut host_pk = [0u8; 32];
        host_pk.copy_from_slice(&pk_vec);
        let target = PeerTarget {
            host_public_key: host_pk,
            addresses: record.addresses.clone(),
        };
        let host_id = record.host_id.clone();
        let cfg = self.client_config();
        let state_ref = Arc::clone(&self.state);
        thread::Builder::new()
            .name("arcpi-peer-connect".to_owned())
            .spawn(move || {
                let first_attempt = RemotePeerClient::connect_paired(&target, cfg.clone());
                let outcome = match first_attempt {
                    Ok(ok) => Ok(ok),
                    Err(first_err) if is_local_wsl_record(&record) => {
                        match wake_local_wsl_hostd(&record) {
                            Ok(()) => RemotePeerClient::connect_paired(&target, cfg),
                            Err(_) => Err(first_err),
                        }
                    }
                    Err(err) => Err(err),
                };
                match outcome {
                    Ok((client, welcome, connected_addr)) => {
                        let client = Arc::new(client);
                        let mut updated_record = record;
                        if !welcome.host.name.trim().is_empty() {
                            updated_record.name = welcome.host.name;
                        }
                        updated_record.addresses = merge_addresses(
                            &connected_addr,
                            &welcome.direct_addresses,
                            &updated_record.addresses,
                        );
                        if let Ok(info) = client.host_info() {
                            apply_host_info(&mut updated_record, &info);
                        }
                        let (spaces, sessions) = fetch_remote_summary(&client);
                        let resume = (since_seq > 0).then_some(since_seq);
                        let _ = client.subscribe(resume, None);
                        let mut stale_client = None;
                        if let Ok(mut state) = state_ref.lock() {
                            match state.entries.get_mut(&host_id) {
                                Some(existing) if existing.generation == expected_gen => {
                                    let dirty = existing.record != updated_record;
                                    existing.record = updated_record;
                                    existing.status = RemotePeerStatus::Online;
                                    existing.connected_addr = Some(connected_addr);
                                    existing.last_error = None;
                                    existing.spaces = spaces;
                                    existing.sessions = sessions;
                                    existing.client = Some(client);
                                    if dirty {
                                        state.dirty = true;
                                    }
                                }
                                _ => {
                                    stale_client = Some(client);
                                }
                            }
                        }
                        if let Some(c) = stale_client {
                            c.close();
                        }
                    }
                    Err(err) => {
                        if let Ok(mut state) = state_ref.lock() {
                            if let Some(entry) = state.entries.get_mut(&host_id) {
                                if entry.generation == expected_gen {
                                    entry.status = RemotePeerStatus::Offline;
                                    entry.last_error = Some(err.message);
                                }
                            }
                        }
                    }
                }
            })
            .map_err(|err| peer_error(format!("启动连接线程失败：{err}")))?;
        Ok(())
    }

    fn disconnect_peer(&mut self, host_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(entry) = state.entries.get_mut(host_id) {
                entry.generation = entry.generation.wrapping_add(1);
                if let Some(client) = entry.client.take() {
                    entry.last_seen_seq = entry.last_seen_seq.max(client.last_seen_seq());
                    close_client_async(client);
                }
                entry.status = RemotePeerStatus::Offline;
                entry.connected_addr = None;
            }
        }
    }

    fn remove_peer(&mut self, host_id: &str) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(mut entry) = state.entries.remove(host_id) {
                if let Some(client) = entry.client.take() {
                    close_client_async(client);
                }
                state.order.retain(|id| id != host_id);
                state.dirty = true;
            }
        }
    }

    fn refresh_peer(&mut self, host_id: &str) -> AppResult<()> {
        let client = {
            let state = self
                .state
                .lock()
                .map_err(|_| peer_error("远程主机状态锁损坏"))?;
            let Some(entry) = state.entries.get(host_id) else {
                return Err(peer_error("未找到指定远程主机"));
            };
            entry
                .client
                .as_ref()
                .filter(|c| c.state() == PeerConnectionState::Connected)
                .cloned()
        };
        let Some(client) = client else {
            return self.connect_peer(host_id);
        };
        let host_id = host_id.to_owned();
        let state_ref = Arc::clone(&self.state);
        thread::Builder::new()
            .name("arcpi-peer-refresh".to_owned())
            .spawn(move || {
                let (spaces, sessions) = fetch_remote_summary(&client);
                if let Ok(mut state) = state_ref.lock() {
                    if let Some(entry) = state.entries.get_mut(&host_id) {
                        if client.state() == PeerConnectionState::Connected {
                            entry.spaces = spaces;
                            entry.sessions = sessions;
                        }
                    }
                }
            })
            .map_err(|err| peer_error(format!("启动刷新线程失败：{err}")))?;
        Ok(())
    }

    fn snapshot(&self) -> Vec<RemotePeerView> {
        let Ok(state) = self.state.lock() else {
            return Vec::new();
        };
        state
            .order
            .iter()
            .filter_map(|id| state.entries.get(id).map(PeerEntry::view))
            .collect()
    }

    fn take_dirty_peers(&mut self) -> Option<Vec<RemotePeerRecord>> {
        let Ok(mut state) = self.state.lock() else {
            return None;
        };
        if !state.dirty {
            return None;
        }
        state.dirty = false;
        Some(state.records())
    }

    fn drain_peer_events(&mut self) -> Vec<(String, AgentEventEnvelope)> {
        let Ok(mut state) = self.state.lock() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for entry in state.entries.values_mut() {
            if let Some(client) = entry.client.as_ref() {
                for ev in client.drain_events() {
                    entry.last_seen_seq = entry.last_seen_seq.max(ev.seq);
                    out.push((entry.record.host_id.clone(), ev.envelope));
                }
            }
        }
        out
    }

    fn fetch_session_messages(
        &self,
        host_id: &str,
        session_id: &str,
        limit: usize,
    ) -> AppResult<Vec<RemotePeerMessageView>> {
        let client = self.connected_client(host_id)?;
        let val = client.request(
            "sessions.messages",
            json!({ "session_id": session_id, "limit": limit.clamp(1, 200) }),
        )?;
        Ok(parse_messages(&val).unwrap_or_default())
    }

    fn send_session_message(&self, host_id: &str, session_id: &str, text: &str) -> AppResult<()> {
        let client = self.connected_client(host_id)?;
        let _ = client.request(
            "sessions.send",
            json!({ "session_id": session_id, "text": text }),
        )?;
        Ok(())
    }

    fn interrupt_session(&self, host_id: &str, session_id: &str) -> AppResult<()> {
        let client = self.connected_client(host_id)?;
        let _ = client.request("sessions.interrupt", json!({ "session_id": session_id }))?;
        Ok(())
    }

    fn resolve_approval(
        &self,
        host_id: &str,
        session_id: &str,
        external_request_id: &str,
        decision: ApprovalDecision,
        feedback: Option<String>,
    ) -> AppResult<()> {
        let client = self.connected_client(host_id)?;
        if decision == ApprovalDecision::Cancelled {
            return Err(peer_error("远程端不能写入取消决议"));
        }
        let _ = client.request(
            "approvals.resolve",
            json!({
                "session_id": session_id,
                "external_request_id": external_request_id,
                "decision": decision.as_str(),
                "feedback": feedback,
            }),
        )?;
        Ok(())
    }

    fn create_session(
        &self,
        host_id: &str,
        cwd: &str,
        project_name: &str,
        kind: AgentKind,
        title: &str,
    ) -> AppResult<RemotePeerSessionView> {
        let client = self.connected_client(host_id)?;
        let val = client.request(
            "sessions.create",
            json!({
                "cwd": cwd,
                "kind": kind.as_str(),
                "project_name": project_name,
                "title": title,
            }),
        )?;
        let view = parse_single_session(&val)
            .ok_or_else(|| peer_error("远端 sessions.create 响应格式异常"))?;
        if let Ok(mut state) = self.state.lock() {
            if let Some(entry) = state.entries.get_mut(host_id) {
                if !entry.sessions.iter().any(|s| s.id == view.id) {
                    entry.sessions.insert(0, view.clone());
                }
            }
        }
        Ok(view)
    }

    fn fetch_session_messages_async(&self, host_id: &str, session_id: &str, limit: usize) {
        let client = self.connected_client(host_id);
        let host_id = host_id.to_owned();
        let session_id = session_id.to_owned();
        let outcomes = Arc::clone(&self.outcomes);
        let _ = thread::Builder::new()
            .name("arcpi-peer-msgs".to_owned())
            .spawn(move || {
                let result = client.and_then(|c| {
                    let val = c.request(
                        "sessions.messages",
                        json!({ "session_id": session_id, "limit": limit.clamp(1, 200) }),
                    )?;
                    Ok(parse_messages(&val).unwrap_or_default())
                });
                push_outcome(
                    &outcomes,
                    RemotePeerRpcOutcome::MessagesLoaded {
                        host_id,
                        session_id,
                        result,
                    },
                );
            });
    }

    fn send_session_message_async(&self, host_id: &str, session_id: &str, text: &str) {
        let client = self.connected_client(host_id);
        let host_id = host_id.to_owned();
        let session_id = session_id.to_owned();
        let text = text.to_owned();
        let outcomes = Arc::clone(&self.outcomes);
        let _ = thread::Builder::new()
            .name("arcpi-peer-send".to_owned())
            .spawn(move || {
                let result = client.and_then(|c| {
                    let _ = c.request(
                        "sessions.send",
                        json!({ "session_id": session_id, "text": text }),
                    )?;
                    Ok(())
                });
                push_outcome(
                    &outcomes,
                    RemotePeerRpcOutcome::MessageSent {
                        host_id,
                        session_id,
                        result,
                    },
                );
            });
    }

    fn interrupt_session_async(&self, host_id: &str, session_id: &str) {
        let client = self.connected_client(host_id);
        let host_id = host_id.to_owned();
        let session_id = session_id.to_owned();
        let outcomes = Arc::clone(&self.outcomes);
        let _ = thread::Builder::new()
            .name("arcpi-peer-int".to_owned())
            .spawn(move || {
                let result = client.and_then(|c| {
                    let _ = c.request("sessions.interrupt", json!({ "session_id": session_id }))?;
                    Ok(())
                });
                if let Err(err) = result {
                    push_outcome(
                        &outcomes,
                        RemotePeerRpcOutcome::ActionFailed {
                            host_id,
                            session_id,
                            message: format!("中断远程会话失败：{}", err.message),
                        },
                    );
                }
            });
    }

    fn resolve_approval_async(
        &self,
        host_id: &str,
        session_id: &str,
        external_request_id: &str,
        decision: ApprovalDecision,
        feedback: Option<String>,
    ) {
        let client = self.connected_client(host_id);
        let host_id = host_id.to_owned();
        let session_id = session_id.to_owned();
        let req_id = external_request_id.to_owned();
        let outcomes = Arc::clone(&self.outcomes);
        let _ = thread::Builder::new()
            .name("arcpi-peer-appr".to_owned())
            .spawn(move || {
                let result = if decision == ApprovalDecision::Cancelled {
                    Err(peer_error("远程端不能写入取消决议"))
                } else {
                    client.and_then(|c| {
                        let _ = c.request(
                            "approvals.resolve",
                            json!({
                                "session_id": session_id,
                                "external_request_id": req_id,
                                "decision": decision.as_str(),
                                "feedback": feedback,
                            }),
                        )?;
                        Ok(())
                    })
                };
                if let Err(err) = result {
                    push_outcome(
                        &outcomes,
                        RemotePeerRpcOutcome::ActionFailed {
                            host_id,
                            session_id,
                            message: format!("回传远程审批失败：{}", err.message),
                        },
                    );
                }
            });
    }

    fn create_session_async(
        &self,
        host_id: &str,
        space_id: &str,
        cwd: &str,
        project_name: &str,
        kind: AgentKind,
        title: &str,
    ) {
        let client = self.connected_client(host_id);
        let host_id = host_id.to_owned();
        let space_id = space_id.to_owned();
        let cwd = cwd.to_owned();
        let project_name = project_name.to_owned();
        let title = title.to_owned();
        let state_ref = Arc::clone(&self.state);
        let outcomes = Arc::clone(&self.outcomes);
        let _ = thread::Builder::new()
            .name("arcpi-peer-create".to_owned())
            .spawn(move || {
                let result = client.and_then(|c| {
                    let val = c.request(
                        "sessions.create",
                        json!({
                            "cwd": cwd,
                            "kind": kind.as_str(),
                            "project_name": project_name,
                            "title": title,
                        }),
                    )?;
                    let view = parse_single_session(&val)
                        .ok_or_else(|| peer_error("远端 sessions.create 响应格式异常"))?;
                    if let Ok(mut state) = state_ref.lock() {
                        if let Some(entry) = state.entries.get_mut(&host_id) {
                            if !entry.sessions.iter().any(|s| s.id == view.id) {
                                entry.sessions.insert(0, view.clone());
                            }
                        }
                    }
                    Ok(view)
                });
                push_outcome(
                    &outcomes,
                    RemotePeerRpcOutcome::SessionCreated {
                        host_id,
                        space_id,
                        space_name: project_name,
                        result,
                    },
                );
            });
    }

    fn drain_rpc_outcomes(&mut self) -> Vec<RemotePeerRpcOutcome> {
        match self.outcomes.lock() {
            Ok(mut q) => std::mem::take(&mut *q),
            Err(_) => Vec::new(),
        }
    }
}

impl Drop for RemotePeerRuntime {
    fn drop(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            for entry in state.entries.values_mut() {
                if let Some(client) = entry.client.take() {
                    client.close();
                }
            }
        }
    }
}

fn peer_error(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorCode::AdapterProtocolError, message)
}

fn push_outcome(outcomes: &Arc<Mutex<Vec<RemotePeerRpcOutcome>>>, outcome: RemotePeerRpcOutcome) {
    if let Ok(mut q) = outcomes.lock() {
        q.push(outcome);
    }
}

fn is_local_wsl_record(record: &RemotePeerRecord) -> bool {
    let target_addr = format!("127.0.0.1:{WSL_HOSTD_PORT}");
    record.os.eq_ignore_ascii_case("linux") && record.addresses.iter().any(|a| a == &target_addr)
}

fn wake_local_wsl_hostd(record: &RemotePeerRecord) -> AppResult<()> {
    let distro = record
        .name
        .strip_prefix("WSL · ")
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "默认");
    let check = wsl_bash_output(distro, "test -x \"$HOME/.local/bin/arcpi-hostd\"")?;
    if !check.status.success() {
        return Err(peer_error("WSL 内未找到 ~/.local/bin/arcpi-hostd"));
    }
    let name_arg = shell_single_quote(&record.name);
    let script = format!(
        "mkdir -p \"$HOME/.arcpi-hostd\"; \
         setsid -f \"$HOME/.local/bin/arcpi-hostd\" \
           --bind 127.0.0.1:{WSL_HOSTD_PORT} \
           --name {name_arg} \
           --auto-approve-pairing \
           --pairing-file \"$HOME/.arcpi-hostd/pairing.txt\" \
           >/tmp/arcpi-hostd.log 2>&1 < /dev/null"
    );
    let launched = wsl_bash_output(distro, &script)?;
    if !launched.status.success() {
        return Err(peer_error("自动拉起 WSL arcpi-hostd 失败"));
    }
    let addr: std::net::SocketAddr = format!("127.0.0.1:{WSL_HOSTD_PORT}")
        .parse()
        .expect("valid loopback addr");
    for _ in 0..15 {
        if std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(180));
    }
    Err(peer_error("等待 WSL arcpi-hostd 端口就绪超时"))
}

fn set_peer_error(state_ref: &Arc<Mutex<PeerManagerState>>, host_id: &str, message: String) {
    if let Ok(mut state) = state_ref.lock() {
        if let Some(entry) = state.entries.get_mut(host_id) {
            entry.status = RemotePeerStatus::Offline;
            entry.last_error = Some(message);
        }
    }
}

fn close_client_async(client: Arc<RemotePeerClient>) {
    let _ = thread::Builder::new()
        .name("arcpi-peer-close".to_owned())
        .spawn(move || {
            client.close();
            drop(client);
        });
}

fn run_pair_and_store(
    state_ref: Arc<Mutex<PeerManagerState>>,
    host_id: String,
    expected_gen: u64,
    payload: arcpi_remote::PairingPayload,
    cfg: RemoteClientConfig,
) {
    match RemotePeerClient::pair_with_payload(&payload, cfg) {
        Ok(outcome) => {
            let client = Arc::new(outcome.client);
            let mut record = RemotePeerRecord {
                host_id: outcome.host_id.clone(),
                name: outcome.welcome.host.name.clone(),
                os: String::new(),
                arch: String::new(),
                public_key: outcome.host_id.clone(),
                addresses: merge_addresses(
                    &outcome.connected_addr,
                    &outcome.welcome.direct_addresses,
                    &payload.addresses,
                ),
                relay_url: payload.relay.clone(),
            };
            if let Ok(info) = client.host_info() {
                apply_host_info(&mut record, &info);
            }
            let (spaces, sessions) = fetch_remote_summary(&client);
            let _ = client.subscribe(None, None);
            let mut rejected = None;
            if let Ok(mut state) = state_ref.lock() {
                let matches = expected_gen == 0
                    || state
                        .entries
                        .get(&host_id)
                        .is_some_and(|e| e.generation == expected_gen);
                if matches {
                    let entry = state.upsert_record(record);
                    entry.status = RemotePeerStatus::Online;
                    entry.connected_addr = Some(outcome.connected_addr);
                    entry.last_error = None;
                    entry.spaces = spaces;
                    entry.sessions = sessions;
                    entry.client = Some(client);
                    state.dirty = true;
                } else {
                    rejected = Some(client);
                }
            }
            if let Some(c) = rejected {
                c.close();
            }
        }
        Err(err) => {
            if let Ok(mut state) = state_ref.lock() {
                if expected_gen == 0 {
                    if let Some(entry) = state.entries.get_mut(&host_id) {
                        entry.status = RemotePeerStatus::Offline;
                        entry.last_error = Some(err.message);
                    }
                } else if let Some(entry) = state.entries.get_mut(&host_id) {
                    if entry.generation == expected_gen {
                        entry.status = RemotePeerStatus::Offline;
                        entry.last_error = Some(err.message);
                    }
                }
            }
        }
    }
}

fn shell_single_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\\''"))
}

fn wsl_bash_output(distro: Option<&str>, script: &str) -> AppResult<std::process::Output> {
    let mut cmd = std::process::Command::new("wsl.exe");
    if let Some(d) = distro.map(str::trim).filter(|s| !s.is_empty()) {
        cmd.arg("-d").arg(d);
    }
    cmd.args(["--", "bash", "-lc", script]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output()
        .map_err(|err| peer_error(format!("执行 wsl.exe 失败：{err}")))
}

fn bootstrap_local_wsl_hostd(
    distro: Option<&str>,
    display_name: &str,
    spaces: &[String],
) -> AppResult<String> {
    let check = wsl_bash_output(distro, "test -x \"$HOME/.local/bin/arcpi-hostd\"")?;
    if !check.status.success() {
        return Err(peer_error(
            "WSL 内未找到 ~/.local/bin/arcpi-hostd，请先在 WSL 编译安装",
        ));
    }
    let mut space_args = String::new();
    for sp in spaces {
        let trimmed = sp.trim();
        if !trimmed.is_empty() {
            space_args.push_str(" --space ");
            space_args.push_str(&shell_single_quote(trimmed));
        }
    }
    let name_arg = shell_single_quote(display_name);
    let launch_script = format!(
        "mkdir -p \"$HOME/.arcpi-hostd\"; \
         rm -f \"$HOME/.arcpi-hostd/pairing.txt\" /tmp/arcpi-hostd.log; \
         pkill -x arcpi-hostd >/dev/null 2>&1 || true; \
         sleep 0.1; \
         setsid -f \"$HOME/.local/bin/arcpi-hostd\" \
           --bind 127.0.0.1:{WSL_HOSTD_PORT} \
           --name {name_arg} \
           --auto-approve-pairing \
           --pairing-file \"$HOME/.arcpi-hostd/pairing.txt\"{space_args} \
           >/tmp/arcpi-hostd.log 2>&1 < /dev/null"
    );
    let launched = wsl_bash_output(distro, &launch_script)?;
    if !launched.status.success() {
        let stderr = String::from_utf8_lossy(&launched.stderr);
        let stdout = String::from_utf8_lossy(&launched.stdout);
        let detail = if !stderr.trim().is_empty() {
            stderr.trim().to_owned()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_owned()
        } else {
            format!("exit code {:?}", launched.status.code())
        };
        return Err(peer_error(format!("拉起 WSL arcpi-hostd 失败：{detail}")));
    }
    for _ in 0..25 {
        thread::sleep(Duration::from_millis(200));
        if let Ok(read) =
            wsl_bash_output(distro, "cat \"$HOME/.arcpi-hostd/pairing.txt\" 2>/dev/null")
        {
            let link = String::from_utf8_lossy(&read.stdout).trim().to_owned();
            if link.starts_with("arcpi://pair#") {
                return Ok(link);
            }
        }
    }
    let tail = wsl_bash_output(distro, "tail -n 3 /tmp/arcpi-hostd.log 2>/dev/null")
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default();
    if tail.is_empty() {
        Err(peer_error(
            "等待 WSL arcpi-hostd 生成配对链接超时（请检查 /tmp/arcpi-hostd.log）",
        ))
    } else {
        Err(peer_error(format!(
            "等待 WSL arcpi-hostd 生成配对链接超时：{tail}"
        )))
    }
}

fn apply_host_info(record: &mut RemotePeerRecord, info: &Value) {
    if let Some(name) = info.get("name").and_then(Value::as_str).map(str::trim) {
        if !name.is_empty() {
            record.name = name.to_owned();
        }
    }
    if let Some(os) = info.get("os").and_then(Value::as_str).map(str::trim) {
        if !os.is_empty() {
            record.os = os.to_owned();
        }
    }
    if let Some(arch) = info.get("arch").and_then(Value::as_str).map(str::trim) {
        if !arch.is_empty() {
            record.arch = arch.to_owned();
        }
    }
}

fn merge_addresses(connected: &str, advertised: &[String], existing: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in std::iter::once(connected)
        .chain(advertised.iter().map(String::as_str))
        .chain(existing.iter().map(String::as_str))
    {
        let addr = raw.trim();
        if addr.is_empty() || addr.starts_with("0.0.0.0:") || addr.starts_with("[::]:") {
            continue;
        }
        if !out.iter().any(|item| item == addr) {
            out.push(addr.to_owned());
        }
    }
    out
}

fn fetch_remote_summary(
    client: &RemotePeerClient,
) -> (Vec<RemotePeerSpaceView>, Vec<RemotePeerSessionView>) {
    let spaces = client
        .request("spaces.list", json!({ "limit": 200 }))
        .ok()
        .and_then(|val| parse_spaces(&val))
        .unwrap_or_default();
    let sessions = client
        .request("sessions.list", json!({ "archived": false, "limit": 500 }))
        .ok()
        .and_then(|val| parse_sessions(&val))
        .unwrap_or_default();
    (spaces, sessions)
}

fn parse_spaces(value: &Value) -> Option<Vec<RemotePeerSpaceView>> {
    let arr = value.get("spaces")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|item| {
                Some(RemotePeerSpaceView {
                    id: item.get("id")?.as_str()?.to_owned(),
                    name: item.get("name")?.as_str()?.to_owned(),
                    root_path: item
                        .get("root_dir")
                        .or_else(|| item.get("root_path"))
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                })
            })
            .collect(),
    )
}

fn parse_single_session(item: &Value) -> Option<RemotePeerSessionView> {
    Some(RemotePeerSessionView {
        id: item.get("id")?.as_str()?.to_owned(),
        space_id: item.get("space_id")?.as_str()?.to_owned(),
        title: item.get("title")?.as_str()?.to_owned(),
        agent_kind: item
            .get("agent_kind")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        status: item
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("idle")
            .to_owned(),
        updated_at_ms: item.get("updated_at").and_then(Value::as_i64).unwrap_or(0),
    })
}

fn parse_sessions(value: &Value) -> Option<Vec<RemotePeerSessionView>> {
    let arr = value.get("sessions")?.as_array()?;
    Some(arr.iter().filter_map(parse_single_session).collect())
}

fn parse_messages(value: &Value) -> Option<Vec<RemotePeerMessageView>> {
    let arr = value.get("messages")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|item| {
                Some(RemotePeerMessageView {
                    id: item.get("id")?.as_str()?.to_owned(),
                    role: item.get("role")?.as_str()?.to_owned(),
                    content: item
                        .get("content")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    thinking: item
                        .get("thinking")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    created_at_ms: item.get("created_at").and_then(Value::as_i64).unwrap_or(0),
                })
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_remote::{
        encode_pairing_link, AcceptAllPairing, DeviceRegistry, EventHub, HostHandler,
        PairingPayload, PairingRegistry, RemoteServer, RemoteServerConfig, DEFAULT_MAX_CONNECTIONS,
    };

    struct StubHandler;

    impl HostHandler for StubHandler {
        fn handle_request(&self, method: &str, _params: Value) -> AppResult<Value> {
            match method {
                "spaces.list" => Ok(json!({
                    "spaces": [
                        { "id": "sp-1", "name": "demo", "root_dir": "/Users/dev/demo" }
                    ]
                })),
                "sessions.list" => Ok(json!({
                    "sessions": [
                        {
                            "id": "sess-1",
                            "space_id": "sp-1",
                            "title": "重构模块",
                            "agent_kind": "claude",
                            "status": "running",
                            "updated_at": 100
                        },
                        {
                            "id": "sess-2",
                            "space_id": "sp-1",
                            "title": "代码审查",
                            "agent_kind": "codex",
                            "status": "idle",
                            "updated_at": 90
                        }
                    ]
                })),
                "sessions.messages" => Ok(json!({
                    "messages": [
                        {
                            "id": "m-1",
                            "role": "user",
                            "content": "你好",
                            "thinking": "",
                            "created_at": 10
                        },
                        {
                            "id": "m-2",
                            "role": "assistant",
                            "content": "你好！有什么可以帮你？",
                            "thinking": "",
                            "created_at": 20
                        }
                    ]
                })),
                "sessions.send" => Ok(json!({ "accepted": true })),
                "sessions.interrupt" => Ok(json!({ "was_running": true, "forwarded": true })),
                "approvals.resolve" => Ok(json!({ "changed": true, "forwarded": true })),
                "sessions.create" => Ok(json!({
                    "id": "sess-new",
                    "space_id": "sp-1",
                    "title": "新会话",
                    "agent_kind": "claude",
                    "status": "idle",
                    "updated_at": 120
                })),
                _ => Ok(json!({})),
            }
        }
    }

    fn wait_until_online(manager: &RemotePeerRuntime, host_id: &str) -> RemotePeerView {
        for _ in 0..80 {
            if let Some(view) = manager
                .snapshot()
                .into_iter()
                .find(|v| v.record.host_id == host_id && v.status == RemotePeerStatus::Online)
            {
                return view;
            }
            thread::sleep(Duration::from_millis(25));
        }
        panic!("peer did not reach Online state: {:?}", manager.snapshot());
    }

    #[test]
    fn ac_remote_peer_runtime_pairs_lists_and_reconnects() {
        let host_keys = ChannelKeyPair::generate().expect("host keys");
        let mut pairing = PairingRegistry::new();
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        let offer = pairing.issue(now_ms).expect("issue");
        let server = RemoteServer::start(RemoteServerConfig {
            bind_addr: "127.0.0.1:0".parse().expect("bind"),
            host_keys: host_keys.clone(),
            host_name: "MacBook-Pro".to_owned(),
            host_version: "0.1.0".to_owned(),
            direct_addresses: Vec::new(),
            devices: DeviceRegistry::new(),
            pairing,
            pairing_policy: Arc::new(AcceptAllPairing),
            host_handler: Arc::new(StubHandler),
            event_hub: Arc::new(EventHub::new()),
            device_change_hook: None,
            max_connections: DEFAULT_MAX_CONNECTIONS,
            handshake_timeout: Duration::from_secs(5),
            relay_url: None,
            relay_access_key: None,
        })
        .expect("start server");

        let payload = PairingPayload::new(
            host_keys.public_key(),
            "MacBook-Pro",
            vec![server.local_addr().to_string()],
            &offer.secret,
            offer.expires_at_ms,
        )
        .expect("payload");
        let link = encode_pairing_link(&payload).expect("encode link");
        let host_id = URL_SAFE_NO_PAD.encode(host_keys.public_key());

        let local_keys = ChannelKeyPair::generate().expect("local keys");
        let mut runtime = RemotePeerRuntime::new(local_keys.clone());
        runtime.pair_with_link(&link).expect("pair start");
        let online = wait_until_online(&runtime, &host_id);
        assert_eq!(online.record.name, "MacBook-Pro");
        assert_eq!(online.record.os, std::env::consts::OS);
        assert_eq!(online.spaces.len(), 1);
        assert_eq!(online.sessions.len(), 2);
        assert_eq!(online.running_sessions, 1);

        let dirty = runtime.take_dirty_peers().expect("dirty peers");
        assert_eq!(dirty.len(), 1);
        assert!(runtime.take_dirty_peers().is_none());

        runtime.disconnect_peer(&host_id);
        assert_eq!(runtime.snapshot()[0].status, RemotePeerStatus::Offline);

        runtime.connect_peer(&host_id).expect("reconnect");
        let reconnected = wait_until_online(&runtime, &host_id);
        assert_eq!(reconnected.sessions.len(), 2);

        let msgs = runtime
            .fetch_session_messages(&host_id, "sess-1", 50)
            .expect("fetch messages");
        assert_eq!(msgs.len(), 2);
        assert_eq!(msgs[0].role, "user");
        assert_eq!(msgs[1].content, "你好！有什么可以帮你？");
        runtime
            .send_session_message(&host_id, "sess-1", "继续")
            .expect("send message");
        runtime
            .interrupt_session(&host_id, "sess-1")
            .expect("interrupt");
        runtime
            .resolve_approval(
                &host_id,
                "sess-1",
                "req-1",
                ApprovalDecision::AllowOnce,
                None,
            )
            .expect("resolve approval");
        let created = runtime
            .create_session(
                &host_id,
                "/Users/dev/demo",
                "demo",
                AgentKind::Codex,
                "新会话",
            )
            .expect("create session");
        assert_eq!(created.id, "sess-new");
        assert_eq!(runtime.snapshot()[0].sessions.len(), 3);

        runtime.fetch_session_messages_async(&host_id, "sess-1", 50);
        let mut got_msgs = false;
        for _ in 0..40 {
            for out in runtime.drain_rpc_outcomes() {
                if let RemotePeerRpcOutcome::MessagesLoaded { result, .. } = out {
                    assert_eq!(result.expect("async msgs").len(), 2);
                    got_msgs = true;
                }
            }
            if got_msgs {
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
        assert!(got_msgs);

        runtime.remove_peer(&host_id);
        assert!(runtime.snapshot().is_empty());
        assert!(runtime
            .take_dirty_peers()
            .expect("dirty after remove")
            .is_empty());

        drop(server);
    }
}
