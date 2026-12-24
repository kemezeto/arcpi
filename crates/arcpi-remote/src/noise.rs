//! Noise 握手与传输通道（`Noise_IK` 已配对设备 / `Noise_IKpsk1` 配对中）。

use std::fmt;

use arcpi_contract::{AppError, AppResult};
use snow::params::NoiseParams;
use snow::{Builder, HandshakeState, TransportState};

use crate::{protocol_error, CHANNEL_PROLOGUE, MAX_NOISE_MESSAGE};

/// 已配对设备的 Noise 握手模式。
pub const PAIRED_PATTERN: &str = "Noise_IK_25519_AESGCM_SHA256";

/// 配对阶段（带 PSK）的 Noise 握手模式。
pub const PAIRING_PATTERN: &str = "Noise_IKpsk1_25519_AESGCM_SHA256";

/// Noise_IKpsk1 中 PSK 的槽位（对应模式名里的 `psk1`）。
const PAIRING_PSK_LOCATION: u8 = 1;

/// 静态密钥长度（X25519）。
const STATIC_KEY_LEN: usize = 32;

/// AEAD 认证标签长度（AES-GCM）。
const AEAD_TAG_LEN: usize = 16;

/// 握手哈希长度（SHA-256）。
const HANDSHAKE_HASH_LEN: usize = 32;

/// Noise 静态密钥对。`Debug` 不输出任何密钥字节。
#[derive(Clone, PartialEq, Eq)]
pub struct ChannelKeyPair {
    private: Vec<u8>,
    public: Vec<u8>,
}

impl fmt::Debug for ChannelKeyPair {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ChannelKeyPair { <redacted> }")
    }
}

impl ChannelKeyPair {
    /// 使用系统随机源生成新的 X25519 静态密钥对。
    pub fn generate() -> AppResult<Self> {
        let params = parse_params(PAIRED_PATTERN)?;
        let keypair = Builder::new(params)
            .generate_keypair()
            .map_err(|err| snow_error("生成 Noise 静态密钥失败", err))?;
        Self::from_parts(&keypair.private, &keypair.public)
    }

    /// 由既有私钥/公钥构造（用于持久化加载与测试向量）。
    pub fn from_parts(private: &[u8], public: &[u8]) -> AppResult<Self> {
        let private = key32(private, "静态私钥")?;
        let public = key32(public, "静态公钥")?;
        Ok(Self {
            private: private.to_vec(),
            public: public.to_vec(),
        })
    }

    /// 静态公钥原始字节。
    pub fn public_key(&self) -> &[u8] {
        &self.public
    }

    /// 静态私钥原始字节；仅用于本机安全持久化，禁止写入日志或发送到远端。
    pub fn private_key(&self) -> &[u8] {
        &self.private
    }
}

/// 构造已配对连接的发起方（设备端）握手状态。
pub fn build_paired_initiator(
    device_keys: &ChannelKeyPair,
    host_public_key: &[u8],
) -> AppResult<HandshakeState> {
    let params = parse_params(PAIRED_PATTERN)?;
    let remote = key32(host_public_key, "主机公钥")?;
    Builder::new(params)
        .prologue(CHANNEL_PROLOGUE)
        .map_err(|err| snow_error("初始化 Noise prologue 失败", err))?
        .local_private_key(&device_keys.private)
        .map_err(|err| snow_error("初始化 Noise 设备密钥失败", err))?
        .remote_public_key(&remote)
        .map_err(|err| snow_error("初始化 Noise 主机公钥失败", err))?
        .build_initiator()
        .map_err(|err| snow_error("初始化 Noise 发起方失败", err))
}

/// 构造已配对连接的应答方（宿主端）握手状态。
pub fn build_paired_responder(host_keys: &ChannelKeyPair) -> AppResult<HandshakeState> {
    let params = parse_params(PAIRED_PATTERN)?;
    Builder::new(params)
        .prologue(CHANNEL_PROLOGUE)
        .map_err(|err| snow_error("初始化 Noise prologue 失败", err))?
        .local_private_key(&host_keys.private)
        .map_err(|err| snow_error("初始化 Noise 主机密钥失败", err))?
        .build_responder()
        .map_err(|err| snow_error("初始化 Noise 应答方失败", err))
}

