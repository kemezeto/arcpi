//! MCP 自托管 OAuth 2.1 协议实现与加密令牌库（零新增第三方 crate，ADR-029 / P7 / P9）。

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::attachments::encode_base64;
use crate::winhttp_client::{parse_http_url, winhttp_request};

pub const DPAPI_TOKEN_PREFIX: &str = "dpapi:";
pub const OAUTH_LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
pub const OAUTH_RENEW_EARLY_MS: i64 = 5 * 60 * 1000;
const OAUTH_HTTP_TIMEOUT: Duration = Duration::from_secs(15);

pub type ProtectFn = Arc<dyn Fn(&[u8]) -> Result<Vec<u8>, String> + Send + Sync>;
pub type UnprotectFn = Arc<dyn Fn(&[u8]) -> Result<Vec<u8>, String> + Send + Sync>;

pub fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// 生成 32 字节密码学安全随机字节（Windows 使用 `BCryptGenRandom`）。
pub fn random_bytes_32() -> Result<[u8; 32], String> {
    let mut buf = [0u8; 32];
    #[cfg(windows)]
    {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                algorithm: *mut std::ffi::c_void,
                buffer: *mut u8,
                count: u32,
                flags: u32,
            ) -> i32;
        }
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                buf.len() as u32,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        if status != 0 {
            return Err(format!("BCryptGenRandom 失败（NTSTATUS 0x{status:08X}）"));
        }
        Ok(buf)
    }
    #[cfg(not(windows))]
    {
        let mut f = fs::File::open("/dev/urandom")
            .map_err(|err| format!("打开 /dev/urandom 失败：{err}"))?;
        f.read_exact(&mut buf)
            .map_err(|err| format!("读取随机字节失败：{err}"))?;
        Ok(buf)
    }
}

