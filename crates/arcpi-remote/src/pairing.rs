//! 配对：二维码/链接载荷、8 位短码、配对会话注册表与 6 位校验码。

use std::fmt;

use arcpi_contract::AppResult;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};

use crate::fill_random;
use crate::protocol_error;

/// 8 位短码字符集：排除 `0`、`O`、`1`、`I`、`L` 等易混字符。
pub const SHORT_CODE_ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// 短码字符数（不含连字符）。
pub const SHORT_CODE_LENGTH: usize = 8;

/// 短码有效期（毫秒）。
pub const SHORT_CODE_TTL_MS: i64 = 5 * 60_000;

/// 短码最多失败次数，达到后作废。
pub const SHORT_CODE_MAX_ATTEMPTS: u32 = 5;

/// 配对密钥字节数。
pub const PAIRING_SECRET_LEN: usize = 32;

/// 配对链接前缀；秘密放在 `#` 片段中，不会随 HTTP 请求发送。
pub const PAIRING_LINK_PREFIX: &str = "arcpi://pair#";

/// 配对载荷版本。
pub const PAIRING_PAYLOAD_VERSION: u8 = 1;

/// 配对载荷：二维码或链接中携带的内容。
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub version: u8,
    /// 主机 Noise 静态公钥（32 字节，Base64URL 无填充）。
    pub host_public_key: String,
    pub host_name: String,
    /// 主机直连地址，如 `192.168.1.10:4567`。
    pub addresses: Vec<String>,
    /// 一次性配对预共享密钥（32 字节，Base64URL 无填充）。
    pub secret: String,
    /// 过期时间（Unix 毫秒）。
    pub expires_at_ms: i64,
    /// 后续可选中继地址；首版为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relay: Option<String>,
}

impl fmt::Debug for PairingPayload {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingPayload")
            .field("version", &self.version)
            .field("host_public_key", &self.host_public_key)
            .field("host_name", &self.host_name)
            .field("addresses", &self.addresses)
            .field("secret", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("relay", &self.relay)
            .finish()
    }
}

impl PairingPayload {
    /// 构造配对载荷并校验字段。
    pub fn new(
        host_public_key: &[u8],
        host_name: impl Into<String>,
        addresses: Vec<String>,
        secret: &[u8; PAIRING_SECRET_LEN],
        expires_at_ms: i64,
    ) -> AppResult<Self> {
        if host_public_key.len() != 32 {
            return Err(protocol_error("主机公钥长度必须为 32 字节"));
        }
        let payload = Self {
            version: PAIRING_PAYLOAD_VERSION,
            host_public_key: URL_SAFE_NO_PAD.encode(host_public_key),
            host_name: host_name.into(),
            addresses,
            secret: URL_SAFE_NO_PAD.encode(secret),
            expires_at_ms,
            relay: None,
        };
        payload.validate()?;
        Ok(payload)
    }

    /// 解码主机静态公钥。
    pub fn host_public_key_bytes(&self) -> AppResult<[u8; 32]> {
        decode_fixed_32(&self.host_public_key, "主机公钥")
    }

    /// 解码一次性配对密钥。
    pub fn secret_bytes(&self) -> AppResult<[u8; PAIRING_SECRET_LEN]> {
        decode_fixed_32(&self.secret, "配对密钥")
    }

    /// 是否已过期。
    pub fn is_expired(&self, now_ms: i64) -> bool {
        now_ms >= self.expires_at_ms
    }

    /// 校验载荷字段合法性。
    pub fn validate(&self) -> AppResult<()> {
        if self.version != PAIRING_PAYLOAD_VERSION {
            return Err(protocol_error(format!(
                "不支持的配对载荷版本：{}",
                self.version
            )));
        }
        if self.host_name.trim().is_empty() || self.host_name.chars().count() > 64 {
            return Err(protocol_error("主机名长度必须为 1~64 字符"));
        }
        if self.addresses.is_empty() {
            return Err(protocol_error("配对载荷至少需要一个直连地址"));
        }
        if self.addresses.len() > 8 {
            return Err(protocol_error("配对载荷直连地址过多"));
        }
        for address in &self.addresses {
            let trimmed = address.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 256 {
                return Err(protocol_error("配对载荷包含非法直连地址"));
            }
        }
        if self.expires_at_ms <= 0 {
            return Err(protocol_error("配对载荷过期时间非法"));
        }
        let _ = self.host_public_key_bytes()?;
        let _ = self.secret_bytes()?;
        Ok(())
    }

