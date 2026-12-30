//! ArcPi 加密远程协议（ADR-019）。
//!
//! 负责桌面宿主（Windows）与 Android 伴生端之间的端到端加密直连通道：
//! - Noise `IK` / `IKpsk1` 握手（[`noise`]）
//! - 2 字节大端长度前缀分帧（[`frame`]）
//! - 配对载荷、短码与配对会话（[`pairing`]）
//! - `hello` / `welcome` 与宿主 RPC 帧（[`protocol`]）
//! - 直连 TCP 服务（[`server`]）
//!
//! 本 crate 只依赖 `arcpi-contract` 与基础库，不直接接触 SQLite、GPUI 或适配器进程。

pub mod client;
pub mod events;
pub mod frame;
pub mod noise;
pub mod pairing;
pub mod protocol;
pub mod relay;
pub mod server;
pub mod ws;

pub use client::{
    PairingOutcome, PeerConnectionState, PeerTarget, RemoteClientConfig, RemotePeerClient,
};
pub use events::{EventHub, EVENT_RING_CAPACITY};
pub use frame::{read_frame, write_frame, MAX_FRAME_LEN};
pub use noise::{
    build_paired_initiator, build_paired_responder, build_pairing_initiator,
    build_pairing_responder, handshake_hash, handshake_read, handshake_write, Channel,
    ChannelKeyPair,
};
pub use pairing::{
    decode_pairing_link, derive_verification_code, encode_pairing_link, generate_short_code,
    normalize_short_code, PairingClaimError, PairingOffer, PairingPayload, PairingRegistry,
};
pub use protocol::{
    negotiate_features, negotiate_version, ClientFrame, ClientInfo, Closing, EventFrame, Hello,
    HostInfo, PairingWelcome, RpcError, RpcRequest, RpcResponse, ServerFrame, Subscribe, Welcome,
    CONNECTION_IDLE_TIMEOUT_MS, KEEPALIVE_INTERVAL_MS, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
    SUPPORTED_FEATURES,
};
pub use relay::{
    check_relay_health, parse_relay_url, ParsedRelayUrl, RelayServer, RelayServerConfig,
    RelayStatus,
};
pub use server::{
    AcceptAllPairing, DeviceActivity, DeviceChangeHook, DeviceRegistry, HostHandler, PairedDevice,
    PairingPolicy, RejectAllPairing, RemoteServer, RemoteServerConfig, DEFAULT_MAX_CONNECTIONS,
};

use arcpi_contract::{AppError, AppErrorCode, AppResult};

/// Noise 通道格式绑定串，防止与其他协议或后续版本混淆。
pub const CHANNEL_PROLOGUE: &[u8] = b"arcpi-channel/1";

/// Noise 单条消息上限（规范上限 65535 字节）。
pub const MAX_NOISE_MESSAGE: usize = 65_535;

/// 设备会话断线后默认保留时长（前台）。
pub const RESUME_MS: i64 = 60_000;

/// 设备声明进入后台后会话保留时长。
pub const BACKGROUND_RESUME_MS: i64 = 5 * 60_000;

/// 后台设备请求的事件批处理节奏（毫秒）。
pub const BACKGROUND_PACE_MS: u64 = 1_000;

pub(crate) fn protocol_error(message: impl Into<String>) -> AppError {
    AppError::new(AppErrorCode::AdapterProtocolError, message)
}

pub(crate) fn fill_random(buffer: &mut [u8]) -> AppResult<()> {
    getrandom::fill(buffer).map_err(|err| protocol_error(format!("随机数生成失败：{err}")))
}
