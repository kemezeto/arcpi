//! ArcPi 宿主层（ADR-019 P1）：UI 无关的业务编排与远程 RPC 分发。
//!
//! 本 crate 依赖 `arcpi-core` 与 `arcpi-contract`，不依赖 GPUI、适配器或 SQLite 驱动；
//! 桌面 GPUI 界面与 Android 远程连接共用同一套编排逻辑。

pub mod bridge;
pub mod files;
pub mod remote_access;
pub mod remote_peers;
pub mod rpc;
pub mod runtime;
pub mod store;

pub use bridge::{
    HostEventSink, RemoteCommand, RemoteHostBridge, RemoteRequestQueue, RemoteRequestSender,
};
pub use files::{
    list_space_files, read_space_file, FileListResult, FileReadResult, RemoteFileEntry,
};
pub use remote_access::{
    RemoteAccessController, RemoteAccessSnapshot, RemoteDeviceView, RemotePairingOfferView,
    RemotePairingRequestView,
};
pub use remote_peers::{
    RemotePeerManager, RemotePeerMessageView, RemotePeerRecord, RemotePeerRpcOutcome,
    RemotePeerSessionView, RemotePeerSpaceView, RemotePeerStatus, RemotePeerView,
};
pub use rpc::{dispatch_rpc, HostContext};
pub use runtime::AgentRuntime;
pub use store::{
    agent_default_profile, ensure_space_and_profile, ensure_space_and_profile_for,
    ensure_space_and_profile_with, ClaudeLiveStore,
};