/// FIPS 180-4 SHA-256（零第三方依赖，仅用于 PKCE S256 挑战摘要）。
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(data.len() + 72);
    msg.extend_from_slice(data);
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, slot) in w[..16].iter_mut().enumerate() {
            let j = i * 4;
            *slot = u32::from_be_bytes([chunk[j], chunk[j + 1], chunk[j + 2], chunk[j + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// URL-safe无填充 Base64 编码（RFC 4648 §5）。
pub fn base64url_encode(bytes: &[u8]) -> String {
    encode_base64(bytes)
        .replace('+', "-")
        .replace('/', "_")
        .trim_end_matches('=')
        .to_owned()
}

/// 标准 Base64 解码（忽略空白字符）。
pub fn base64_decode(raw: &str) -> Result<Vec<u8>, String> {
    fn val(b: u8) -> Option<u8> {
        match b {
            b'A'..=b'Z' => Some(b - b'A'),
            b'a'..=b'z' => Some(b - b'a' + 26),
            b'0'..=b'9' => Some(b - b'0' + 52),
            b'+' | b'-' => Some(62),
            b'/' | b'_' => Some(63),
            _ => None,
        }
    }

    let cleaned: Vec<u8> = raw
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(cleaned.len() * 3 / 4);
    let mut idx = 0usize;
    while idx < cleaned.len() {
        let a = val(cleaned[idx]).ok_or_else(|| "无效 Base64 字符".to_owned())?;
        let b = if idx + 1 < cleaned.len() {
            val(cleaned[idx + 1]).ok_or_else(|| "无效 Base64 字符".to_owned())?
        } else {
            return Err("Base64 长度非法".to_owned());
        };
        out.push((a << 2) | (b >> 4));
        if idx + 2 < cleaned.len() {
            let c = val(cleaned[idx + 2]).ok_or_else(|| "无效 Base64 字符".to_owned())?;
            out.push(((b & 0x0f) << 4) | (c >> 2));
            if idx + 3 < cleaned.len() {
                let d = val(cleaned[idx + 3]).ok_or_else(|| "无效 Base64 字符".to_owned())?;
                out.push(((c & 0x03) << 6) | d);
            }
        }
        idx += 4;
    }
    Ok(out)
}

/// 生成 PKCE S256 `(verifier, challenge)` 对。
pub fn generate_pkce_pair() -> Result<(String, String), String> {
    let verifier = base64url_encode(&random_bytes_32()?);
    let challenge = base64url_encode(&sha256(verifier.as_bytes()));
    Ok((verifier, challenge))
}

/// 生成高熵 URL-safe 随机令牌（用于 OAuth `state` 与本地代理 `proxy_token`）。
pub fn generate_random_token_b64url() -> Result<String, String> {
    Ok(base64url_encode(&random_bytes_32()?))
}

/// 表单参数百分号编码（RFC 3986）。
pub fn form_urlencode(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// 表单参数百分号解码。
pub fn form_urldecode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(s) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(v) = u8::from_str_radix(s, 16) {
                        out.push(v);
                        i += 3;
                        continue;
                    }
                }
                out.push(bytes[i]);
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// 持久化到 DPAPI 加密文件的单条 OAuth 登录态（仅在内存与密文文件中存在）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthStoredSignIn {
    #[serde(default = "default_version")]
    pub version: u32,
    pub server_url: String,
    #[serde(default)]
    pub is_open: bool,
    #[serde(default)]
    pub account: Option<String>,
    #[serde(default)]
    pub issuer: Option<String>,
    #[serde(default)]
    pub resource: Option<String>,
    #[serde(default)]
    pub token_endpoint: Option<String>,
    #[serde(default)]
    pub client_id: Option<String>,
    #[serde(default)]
    pub client_secret: Option<String>,
    #[serde(default)]
    pub access_token: Option<String>,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    #[serde(default)]
    pub saved_at_ms: i64,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct OAuthStoreFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, String>,
}

/// 基于外部注入加解密回调（生产环境为 Windows DPAPI）的加密令牌库。
pub struct OAuthTokenStore {
    path: PathBuf,
    protect: ProtectFn,
    unprotect: UnprotectFn,
}

impl OAuthTokenStore {
    pub fn new(path: PathBuf, protect: ProtectFn, unprotect: UnprotectFn) -> Self {
        Self {
            path,
            protect,
            unprotect,
        }
    }

    pub fn load_all(&self) -> BTreeMap<String, OAuthStoredSignIn> {
        let Ok(text) = fs::read_to_string(&self.path) else {
            return BTreeMap::new();
        };
        let Ok(file) = serde_json::from_str::<OAuthStoreFile>(&text) else {
            return BTreeMap::new();
        };
        let mut out = BTreeMap::new();
        for (server_id, encoded) in file.entries {
            let Some(b64) = encoded.strip_prefix(DPAPI_TOKEN_PREFIX) else {
                continue;
            };
            let Ok(cipher) = base64_decode(b64) else {
                continue;
            };
            let Ok(plain) = (self.unprotect)(&cipher) else {
                continue;
            };
            if let Ok(record) = serde_json::from_slice::<OAuthStoredSignIn>(&plain) {
                out.insert(server_id, record);
            }
        }
        out
    }

    pub fn save_all(&self, entries: &BTreeMap<String, OAuthStoredSignIn>) -> Result<(), String> {
        let mut encrypted = BTreeMap::new();
        for (server_id, record) in entries {
            let plain =
                serde_json::to_vec(record).map_err(|err| format!("序列化令牌失败：{err}"))?;
            let cipher = (self.protect)(&plain)?;
            encrypted.insert(
                server_id.clone(),
                format!("{DPAPI_TOKEN_PREFIX}{}", encode_base64(&cipher)),
            );
        }
        let file = OAuthStoreFile {
            version: 1,
            entries: encrypted,
        };
        let json = serde_json::to_string_pretty(&file)
            .map_err(|err| format!("序列化令牌库失败：{err}"))?;
        atomic_write_store(&self.path, &json)
    }
}

fn atomic_write_store(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("创建令牌库目录失败：{err}"))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, content).map_err(|err| format!("写入临时令牌文件失败：{err}"))?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|err| format!("提交令牌库文件失败：{err}"))
}

