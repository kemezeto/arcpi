//! 加密通道内的 JSON 协议帧、版本与能力协商。

use arcpi_contract::{AgentEventEnvelope, AppResult, SessionId};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocol_error;

/// 当前协议版本。
pub const PROTOCOL_VERSION: u16 = 1;

/// 仍可协商的最低协议版本。
pub const MIN_PROTOCOL_VERSION: u16 = 1;

/// 当前宿主声明的可选能力（与 `host.info` 的 `capabilities` 字段保持一致）。
pub const SUPPORTED_FEATURES: &[&str] = &["since_seq", "files_ro", "profiles_list"];

/// 建议客户端发送保活 `Ping` 的间隔（毫秒）。
pub const KEEPALIVE_INTERVAL_MS: u64 = 20_000;

/// 服务端空闲连接超时（毫秒）；客户端需在此之前发送 Ping 或任意帧。
pub const CONNECTION_IDLE_TIMEOUT_MS: u64 = 90_000;

/// 单个名称字段最大字符数。
pub const MAX_NAME_CHARS: usize = 64;

/// 单个能力标签最大字符数。
pub const MAX_FEATURE_CHARS: usize = 64;

/// `hello` 中允许声明的能力数量上限。
pub const MAX_FEATURES: usize = 32;

/// 客户端信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub platform: String,
}

/// 客户端在握手后发送的第一条消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol_min: u16,
    pub protocol_max: u16,
    pub client: ClientInfo,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub features: Vec<String>,
}

impl Hello {
    /// 校验字段长度与版本区间。
    pub fn validate(&self) -> AppResult<()> {
        if self.protocol_min == 0 || self.protocol_min > self.protocol_max {
            return Err(protocol_error("协议版本区间非法"));
        }
        if self.client.name.trim().is_empty() || self.client.name.chars().count() > MAX_NAME_CHARS {
            return Err(protocol_error("客户端名称长度非法"));
        }
        if self.client.version.chars().count() > MAX_NAME_CHARS {
            return Err(protocol_error("客户端版本长度非法"));
        }
        if self.client.platform.chars().count() > MAX_NAME_CHARS {
            return Err(protocol_error("客户端平台长度非法"));
        }
        if self.device_name.chars().count() > MAX_NAME_CHARS {
            return Err(protocol_error("设备名称长度非法"));
        }
        if self.features.len() > MAX_FEATURES {
            return Err(protocol_error("客户端能力数量过多"));
        }
        if self
            .features
            .iter()
            .any(|feature| feature.is_empty() || feature.chars().count() > MAX_FEATURE_CHARS)
        {
            return Err(protocol_error("客户端能力标签非法"));
        }
        Ok(())
    }
}

/// 宿主信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    pub name: String,
    pub version: String,
}

/// 配对成功时随 `welcome` 返回的校验信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingWelcome {
    pub verification_code: String,
}

/// 宿主在握手后返回的第一条消息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Welcome {
    pub protocol_version: u16,
    pub host: HostInfo,
    #[serde(default)]
    pub features: Vec<String>,
    #[serde(default)]
    pub direct_addresses: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pairing: Option<PairingWelcome>,
}

/// 客户端请求（请求-响应模型）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcRequest {
    pub id: u64,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl RpcRequest {
    /// 校验方法名。
    pub fn validate(&self) -> AppResult<()> {
        if self.method.is_empty()
            || self.method.len() > 128
            || self
                .method
                .chars()
                .any(|ch| ch.is_control() || ch.is_whitespace())
        {
            return Err(protocol_error("RPC 方法名非法"));
        }
        Ok(())
    }
}

/// 订阅实时事件；`since_seq` 之后的重放事件会先于实时事件发送。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Subscribe {
    #[serde(default)]
    pub since_seq: Option<u64>,
    #[serde(default)]
    pub session_ids: Option<Vec<SessionId>>,
}

impl Subscribe {
    /// 校验订阅字段（最多 64 个会话过滤项）。
    pub fn validate(&self) -> AppResult<()> {
        if self
            .session_ids
            .as_ref()
            .is_some_and(|ids| ids.len() > MAX_FEATURES * 2)
        {
            return Err(protocol_error("订阅会话数量过多"));
        }
        Ok(())
    }
}