/// 构造配对阶段的发起方（设备端）握手状态（IKpsk1）。
pub fn build_pairing_initiator(
    device_keys: &ChannelKeyPair,
    host_public_key: &[u8],
    psk: &[u8; 32],
) -> AppResult<HandshakeState> {
    let params = parse_params(PAIRING_PATTERN)?;
    let remote = key32(host_public_key, "主机公钥")?;
    Builder::new(params)
        .prologue(CHANNEL_PROLOGUE)
        .map_err(|err| snow_error("初始化 Noise prologue 失败", err))?
        .psk(PAIRING_PSK_LOCATION, psk)
        .map_err(|err| snow_error("初始化 Noise PSK 失败", err))?
        .local_private_key(&device_keys.private)
        .map_err(|err| snow_error("初始化 Noise 设备密钥失败", err))?
        .remote_public_key(&remote)
        .map_err(|err| snow_error("初始化 Noise 主机公钥失败", err))?
        .build_initiator()
        .map_err(|err| snow_error("初始化 Noise 配对发起方失败", err))
}

/// 构造配对阶段的应答方（宿主端）握手状态（IKpsk1）。
pub fn build_pairing_responder(
    host_keys: &ChannelKeyPair,
    psk: &[u8; 32],
) -> AppResult<HandshakeState> {
    let params = parse_params(PAIRING_PATTERN)?;
    Builder::new(params)
        .prologue(CHANNEL_PROLOGUE)
        .map_err(|err| snow_error("初始化 Noise prologue 失败", err))?
        .psk(PAIRING_PSK_LOCATION, psk)
        .map_err(|err| snow_error("初始化 Noise PSK 失败", err))?
        .local_private_key(&host_keys.private)
        .map_err(|err| snow_error("初始化 Noise 主机密钥失败", err))?
        .build_responder()
        .map_err(|err| snow_error("初始化 Noise 配对应答方失败", err))
}

/// 写出下一条 Noise 握手消息（含载荷）。
pub fn handshake_write(handshake: &mut HandshakeState, payload: &[u8]) -> AppResult<Vec<u8>> {
    let mut out = vec![0u8; MAX_NOISE_MESSAGE];
    let len = handshake
        .write_message(payload, &mut out)
        .map_err(|err| snow_error("Noise 握手写入失败", err))?;
    out.truncate(len);
    Ok(out)
}

/// 读入一条 Noise 握手消息；认证失败统一返回协议错误，不泄漏细节。
pub fn handshake_read(handshake: &mut HandshakeState, message: &[u8]) -> AppResult<Vec<u8>> {
    if message.is_empty() || message.len() > MAX_NOISE_MESSAGE {
        return Err(protocol_error("Noise 握手消息长度非法"));
    }
    let mut out = vec![0u8; MAX_NOISE_MESSAGE];
    let len = handshake
        .read_message(message, &mut out)
        .map_err(|_| protocol_error("Noise 握手校验失败"))?;
    out.truncate(len);
    Ok(out)
}

/// 取出当前握手哈希（双方完成后一致，用于派生 6 位校验码）。
pub fn handshake_hash(handshake: &HandshakeState) -> AppResult<[u8; HANDSHAKE_HASH_LEN]> {
    let hash = handshake.get_handshake_hash();
    if hash.len() != HANDSHAKE_HASH_LEN {
        return Err(protocol_error("Noise 握手哈希长度异常"));
    }
    let mut out = [0u8; HANDSHAKE_HASH_LEN];
    out.copy_from_slice(hash);
    Ok(out)
}

/// 握手完成后的加密传输通道。
pub struct Channel {
    transport: TransportState,
}