/// OAuth 授权服务器元数据（RFC 8414 / OIDC）。
#[derive(Debug, Clone)]
pub struct AuthServerMeta {
    pub issuer: String,
    pub resource: Option<String>,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub registration_endpoint: Option<String>,
    pub scopes_supported: Vec<String>,
}

/// 探测结果：服务端免密或需要标准 OAuth 2.1 登录。
#[derive(Debug, Clone)]
pub enum OAuthDiscoveryOutcome {
    Open,
    RequiresOAuth(AuthServerMeta),
}

/// 从 `WWW-Authenticate` 响应头提取 `resource_metadata="..."`。
pub fn parse_www_authenticate_resource_metadata(header_val: &str) -> Option<String> {
    let lower = header_val.to_ascii_lowercase();
    let idx = lower.find("resource_metadata=")?;
    let rest = header_val[idx + "resource_metadata=".len()..].trim_start();
    if let Some(quoted) = rest.strip_prefix('"') {
        let end = quoted.find('"')?;
        let val = quoted[..end].trim();
        (!val.is_empty()).then(|| val.to_owned())
    } else {
        let end = rest.find([',', ';', ' ']).unwrap_or(rest.len());
        let val = rest[..end].trim();
        (!val.is_empty()).then(|| val.to_owned())
    }
}