/// RPC 错误信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

/// 宿主对请求的响应。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RpcResponse {
    pub id: u64,
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    /// 成功响应。
    pub fn success(id: u64, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    /// 失败响应。
    pub fn failure(id: u64, code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(RpcError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }
}

/// 事件帧；后续恢复机制按单调递增 `seq` 重放。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventFrame {
    pub seq: u64,
    pub envelope: AgentEventEnvelope,
}

/// 宿主关闭连接的原因。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Closing {
    pub reason: String,
}

/// 客户端 → 宿主帧。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientFrame {
    Hello(Hello),
    Request(RpcRequest),
    Subscribe(Subscribe),
    Ping { seq: u64 },
}

/// 宿主 → 客户端帧。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerFrame {
    Welcome(Welcome),
    Response(RpcResponse),
    Event(EventFrame),
    Pong { seq: u64 },
    Closing(Closing),
}

/// 协商双方都支持的最高协议版本；无交集时返回 `None`。
pub fn negotiate_version(
    client_min: u16,
    client_max: u16,
    server_min: u16,
    server_max: u16,
) -> Option<u16> {
    if client_min == 0 || server_min == 0 || client_min > client_max || server_min > server_max {
        return None;
    }
    let low = client_min.max(server_min);
    let high = client_max.min(server_max);
    (low <= high).then_some(high)
}