impl Channel {
    /// 由已完成的握手状态进入传输模式。
    pub fn from_handshake(handshake: HandshakeState) -> AppResult<Self> {
        let transport = handshake
            .into_transport_mode()
            .map_err(|err| snow_error("Noise 握手尚未完成", err))?;
        Ok(Self { transport })
    }

    /// 加密一条应用消息，返回 Noise 密文（含 16 字节认证标签）。
    pub fn encrypt(&mut self, plaintext: &[u8]) -> AppResult<Vec<u8>> {
        let capacity = plaintext
            .len()
            .checked_add(AEAD_TAG_LEN)
            .filter(|size| *size <= MAX_NOISE_MESSAGE)
            .ok_or_else(|| protocol_error(format!("加密载荷过大：{} 字节", plaintext.len())))?;
        let mut out = vec![0u8; capacity];
        let len = self
            .transport
            .write_message(plaintext, &mut out)
            .map_err(|err| snow_error("Noise 加密失败", err))?;
        out.truncate(len);
        Ok(out)
    }

    /// 解密一条 Noise 密文；认证失败统一返回协议错误。
    pub fn decrypt(&mut self, ciphertext: &[u8]) -> AppResult<Vec<u8>> {
        if ciphertext.len() < AEAD_TAG_LEN || ciphertext.len() > MAX_NOISE_MESSAGE {
            return Err(protocol_error("Noise 密文长度非法"));
        }
        let mut out = vec![0u8; ciphertext.len()];
        let len = self
            .transport
            .read_message(ciphertext, &mut out)
            .map_err(|_| protocol_error("Noise 密文校验失败"))?;
        out.truncate(len);
        Ok(out)
    }

    /// 对端静态公钥（握手完成后可用）。
    pub fn remote_static(&self) -> Option<&[u8]> {
        self.transport.get_remote_static()
    }
}

fn parse_params(pattern: &str) -> AppResult<NoiseParams> {
    pattern
        .parse::<NoiseParams>()
        .map_err(|err| snow_error("Noise 参数非法", err))
}

fn snow_error(context: &str, err: snow::Error) -> AppError {
    protocol_error(format!("{context}：{err}"))
}