/// 探测远程 MCP 服务是否需要 OAuth，并完成 RFC 9728 / RFC 8414 元数据发现。
pub fn discover_oauth(
    mcp_url: &str,
    extra_headers: &BTreeMap<String, String>,
    timeout: Duration,
) -> Result<OAuthDiscoveryOutcome, String> {
    let parsed = parse_http_url(mcp_url)?;
    let origin = if (parsed.secure && parsed.port == 443) || (!parsed.secure && parsed.port == 80) {
        format!(
            "{}://{}",
            if parsed.secure { "https" } else { "http" },
            parsed.host
        )
    } else {
        format!(
            "{}://{}:{}",
            if parsed.secure { "https" } else { "http" },
            parsed.host,
            parsed.port
        )
    };

    let mut req_headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        (
            "Accept".to_owned(),
            "application/json, text/event-stream".to_owned(),
        ),
    ];
    for (k, v) in extra_headers {
        req_headers.push((k.clone(), v.clone()));
    }
    let init_body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": {
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "ArcPi", "version": "0.1.0" }
        }
    })
    .to_string();

    let probe_resp = winhttp_request("POST", mcp_url, &req_headers, init_body.as_bytes(), timeout)?;
    if probe_resp.status != 401 {
        if (200..300).contains(&probe_resp.status) {
            return Ok(OAuthDiscoveryOutcome::Open);
        }
        return Err(format!("探测 MCP 服务返回 HTTP {}", probe_resp.status));
    }

    let mut prm_candidates = Vec::new();
    if let Some(www_auth) = probe_resp.header("www-authenticate") {
        if let Some(url) = parse_www_authenticate_resource_metadata(www_auth) {
            prm_candidates.push(url);
        }
    }
    let path_only = parsed
        .path_and_query
        .split('?')
        .next()
        .unwrap_or("/")
        .trim_end_matches('/');
    if !path_only.is_empty() && path_only != "/" {
        prm_candidates.push(format!(
            "{origin}/.well-known/oauth-protected-resource{path_only}"
        ));
    }
    prm_candidates.push(format!("{origin}/.well-known/oauth-protected-resource"));

    let mut auth_server_url: Option<String> = None;
    let mut resource: Option<String> = None;
    let mut resource_scopes: Vec<String> = Vec::new();
    for candidate in prm_candidates {
        if let Ok(resp) = winhttp_request("GET", &candidate, &[], &[], OAUTH_HTTP_TIMEOUT) {
            if (200..300).contains(&resp.status) {
                if let Ok(val) = serde_json::from_slice::<Value>(&resp.body) {
                    if let Some(first) = val
                        .get("authorization_servers")
                        .and_then(Value::as_array)
                        .and_then(|arr| arr.first())
                        .and_then(Value::as_str)
                    {
                        auth_server_url = Some(first.trim_end_matches('/').to_owned());
                    }
                    resource = val
                        .get("resource")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let Some(arr) = val.get("scopes_supported").and_then(Value::as_array) {
                        resource_scopes = arr
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect();
                    }
                    if auth_server_url.is_some() {
                        break;
                    }
                }
            }
        }
    }

    let as_base = auth_server_url.unwrap_or_else(|| origin.clone());
    let as_parsed = parse_http_url(&as_base)?;
    let as_origin = if (as_parsed.secure && as_parsed.port == 443)
        || (!as_parsed.secure && as_parsed.port == 80)
    {
        format!(
            "{}://{}",
            if as_parsed.secure { "https" } else { "http" },
            as_parsed.host
        )
    } else {
        format!(
            "{}://{}:{}",
            if as_parsed.secure { "https" } else { "http" },
            as_parsed.host,
            as_parsed.port
        )
    };
    let as_path = as_parsed
        .path_and_query
        .split('?')
        .next()
        .unwrap_or("")
        .trim_end_matches('/');

    let mut meta_candidates = Vec::new();
    if !as_path.is_empty() && as_path != "/" {
        meta_candidates.push(format!(
            "{as_origin}/.well-known/oauth-authorization-server{as_path}"
        ));
        meta_candidates.push(format!(
            "{as_origin}/.well-known/openid-configuration{as_path}"
        ));
    }
    meta_candidates.push(format!(
        "{as_origin}/.well-known/oauth-authorization-server"
    ));
    meta_candidates.push(format!("{as_origin}/.well-known/openid-configuration"));

    for candidate in meta_candidates {
        if let Ok(resp) = winhttp_request("GET", &candidate, &[], &[], OAUTH_HTTP_TIMEOUT) {
            if (200..300).contains(&resp.status) {
                if let Ok(val) = serde_json::from_slice::<Value>(&resp.body) {
                    let auth_ep = val
                        .get("authorization_endpoint")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let token_ep = val
                        .get("token_endpoint")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    if let (Some(authorization_endpoint), Some(token_endpoint)) =
                        (auth_ep, token_ep)
                    {
                        let issuer = val
                            .get("issuer")
                            .and_then(Value::as_str)
                            .unwrap_or(&as_base)
                            .to_owned();
                        let registration_endpoint = val
                            .get("registration_endpoint")
                            .and_then(Value::as_str)
                            .map(str::to_owned);
                        let scopes_supported = if !resource_scopes.is_empty() {
                            resource_scopes
                        } else {
                            val.get("scopes_supported")
                                .and_then(Value::as_array)
                                .map(|arr| {
                                    arr.iter()
                                        .filter_map(Value::as_str)
                                        .map(str::to_owned)
                                        .collect()
                                })
                                .unwrap_or_default()
                        };
                        return Ok(OAuthDiscoveryOutcome::RequiresOAuth(AuthServerMeta {
                            issuer,
                            resource,
                            authorization_endpoint,
                            token_endpoint,
                            registration_endpoint,
                            scopes_supported,
                        }));
                    }
                }
            }
        }
    }

    Err("服务端要求 OAuth 登录，但未找到有效的 OAuth 元数据端点（RFC 8414 / OIDC）".to_owned())
}

/// RFC 7591 动态客户端注册（公共客户端 + PKCE）。
pub fn register_dynamic_client(
    registration_endpoint: &str,
    redirect_uri: &str,
    timeout: Duration,
) -> Result<(String, Option<String>), String> {
    let payload = json!({
        "client_name": "ArcPi Desktop",
        "redirect_uris": [redirect_uri],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none"
    })
    .to_string();
    let headers = vec![
        ("Content-Type".to_owned(), "application/json".to_owned()),
        ("Accept".to_owned(), "application/json".to_owned()),
    ];
    let resp = winhttp_request(
        "POST",
        registration_endpoint,
        &headers,
        payload.as_bytes(),
        timeout,
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("动态客户端注册失败（HTTP {}）", resp.status));
    }
    let val: Value =
        serde_json::from_slice(&resp.body).map_err(|_| "注册响应不是有效 JSON".to_owned())?;
    let client_id = val
        .get("client_id")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "动态注册响应缺少 client_id".to_owned())?
        .to_owned();
    let client_secret = val
        .get("client_secret")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok((client_id, client_secret))
}