    /// 编码为 `arcpi://pair#<base64url(JSON)>` 链接。
    pub fn to_link(&self) -> AppResult<String> {
        self.validate()?;
        let json = serde_json::to_vec(self)
            .map_err(|err| protocol_error(format!("序列化配对载荷失败：{err}")))?;
        Ok(format!(
            "{PAIRING_LINK_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(json)
        ))
    }

    /// 从链接解码配对载荷。
    pub fn from_link(link: &str) -> AppResult<Self> {
        let trimmed = link.trim();
        let encoded = trimmed
            .strip_prefix(PAIRING_LINK_PREFIX)
            .ok_or_else(|| protocol_error("配对链接前缀非法"))?;
        let bytes = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|err| protocol_error(format!("配对链接编码非法：{err}")))?;
        let payload: Self = serde_json::from_slice(&bytes)
            .map_err(|err| protocol_error(format!("配对载荷解析失败：{err}")))?;
        payload.validate()?;
        Ok(payload)
    }
}

/// 编码配对链接。
pub fn encode_pairing_link(payload: &PairingPayload) -> AppResult<String> {
    payload.to_link()
}

/// 解码配对链接。
pub fn decode_pairing_link(link: &str) -> AppResult<PairingPayload> {
    PairingPayload::from_link(link)
}

fn decode_fixed_32(encoded: &str, field: &str) -> AppResult<[u8; 32]> {
    let bytes = URL_SAFE_NO_PAD
        .decode(encoded.trim())
        .map_err(|err| protocol_error(format!("{field} 不是合法 Base64URL：{err}")))?;
    if bytes.len() != 32 {
        return Err(protocol_error(format!("{field} 长度必须为 32 字节")));
    }
    let mut out = [0u8; 32];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// 生成一个 8 位短码（格式 `XXXX-XXXX`）。
pub fn generate_short_code() -> AppResult<String> {
    let alphabet_len = SHORT_CODE_ALPHABET.len();
    let limit = (256 / alphabet_len) * alphabet_len;
    let mut chars = Vec::with_capacity(SHORT_CODE_LENGTH);
    let mut buffer = [0u8; 32];
    while chars.len() < SHORT_CODE_LENGTH {
        fill_random(&mut buffer)?;
        for byte in buffer {
            let value = usize::from(byte);
            if value < limit {
                chars.push(char::from(SHORT_CODE_ALPHABET[value % alphabet_len]));
                if chars.len() == SHORT_CODE_LENGTH {
                    break;
                }
            }
        }
    }
    let code: String = chars.into_iter().collect();
    Ok(format!("{}-{}", &code[..4], &code[4..]))
}

/// 规范化用户输入的短码（忽略大小写、空白与连字符），非法时返回 `None`。
pub fn normalize_short_code(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(SHORT_CODE_LENGTH);
    for ch in raw.chars() {
        if ch.is_whitespace() || matches!(ch, '-' | '\u{2010}'..='\u{2015}') {
            continue;
        }
        if !ch.is_ascii() {
            return None;
        }
        let upper = ch.to_ascii_uppercase();
        if !SHORT_CODE_ALPHABET.contains(&(upper as u8)) {
            return None;
        }
        cleaned.push(upper);
    }
    if cleaned.len() != SHORT_CODE_LENGTH {
        return None;
    }
    Some(format!("{}-{}", &cleaned[..4], &cleaned[4..]))
}

/// 由 Noise 握手哈希派生 6 位校验码。
///
/// 取握手哈希前 4 字节按大端解释为 `u32`，对 1,000,000 取模并左补零到 6 位。
pub fn derive_verification_code(handshake_hash: &[u8]) -> AppResult<String> {
    if handshake_hash.len() < 4 {
        return Err(protocol_error("握手哈希长度不足"));
    }
    let value = u32::from_be_bytes([
        handshake_hash[0],
        handshake_hash[1],
        handshake_hash[2],
        handshake_hash[3],
    ]) % 1_000_000;
    Ok(format!("{value:06}"))
}

/// 一次待领取的配对会话。
#[derive(Clone, PartialEq, Eq)]
pub struct PairingOffer {
    /// 8 位短码（`XXXX-XXXX`）。
    pub code: String,
    /// 一次性配对密钥。
    pub secret: [u8; PAIRING_SECRET_LEN],
    /// 过期时间（Unix 毫秒）。
    pub expires_at_ms: i64,
    /// 已失败次数。
    pub failed_attempts: u32,
}

impl fmt::Debug for PairingOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingOffer")
            .field("code", &self.code)
            .field("secret", &"<redacted>")
            .field("expires_at_ms", &self.expires_at_ms)
            .field("failed_attempts", &self.failed_attempts)
            .finish()
    }
}