/// 取客户端与宿主能力标签的交集（保持宿主声明顺序并去重）。
pub fn negotiate_features(client: &[String], server: &[String]) -> Vec<String> {
    let mut negotiated = Vec::new();
    for feature in server {
        if !feature.is_empty()
            && client.iter().any(|candidate| candidate == feature)
            && !negotiated.contains(feature)
        {
            negotiated.push(feature.clone());
        }
    }
    negotiated
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{AgentEvent, AgentEventEnvelope, SessionId};

    fn sample_hello() -> Hello {
        Hello {
            protocol_min: MIN_PROTOCOL_VERSION,
            protocol_max: PROTOCOL_VERSION,
            client: ClientInfo {
                name: "ArcPi Android".to_owned(),
                version: "0.1.0".to_owned(),
                platform: "android".to_owned(),
            },
            device_name: "Pixel 9".to_owned(),
            features: vec!["tool-digests".to_owned()],
        }
    }

    #[test]
    fn ac_protocol_frames_roundtrip_tagged_json() {
        let client_frame = ClientFrame::Hello(sample_hello());
        let value = serde_json::to_value(&client_frame).expect("hello json");
        assert_eq!(value["type"], "hello");
        assert_eq!(value["protocol_min"], 1);
        let decoded: ClientFrame = serde_json::from_value(value).expect("decode hello");
        assert_eq!(decoded, client_frame);

        let request = ClientFrame::Request(RpcRequest {
            id: 7,
            method: "host.ping".to_owned(),
            params: serde_json::json!({ "nonce": 42 }),
        });
        let value = serde_json::to_value(&request).expect("request json");
        assert_eq!(value["type"], "request");
        assert_eq!(
            serde_json::from_value::<ClientFrame>(value).expect("decode request"),
            request
        );

        let session_id = SessionId::new_v7();
        let envelope = AgentEventEnvelope {
            session_id,
            received_at_ms: 123,
            event: AgentEvent::MessageDelta {
                text: "hi".to_owned(),
            },
        };
        let event_frame = ServerFrame::Event(EventFrame { seq: 1, envelope });
        let value = serde_json::to_value(&event_frame).expect("event json");
        assert_eq!(value["type"], "event");
        assert_eq!(value["seq"], 1);
        assert_eq!(
            serde_json::from_value::<ServerFrame>(value).expect("decode event"),
            event_frame
        );

        let closing = ServerFrame::Closing(Closing {
            reason: "pairing_rejected".to_owned(),
        });
        let value = serde_json::to_value(&closing).expect("closing json");
        assert_eq!(value["type"], "closing");
        assert_eq!(
            serde_json::from_value::<ServerFrame>(value).expect("decode closing"),
            closing
        );
    }

    #[test]
    fn ac_hello_validation_rejects_bad_ranges_and_oversized_fields() {
        let mut hello = sample_hello();
        hello.validate().expect("valid hello");
        hello.protocol_min = 0;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.protocol_min = 3;
        hello.protocol_max = 2;
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.device_name = "x".repeat(MAX_NAME_CHARS + 1);
        assert!(hello.validate().is_err());

        let mut hello = sample_hello();
        hello.features = vec!["f".to_owned(); MAX_FEATURES + 1];
        assert!(hello.validate().is_err());

        let request = RpcRequest {
            id: 1,
            method: "bad method".to_owned(),
            params: Value::Null,
        };
        assert!(request.validate().is_err());
    }

    #[test]
    fn ac_version_and_feature_negotiation_pick_highest_common() {
        assert_eq!(negotiate_version(1, 3, 1, 2), Some(2));
        assert_eq!(negotiate_version(1, 1, 1, 1), Some(1));
        assert_eq!(negotiate_version(2, 3, 1, 1), None);
        assert_eq!(negotiate_version(0, 3, 1, 1), None);
        assert_eq!(negotiate_version(3, 2, 1, 1), None);
        assert_eq!(negotiate_version(1, 1, 0, 1), None);

        let client = vec![
            "b".to_owned(),
            "a".to_owned(),
            "b".to_owned(),
            "".to_owned(),
        ];
        let server = vec!["a".to_owned(), "c".to_owned(), "b".to_owned()];
        assert_eq!(
            negotiate_features(&client, &server),
            vec!["a".to_owned(), "b".to_owned()]
        );
        assert!(negotiate_features(&client, &[]).is_empty());
    }

    #[test]
    fn ac_subscribe_frame_roundtrip_and_validation() {
        let session_id = SessionId::new_v7();
        let frame = ClientFrame::Subscribe(Subscribe {
            since_seq: Some(11),
            session_ids: Some(vec![session_id.clone()]),
        });
        let value = serde_json::to_value(&frame).expect("subscribe json");
        assert_eq!(value["type"], "subscribe");
        assert_eq!(value["since_seq"], 11);
        assert_eq!(
            serde_json::from_value::<ClientFrame>(value).expect("decode subscribe"),
            frame
        );
        let too_many = ClientFrame::Subscribe(Subscribe {
            since_seq: None,
            session_ids: Some(vec![session_id; MAX_FEATURES * 2 + 1]),
        });
        let ClientFrame::Subscribe(subscribe) = too_many else {
            panic!("subscribe variant");
        };
        assert!(subscribe.validate().is_err());
    }

    #[test]
    fn ac_keepalive_ping_pong_roundtrip() {
        let ping = ClientFrame::Ping { seq: 7 };
        let value = serde_json::to_value(&ping).expect("ping json");
        assert_eq!(value["type"], "ping");
        assert_eq!(value["seq"], 7);
        assert_eq!(
            serde_json::from_value::<ClientFrame>(value).expect("decode ping"),
            ping
        );
        let pong = ServerFrame::Pong { seq: 7 };
        let value = serde_json::to_value(&pong).expect("pong json");
        assert_eq!(value["type"], "pong");
        assert_eq!(value["seq"], 7);
        assert_eq!(
            serde_json::from_value::<ServerFrame>(value).expect("decode pong"),
            pong
        );
    }

    #[test]
    fn ac_rpc_response_constructors_keep_ok_and_error_exclusive() {
        let ok = RpcResponse::success(1, serde_json::json!({ "pong": true }));
        assert!(ok.ok);
        assert!(ok.result.is_some());
        assert!(ok.error.is_none());

        let err = RpcResponse::failure(2, "UNKNOWN_METHOD", "no such method");
        assert!(!err.ok);
        assert!(err.result.is_none());
        assert_eq!(err.error.expect("error").code, "UNKNOWN_METHOD");
    }
}