/// 组装 OAuth 2.1 PKCE 浏览器授权 URL。
pub fn build_authorize_url(
    meta: &AuthServerMeta,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    code_challenge: &str,
) -> String {
    let mut params = vec![
        ("response_type", "code".to_owned()),
        ("client_id", client_id.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("state", state.to_owned()),
        ("code_challenge", code_challenge.to_owned()),
        ("code_challenge_method", "S256".to_owned()),
    ];
    if let Some(res) = &meta.resource {
        params.push(("resource", res.clone()));
    }
    if !meta.scopes_supported.is_empty() {
        let joined = meta
            .scopes_supported
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join(" ");
        params.push(("scope", joined));
    }
    let sep = if meta.authorization_endpoint.contains('?') {
        '&'
    } else {
        '?'
    };
    let qs = params
        .into_iter()
        .map(|(k, v)| format!("{}={}", form_urlencode(k), form_urlencode(&v)))
        .collect::<Vec<_>>()
        .join("&");
    format!("{}{sep}{qs}", meta.authorization_endpoint)
}

/// 解析后的 OAuth Loopback 回调查询参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

/// 解析 Loopback 回调请求首行。
pub fn parse_callback_request_line(first_line: &str) -> Result<CallbackQuery, String> {
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method != "GET" {
        return Err("仅接受 GET 回调请求".to_owned());
    }
    let Some((_, query)) = target.split_once('?') else {
        return Ok(CallbackQuery {
            code: None,
            state: None,
            error: None,
        });
    };
    let mut code = None;
    let mut state = None;
    let mut err = None;
    for pair in query.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        match form_urldecode(k).as_str() {
            "code" => code = Some(form_urldecode(v)),
            "state" => state = Some(form_urldecode(v)),
            "error" => err = Some(form_urldecode(v)),
            "error_description" => {
                let desc = form_urldecode(v);
                if !desc.is_empty() {
                    err = Some(desc);
                }
            }
            _ => {}
        }
    }
    Ok(CallbackQuery {
        code,
        state,
        error: err,
    })
}

fn render_callback_html(ok: bool, title: &str, detail: &str) -> String {
    let (accent, heading) = if ok {
        ("#10B981", "授权已完成")
    } else {
        ("#EF4444", "授权未完成")
    };
    format!(
        "<!doctype html><html lang=\"zh-CN\"><head><meta charset=\"utf-8\"><title>ArcPi · {heading}</title>\
        <style>body{{font-family:system-ui,-apple-system,sans-serif;background:#111318;color:#f3f4f6;\
        display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}}\
        .card{{background:#1b1f27;border:1px solid #2d3340;border-radius:14px;padding:32px 36px;\
        max-width:420px;text-align:center}}h1{{margin:0 0 10px;font-size:20px;color:{accent}}}\
        p{{margin:0;color:#b8c0cc;font-size:14px;line-height:1.6}}</style></head>\
        <body><div class=\"card\"><h1>{heading}</h1><p><strong>{title}</strong><br>{detail}</p></div></body></html>"
    )
}