/// 短码领取失败原因。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PairingClaimError {
    /// 当前没有待领取的配对会话。
    NoActiveOffer,
    /// 配对会话已过期。
    Expired,
    /// 短码错误；累计达到上限后下一次返回 [`Self::AttemptsExhausted`]。
    InvalidCode,
    /// 失败次数已达上限，配对会话作废。
    AttemptsExhausted,
}

/// 主机内存中的配对会话注册表（同时仅保留一个待领取会话）。
#[derive(Debug, Default)]
pub struct PairingRegistry {
    offer: Option<PairingOffer>,
}

impl PairingRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// 生成新的随机配对会话（新会话会替换旧会话）。
    pub fn issue(&mut self, now_ms: i64) -> AppResult<PairingOffer> {
        let mut secret = [0u8; PAIRING_SECRET_LEN];
        fill_random(&mut secret)?;
        let code = generate_short_code()?;
        let offer = PairingOffer {
            code,
            secret,
            expires_at_ms: now_ms.saturating_add(SHORT_CODE_TTL_MS),
            failed_attempts: 0,
        };
        self.offer = Some(offer.clone());
        Ok(offer)
    }

    /// 使用指定短码、密钥与过期时间创建配对会话（用于测试/确定性场景）。
    pub fn issue_with(
        &mut self,
        code: &str,
        secret: [u8; PAIRING_SECRET_LEN],
        expires_at_ms: i64,
    ) -> AppResult<PairingOffer> {
        let normalized =
            normalize_short_code(code).ok_or_else(|| protocol_error("短码格式非法"))?;
        let offer = PairingOffer {
            code: normalized,
            secret,
            expires_at_ms,
            failed_attempts: 0,
        };
        self.offer = Some(offer.clone());
        Ok(offer)
    }

    /// 返回当前有效的配对会话（未过期且未耗尽失败次数）。
    pub fn active_offer(&self, now_ms: i64) -> Option<&PairingOffer> {
        self.offer.as_ref().filter(|offer| {
            now_ms < offer.expires_at_ms && offer.failed_attempts < SHORT_CODE_MAX_ATTEMPTS
        })
    }

    /// 返回当前有效配对会话的密钥，供 IKpsk1 配对握手使用。
    pub fn active_secret(&self, now_ms: i64) -> Option<[u8; PAIRING_SECRET_LEN]> {
        self.active_offer(now_ms).map(|offer| offer.secret)
    }

    /// 用短码领取配对密钥；成功即消费该会话（一次性）。
    pub fn claim(
        &mut self,
        raw_code: &str,
        now_ms: i64,
    ) -> Result<[u8; PAIRING_SECRET_LEN], PairingClaimError> {
        let Some(offer) = self.offer.as_mut() else {
            return Err(PairingClaimError::NoActiveOffer);
        };
        if offer.failed_attempts >= SHORT_CODE_MAX_ATTEMPTS {
            return Err(PairingClaimError::AttemptsExhausted);
        }
        if now_ms >= offer.expires_at_ms {
            return Err(PairingClaimError::Expired);
        }
        let normalized = normalize_short_code(raw_code);
        if normalized.as_deref() != Some(offer.code.as_str()) {
            offer.failed_attempts = offer.failed_attempts.saturating_add(1);
            return Err(PairingClaimError::InvalidCode);
        }
        let secret = offer.secret;
        self.offer = None;
        Ok(secret)
    }

    /// 显式消费当前配对会话（例如二维码配对握手成功后）。
    pub fn consume(&mut self) {
        self.offer = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_secret(seed: u8) -> [u8; 32] {
        let mut secret = [0u8; 32];
        for (idx, byte) in secret.iter_mut().enumerate() {
            *byte = seed.wrapping_add(idx as u8);
        }
        secret
    }

    #[test]
    fn ac_short_code_format_and_normalize() {
        let code = generate_short_code().expect("generate short code");
        assert_eq!(code.len(), 9);
        assert_eq!(&code[4..5], "-");
        for ch in code.chars().filter(|c| *c != '-') {
            assert!(SHORT_CODE_ALPHABET.contains(&(ch as u8)));
        }
        assert_eq!(
            normalize_short_code(&code.to_lowercase()).as_deref(),
            Some(code.as_str())
        );
        assert_eq!(
            normalize_short_code(&format!(" {} ", code.replace('-', " "))).as_deref(),
            Some(code.as_str())
        );
        assert!(normalize_short_code("0000-0000").is_none());
        assert!(normalize_short_code("K7M9-P4X").is_none());
        assert!(normalize_short_code("K7M9_P4X2").is_none());
    }

    #[test]
    fn ac_verification_code_is_six_digits_from_handshake_hash() {
        assert_eq!(
            derive_verification_code(&[0x00, 0x00, 0x0f, 0x42]).expect("code"),
            "003906"
        );
        assert_eq!(
            derive_verification_code(&[0xff, 0xff, 0xff, 0xff, 0x01]).expect("code"),
            "967295"
        );
        assert!(derive_verification_code(&[0x01, 0x02, 0x03]).is_err());
    }

    #[test]
    fn ac_pairing_payload_link_roundtrip_and_tamper_rejected() {
        let host_key = sample_secret(0x10);
        let secret = sample_secret(0x40);
        let payload = PairingPayload::new(
            &host_key,
            "ArcPi Desktop",
            vec!["192.168.1.10:4567".to_owned()],
            &secret,
            1_800_000_000_000,
        )
        .expect("payload");
        let link = payload.to_link().expect("link");
        assert!(link.starts_with(PAIRING_LINK_PREFIX));
        let decoded = PairingPayload::from_link(&link).expect("decode link");
        assert_eq!(decoded, payload);
        assert_eq!(decoded.secret_bytes().expect("secret"), secret);
        assert_eq!(decoded.host_public_key_bytes().expect("host key"), host_key);
        assert!(!decoded.is_expired(1_799_999_999_999));
        assert!(decoded.is_expired(1_800_000_000_000));
        assert!(format!("{decoded:?}").contains("<redacted>"));
        assert!(!format!("{decoded:?}").contains(&URL_SAFE_NO_PAD.encode(secret)));

        assert!(PairingPayload::from_link("https://example.com/#abc").is_err());
        assert!(PairingPayload::from_link("arcpi://pair#not-base64!").is_err());
        assert!(decode_pairing_link(&format!("{link}0")).is_err());
    }

    #[test]
    fn ac_pairing_payload_rejects_invalid_fields() {
        let host_key = sample_secret(0x10);
        let secret = sample_secret(0x40);
        assert!(PairingPayload::new(&[0u8; 31], "Host", vec!["a:1".into()], &secret, 1).is_err());
        assert!(PairingPayload::new(&host_key, " ", vec!["a:1".into()], &secret, 1).is_err());
        assert!(PairingPayload::new(&host_key, "Host", Vec::new(), &secret, 1).is_err());
        assert!(PairingPayload::new(&host_key, "Host", vec!["a:1".into()], &secret, 0).is_err());
        let mut payload =
            PairingPayload::new(&host_key, "Host", vec!["a:1".into()], &secret, 1_000)
                .expect("payload");
        payload.version = 2;
        assert!(payload.validate().is_err());
        payload.version = PAIRING_PAYLOAD_VERSION;
        payload.secret = URL_SAFE_NO_PAD.encode([0u8; 31]);
        assert!(payload.validate().is_err());
    }

    #[test]
    fn ac_pairing_registry_ttl_attempts_and_single_use() {
        let mut registry = PairingRegistry::new();
        let offer = registry
            .issue_with("K7M9-P4X2", sample_secret(0x22), 1_000 + SHORT_CODE_TTL_MS)
            .expect("issue");
        assert_eq!(offer.code, "K7M9-P4X2");
        assert!(registry.active_offer(999).is_some());
        assert!(registry
            .active_secret(1_000 + SHORT_CODE_TTL_MS - 1)
            .is_some());
        assert!(registry.active_secret(1_000 + SHORT_CODE_TTL_MS).is_none());

        assert_eq!(
            registry.claim("WRONG-CODE", 1_000),
            Err(PairingClaimError::InvalidCode)
        );
        assert_eq!(
            registry.claim("wrong code", 1_000),
            Err(PairingClaimError::InvalidCode)
        );
        assert_eq!(registry.claim("k7m9-p4x2", 1_000), Ok(sample_secret(0x22)));
        assert_eq!(
            registry.claim("K7M9-P4X2", 1_000),
            Err(PairingClaimError::NoActiveOffer)
        );

        let mut expired = PairingRegistry::new();
        expired
            .issue_with("K7M9-P4X2", sample_secret(0x33), 5_000)
            .expect("issue");
        assert_eq!(
            expired.claim("K7M9-P4X2", 5_000),
            Err(PairingClaimError::Expired)
        );

        let mut exhausted = PairingRegistry::new();
        exhausted
            .issue_with("K7M9-P4X2", sample_secret(0x44), 1_000_000)
            .expect("issue");
        for _ in 0..SHORT_CODE_MAX_ATTEMPTS {
            assert_eq!(
                exhausted.claim("AAAA-AAAA", 0),
                Err(PairingClaimError::InvalidCode)
            );
        }
        assert_eq!(
            exhausted.claim("K7M9-P4X2", 0),
            Err(PairingClaimError::AttemptsExhausted)
        );
        assert!(exhausted.active_offer(0).is_none());
    }

    #[test]
    fn ac_pairing_registry_random_issue_has_valid_code() {
        let mut registry = PairingRegistry::new();
        let offer = registry.issue(10_000).expect("issue");
        assert_eq!(
            normalize_short_code(&offer.code).as_deref(),
            Some(offer.code.as_str())
        );
        assert_eq!(offer.expires_at_ms, 10_000 + SHORT_CODE_TTL_MS);
        assert_eq!(offer.failed_attempts, 0);
    }

    #[test]
    fn ac_pairing_vectors_fixture_matches_rust() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../protocol/vectors/pairing-vectors.json"
        ))
        .expect("parse pairing vectors fixture");
        assert_eq!(fixture["link_prefix"].as_str(), Some(PAIRING_LINK_PREFIX));
        assert_eq!(
            fixture["payload_version"].as_u64(),
            Some(u64::from(PAIRING_PAYLOAD_VERSION))
        );
        assert_eq!(
            fixture["short_code_alphabet"].as_str(),
            Some(std::str::from_utf8(SHORT_CODE_ALPHABET).expect("alphabet"))
        );
        assert_eq!(
            fixture["short_code_length"].as_u64(),
            Some(SHORT_CODE_LENGTH as u64)
        );
        assert_eq!(
            fixture["short_code_ttl_ms"].as_i64(),
            Some(SHORT_CODE_TTL_MS)
        );
        assert_eq!(
            fixture["short_code_max_attempts"].as_u64(),
            Some(u64::from(SHORT_CODE_MAX_ATTEMPTS))
        );
        let vectors = fixture["verification_code"]
            .as_array()
            .expect("verification vectors");
        assert_eq!(vectors.len(), 2);
        for vector in vectors {
            let hash = vector["handshake_hash"].as_str().expect("hash");
            let bytes: Vec<u8> = (0..hash.len())
                .step_by(2)
                .map(|idx| u8::from_str_radix(&hash[idx..idx + 2], 16).expect("hex byte"))
                .collect();
            assert_eq!(
                derive_verification_code(&bytes).expect("code"),
                vector["code"].as_str().expect("expected code")
            );
        }
    }
}