fn key32(bytes: &[u8], what: &str) -> AppResult<[u8; STATIC_KEY_LEN]> {
    if bytes.len() != STATIC_KEY_LEN {
        return Err(protocol_error(format!("{what}长度必须为 32 字节")));
    }
    let mut out = [0u8; STATIC_KEY_LEN];
    out.copy_from_slice(bytes);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pairing::derive_verification_code;
    use snow::Builder;

    #[test]
    fn ac_paired_handshake_and_transport_roundtrip() {
        let host_keys = ChannelKeyPair::generate().expect("host keypair");
        let device_keys = ChannelKeyPair::generate().expect("device keypair");
        assert_eq!(host_keys.public_key().len(), 32);
        assert_eq!(format!("{host_keys:?}"), "ChannelKeyPair { <redacted> }");

        let mut initiator =
            build_paired_initiator(&device_keys, host_keys.public_key()).expect("initiator");
        let mut responder = build_paired_responder(&host_keys).expect("responder");

        let msg1 = handshake_write(&mut initiator, b"").expect("msg1");
        let payload = handshake_read(&mut responder, &msg1).expect("responder read msg1");
        assert!(payload.is_empty());
        assert_eq!(
            responder.get_remote_static(),
            Some(device_keys.public_key())
        );

        let msg2 = handshake_write(&mut responder, b"").expect("msg2");
        assert!(handshake_read(&mut initiator, &msg2)
            .expect("initiator read msg2")
            .is_empty());
        assert_eq!(initiator.get_remote_static(), Some(host_keys.public_key()));

        let init_hash = handshake_hash(&initiator).expect("init hash");
        let resp_hash = handshake_hash(&responder).expect("resp hash");
        assert_eq!(init_hash, resp_hash);
        assert_eq!(
            derive_verification_code(&init_hash).expect("code"),
            derive_verification_code(&resp_hash).expect("code")
        );

        let mut init_channel = Channel::from_handshake(initiator).expect("init channel");
        let mut resp_channel = Channel::from_handshake(responder).expect("resp channel");
        assert_eq!(resp_channel.remote_static(), Some(device_keys.public_key()));

        let cipher = init_channel.encrypt(b"hello arcpi").expect("encrypt");
        assert_eq!(
            resp_channel.decrypt(&cipher).expect("decrypt"),
            b"hello arcpi"
        );
        let reply = resp_channel.encrypt(b"welcome").expect("encrypt reply");
        assert_eq!(
            init_channel.decrypt(&reply).expect("decrypt reply"),
            b"welcome"
        );

        // 重放同一密文必须失败（nonce 已推进）。
        assert!(resp_channel.decrypt(&cipher).is_err());
    }

    #[test]
    fn ac_pairing_handshake_requires_psk_and_derives_same_code() {
        let host_keys = ChannelKeyPair::generate().expect("host keypair");
        let device_keys = ChannelKeyPair::generate().expect("device keypair");
        let psk = [0x5au8; 32];
        let mut initiator = build_pairing_initiator(&device_keys, host_keys.public_key(), &psk)
            .expect("pairing initiator");
        let mut responder = build_pairing_responder(&host_keys, &psk).expect("pairing responder");

        let msg1 = handshake_write(&mut initiator, b"").expect("msg1");
        handshake_read(&mut responder, &msg1).expect("responder read msg1");
        assert_eq!(
            responder.get_remote_static(),
            Some(device_keys.public_key())
        );
        let msg2 = handshake_write(&mut responder, b"").expect("msg2");
        handshake_read(&mut initiator, &msg2).expect("initiator read msg2");

        let init_hash = handshake_hash(&initiator).expect("init hash");
        let resp_hash = handshake_hash(&responder).expect("resp hash");
        assert_eq!(init_hash, resp_hash);
        let code = derive_verification_code(&init_hash).expect("code");
        assert_eq!(code.len(), 6);

        let mut init_channel = Channel::from_handshake(initiator).expect("channel");
        let cipher = init_channel.encrypt(b"paired").expect("encrypt");
        assert!(cipher.len() <= MAX_NOISE_MESSAGE);

        // 错误 PSK 不能完成配对握手。
        let mut bad_initiator =
            build_pairing_initiator(&device_keys, host_keys.public_key(), &[0x5bu8; 32])
                .expect("bad initiator");
        let mut fresh_responder = build_pairing_responder(&host_keys, &psk).expect("responder");
        let bad_msg1 = handshake_write(&mut bad_initiator, b"").expect("bad msg1");
        assert!(handshake_read(&mut fresh_responder, &bad_msg1).is_err());
    }

    #[test]
    fn ac_channel_rejects_invalid_sizes_and_static_key_lengths() {
        let host_keys = ChannelKeyPair::generate().expect("host");
        let device_keys = ChannelKeyPair::generate().expect("device");
        let mut initiator =
            build_paired_initiator(&device_keys, host_keys.public_key()).expect("initiator");
        let mut responder = build_paired_responder(&host_keys).expect("responder");
        let msg1 = handshake_write(&mut initiator, b"").expect("msg1");
        handshake_read(&mut responder, &msg1).expect("read msg1");
        let msg2 = handshake_write(&mut responder, b"").expect("msg2");
        handshake_read(&mut initiator, &msg2).expect("read msg2");
        let mut channel = Channel::from_handshake(initiator).expect("channel");

        assert!(channel.encrypt(&vec![0u8; MAX_NOISE_MESSAGE]).is_err());
        assert!(channel.decrypt(&[0u8; AEAD_TAG_LEN - 1]).is_err());
        assert!(channel.decrypt(&vec![0u8; MAX_NOISE_MESSAGE + 1]).is_err());
        assert!(handshake_read(&mut responder, &[]).is_err());
        assert!(ChannelKeyPair::from_parts(&[0u8; 31], &[0u8; 32]).is_err());
        assert!(build_paired_initiator(&device_keys, &[0u8; 31]).is_err());
    }

    // RFC 7748 6.1 的 X25519 密钥对，仅用于确定性测试向量。
    const INIT_STATIC_PRIVATE: &str =
        "77076d0a7318a57d3c16c17251b26645df4c2f87ebc0992ab177fba51db92c2a";
    const INIT_STATIC_PUBLIC: &str =
        "8520f0098930a754748b7ddcb43ef75a0dbf3a0d26381af4eba4a98eaa9b4e6a";
    const RESP_STATIC_PRIVATE: &str =
        "5dab087e624a8a4b79e17f8b83800ee66f3bb1292618b6fd1c2f8b27ff88e0eb";
    const RESP_STATIC_PUBLIC: &str =
        "de9edb7d7b7dc1b4d35b61c2ece435373f8343c85b78674dadfc7e146f882b4f";
    const INIT_EPHEMERAL_PRIVATE: &str =
        "1111111111111111111111111111111111111111111111111111111111111111";
    const RESP_EPHEMERAL_PRIVATE: &str =
        "2222222222222222222222222222222222222222222222222222222222222222";
    const PAIRING_PSK_HEX: &str =
        "4242424242424242424242424242424242424242424242424242424242424242";

    fn hex_encode(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn hex_decode(input: &str) -> Vec<u8> {
        assert!(
            input.len().is_multiple_of(2),
            "hex string length must be even"
        );
        input
            .as_bytes()
            .chunks(2)
            .map(|pair| {
                let high = char::from(pair[0]).to_digit(16).expect("hex digit");
                let low = char::from(pair[1]).to_digit(16).expect("hex digit");
                ((high << 4) | low) as u8
            })
            .collect()
    }

    fn build_fixed_handshake(
        pattern: &str,
        initiator: bool,
        local_private: &[u8],
        remote_public: Option<&[u8]>,
        ephemeral_private: &[u8],
        psk: Option<&[u8; 32]>,
    ) -> HandshakeState {
        let params = parse_params(pattern).expect("noise params");
        let mut builder = Builder::new(params)
            .prologue(CHANNEL_PROLOGUE)
            .expect("prologue")
            .local_private_key(local_private)
            .expect("local private key")
            .fixed_ephemeral_key_for_testing_only(ephemeral_private);
        if let Some(psk) = psk {
            builder = builder.psk(PAIRING_PSK_LOCATION, psk).expect("psk");
        }
        if let Some(remote) = remote_public {
            builder = builder
                .remote_public_key(remote)
                .expect("remote public key");
        }
        if initiator {
            builder.build_initiator().expect("build initiator")
        } else {
            builder.build_responder().expect("build responder")
        }
    }

    fn noise_vector(pattern: &str, psk: Option<&[u8; 32]>) -> serde_json::Value {
        use serde_json::json;

        let init_static = hex_decode(INIT_STATIC_PRIVATE);
        let init_static_public = hex_decode(INIT_STATIC_PUBLIC);
        let init_ephemeral = hex_decode(INIT_EPHEMERAL_PRIVATE);
        let resp_static = hex_decode(RESP_STATIC_PRIVATE);
        let resp_static_public = hex_decode(RESP_STATIC_PUBLIC);
        let resp_ephemeral = hex_decode(RESP_EPHEMERAL_PRIVATE);

        let mut initiator = build_fixed_handshake(
            pattern,
            true,
            &init_static,
            Some(&resp_static_public),
            &init_ephemeral,
            psk,
        );
        let mut responder =
            build_fixed_handshake(pattern, false, &resp_static, None, &resp_ephemeral, psk);

        let msg1 = handshake_write(&mut initiator, b"").expect("msg1");
        assert!(handshake_read(&mut responder, &msg1)
            .expect("read msg1")
            .is_empty());
        assert_eq!(
            responder.get_remote_static(),
            Some(init_static_public.as_slice())
        );
        let msg2 = handshake_write(&mut responder, b"").expect("msg2");
        assert!(handshake_read(&mut initiator, &msg2)
            .expect("read msg2")
            .is_empty());
        assert_eq!(
            initiator.get_remote_static(),
            Some(resp_static_public.as_slice())
        );

        let init_hash = handshake_hash(&initiator).expect("init hash");
        let resp_hash = handshake_hash(&responder).expect("resp hash");
        assert_eq!(init_hash, resp_hash);

        let mut init_channel = Channel::from_handshake(initiator).expect("init channel");
        let mut resp_channel = Channel::from_handshake(responder).expect("resp channel");
        let t1_payload = b"hello arcpi".to_vec();
        let t1_cipher = init_channel.encrypt(&t1_payload).expect("transport 1");
        assert_eq!(
            resp_channel
                .decrypt(&t1_cipher)
                .expect("transport 1 decrypt"),
            t1_payload
        );
        let t2_payload = b"welcome".to_vec();
        let t2_cipher = resp_channel.encrypt(&t2_payload).expect("transport 2");
        assert_eq!(
            init_channel
                .decrypt(&t2_cipher)
                .expect("transport 2 decrypt"),
            t2_payload
        );

        json!({
            "protocol_name": pattern,
            "prologue": hex_encode(CHANNEL_PROLOGUE),
            "init_static": hex_encode(&init_static),
            "init_static_public": hex_encode(&init_static_public),
            "init_ephemeral": hex_encode(&init_ephemeral),
            "resp_static": hex_encode(&resp_static),
            "resp_static_public": hex_encode(&resp_static_public),
            "resp_ephemeral": hex_encode(&resp_ephemeral),
            "psk": psk.map(|key| hex_encode(key)),
            "messages": [
                { "sender": "initiator", "payload": "", "ciphertext": hex_encode(&msg1) },
                { "sender": "responder", "payload": "", "ciphertext": hex_encode(&msg2) }
            ],
            "handshake_hash": hex_encode(&init_hash),
            "transport": [
                { "sender": "initiator", "payload": hex_encode(&t1_payload), "ciphertext": hex_encode(&t1_cipher) },
                { "sender": "responder", "payload": hex_encode(&t2_payload), "ciphertext": hex_encode(&t2_cipher) }
            ]
        })
    }

    fn build_noise_vectors() -> serde_json::Value {
        use serde_json::json;

        let psk_bytes = hex_decode(PAIRING_PSK_HEX);
        let psk: [u8; 32] = psk_bytes.as_slice().try_into().expect("psk length");
        json!({
            "about": "ArcPi Noise channel vectors (ADR-019). All byte strings are lowercase hex. prologue is the ASCII string arcpi-channel/1. Noise_IK is used for paired devices; Noise_IKpsk1 is used while pairing with the PSK at index 1. Static keys are RFC 7748 X25519 key pairs; fixed ephemeral keys are only for deterministic test vectors and must never be used at runtime.",
            "prologue": hex_encode(CHANNEL_PROLOGUE),
            "vectors": [
                noise_vector(PAIRED_PATTERN, None),
                noise_vector(PAIRING_PATTERN, Some(&psk)),
            ]
        })
    }

    #[test]
    fn ac_noise_vectors_fixture_matches_snow() {
        let expected: serde_json::Value =
            serde_json::from_str(include_str!("../../../protocol/vectors/noise-vectors.json"))
                .expect("parse noise vectors fixture");
        assert_eq!(build_noise_vectors(), expected);
        let vectors = expected["vectors"].as_array().expect("vectors array");
        assert_eq!(vectors.len(), 2);
        for vector in vectors {
            assert!(!vector["handshake_hash"]
                .as_str()
                .expect("handshake hash")
                .is_empty());
            assert!(!vector["messages"][0]["ciphertext"]
                .as_str()
                .expect("msg1 ciphertext")
                .is_empty());
            assert!(!vector["transport"][0]["ciphertext"]
                .as_str()
                .expect("transport ciphertext")
                .is_empty());
        }
    }
}