/// 等待 Loopback OAuth 回调，验证 `state` 并返回授权码 `code`。
pub fn run_loopback_callback(
    listener: TcpListener,
    expected_state: &str,
    server_title: &str,
    cancel_flag: &AtomicBool,
    timeout: Duration,
) -> Result<String, String> {
    listener
        .set_nonblocking(true)
        .map_err(|err| format!("设置回调监听器非阻塞失败：{err}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("已取消授权".to_owned());
        }
        if Instant::now() >= deadline {
            return Err("浏览器授权等待超时（5 分钟）".to_owned());
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let read = stream.read(&mut buf).unwrap_or(0);
                if read == 0 {
                    continue;
                }
                let text = String::from_utf8_lossy(&buf[..read]);
                let first_line = text.lines().next().unwrap_or("");
                if first_line.contains("/favicon.ico") {
                    let _ =
                        stream.write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
                    continue;
                }
                let parsed = parse_callback_request_line(first_line);
                let CallbackQuery {
                    code,
                    state,
                    error: oauth_err,
                } = match parsed {
                    Ok(v) => v,
                    Err(e) => {
                        let html = render_callback_html(false, server_title, &e);
                        let resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                            html.len()
                        );
                        let _ = stream.write_all(resp.as_bytes());
                        return Err(e);
                    }
                };
                if let Some(err_msg) = oauth_err {
                    let html = render_callback_html(false, server_title, &err_msg);
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                        html.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(format!("授权被拒绝：{err_msg}"));
                }
                if state.as_deref() != Some(expected_state) {
                    let html = render_callback_html(
                        false,
                        server_title,
                        "state 校验失败，请回到 ArcPi 重新发起授权。",
                    );
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                        html.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err("OAuth state 校验失败".to_owned());
                }
                let Some(auth_code) = code.filter(|c| !c.is_empty()) else {
                    continue;
                };
                let html = render_callback_html(
                    true,
                    server_title,
                    "你可以关闭此浏览器标签页，返回 ArcPi 继续使用。",
                );
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}",
                    html.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                return Ok(auth_code);
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(err) => {
                return Err(format!("监听 OAuth 回调失败：{err}"));
            }
        }
    }
}

/// 令牌交换返回（仅内存中使用）。
#[derive(Debug, Clone)]
pub struct TokenExchangeResponse {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_at_ms: Option<i64>,
}

/// 使用授权码与 PKCE verifier 交换访问令牌。
pub fn exchange_authorization_code(
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    code: &str,
    redirect_uri: &str,
    code_verifier: &str,
    resource: Option<&str>,
) -> Result<TokenExchangeResponse, String> {
    let mut pairs = vec![
        ("grant_type", "authorization_code".to_owned()),
        ("code", code.to_owned()),
        ("redirect_uri", redirect_uri.to_owned()),
        ("client_id", client_id.to_owned()),
        ("code_verifier", code_verifier.to_owned()),
    ];
    if let Some(secret) = client_secret {
        pairs.push(("client_secret", secret.to_owned()));
    }
    if let Some(res) = resource {
        pairs.push(("resource", res.to_owned()));
    }
    post_token_form(token_endpoint, &pairs)
}

/// 使用 `refresh_token` 静默续期访问令牌。
pub fn refresh_oauth_token(
    token_endpoint: &str,
    client_id: &str,
    client_secret: Option<&str>,
    refresh_token: &str,
    resource: Option<&str>,
) -> Result<TokenExchangeResponse, String> {
    let mut pairs = vec![
        ("grant_type", "refresh_token".to_owned()),
        ("refresh_token", refresh_token.to_owned()),
        ("client_id", client_id.to_owned()),
    ];
    if let Some(secret) = client_secret {
        pairs.push(("client_secret", secret.to_owned()));
    }
    if let Some(res) = resource {
        pairs.push(("resource", res.to_owned()));
    }
    post_token_form(token_endpoint, &pairs)
}

fn post_token_form(
    token_endpoint: &str,
    pairs: &[(&str, String)],
) -> Result<TokenExchangeResponse, String> {
    let body = pairs
        .iter()
        .map(|(k, v)| format!("{}={}", form_urlencode(k), form_urlencode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let headers = vec![
        (
            "Content-Type".to_owned(),
            "application/x-www-form-urlencoded".to_owned(),
        ),
        ("Accept".to_owned(), "application/json".to_owned()),
    ];
    let resp = winhttp_request(
        "POST",
        token_endpoint,
        &headers,
        body.as_bytes(),
        OAUTH_HTTP_TIMEOUT,
    )?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("令牌端点返回 HTTP {}", resp.status));
    }
    let val: Value =
        serde_json::from_slice(&resp.body).map_err(|_| "令牌响应不是有效 JSON".to_owned())?;
    let access_token = val
        .get("access_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "令牌响应缺少 access_token".to_owned())?
        .to_owned();
    let refresh_token = val
        .get("refresh_token")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let expires_at_ms = val
        .get("expires_in")
        .and_then(Value::as_i64)
        .filter(|s| *s > 0)
        .map(|secs| now_unix_ms().saturating_add(secs.saturating_mul(1000)));
    Ok(TokenExchangeResponse {
        access_token,
        refresh_token,
        expires_at_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_hex(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            to_hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            to_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_vector() {
        let verifier = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        let challenge = base64url_encode(&sha256(verifier.as_bytes()));
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

        let (v, c) = generate_pkce_pair().unwrap();
        assert!(v.len() >= 43);
        assert_eq!(c, base64url_encode(&sha256(v.as_bytes())));
    }

    #[test]
    fn base64_decode_roundtrips_standard_and_url_safe() {
        let raw = b"arcpi-oauth-roundtrip-bytes!\x00\xff";
        let std_b64 = encode_base64(raw);
        assert_eq!(base64_decode(&std_b64).unwrap(), raw);
        let url_b64 = base64url_encode(raw);
        assert_eq!(base64_decode(&url_b64).unwrap(), raw);
    }

    #[test]
    fn www_authenticate_and_callback_parsers_work() {
        let hdr = r#"Bearer realm="mcp", resource_metadata="https://mcp.example/.well-known/oauth-protected-resource""#;
        assert_eq!(
            parse_www_authenticate_resource_metadata(hdr).as_deref(),
            Some("https://mcp.example/.well-known/oauth-protected-resource")
        );
        let q =
            parse_callback_request_line("GET /callback?code=abc123&state=xyz HTTP/1.1").unwrap();
        assert_eq!(q.code.as_deref(), Some("abc123"));
        assert_eq!(q.state.as_deref(), Some("xyz"));
        assert!(q.error.is_none());
    }

    #[test]
    fn token_store_encrypts_payload_without_plaintext_on_disk() {
        let dir = std::env::temp_dir().join(format!("arcpi-oauth-store-{}", now_unix_ms()));
        let path = dir.join("oauth-store.json");
        let protect: ProtectFn = Arc::new(|b| Ok(b.iter().map(|x| x ^ 0xA5).collect()));
        let unprotect: UnprotectFn = Arc::new(|b| Ok(b.iter().map(|x| x ^ 0xA5).collect()));
        let store = OAuthTokenStore::new(path.clone(), protect, unprotect);

        let mut map = BTreeMap::new();
        map.insert(
            "srv-notion".to_owned(),
            OAuthStoredSignIn {
                version: 1,
                server_url: "https://mcp.notion.com/mcp".to_owned(),
                is_open: false,
                account: Some("dev@example.com".to_owned()),
                issuer: Some("https://auth.notion.com".to_owned()),
                resource: None,
                token_endpoint: Some("https://auth.notion.com/token".to_owned()),
                client_id: Some("cid-1".to_owned()),
                client_secret: None,
                access_token: Some("SUPER_SECRET_ACCESS_TOKEN_12345".to_owned()),
                refresh_token: Some("SUPER_SECRET_REFRESH_TOKEN_67890".to_owned()),
                expires_at_ms: Some(9_999_999_999),
                saved_at_ms: 100,
            },
        );
        store.save_all(&map).unwrap();

        let disk_text = fs::read_to_string(&path).unwrap();
        assert!(disk_text.contains(DPAPI_TOKEN_PREFIX));
        assert!(!disk_text.contains("SUPER_SECRET_ACCESS_TOKEN_12345"));
        assert!(!disk_text.contains("SUPER_SECRET_REFRESH_TOKEN_67890"));

        let loaded = store.load_all();
        assert_eq!(
            loaded
                .get("srv-notion")
                .and_then(|r| r.access_token.as_deref()),
            Some("SUPER_SECRET_ACCESS_TOKEN_12345")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
