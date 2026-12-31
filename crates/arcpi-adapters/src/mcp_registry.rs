//! 官方 MCP Registry 在线搜索、JSON 解析与 24 小时本地缓存（零新增依赖，通过系统 curl 访问）。

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use arcpi_contract::{
    ConnectorAuthKind, McpTransport, RegistryInputSpec, RegistryMcpEntry, RegistrySearchResult,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MCP_REGISTRY_SERVERS_URL: &str = "https://registry.modelcontextprotocol.io/v0.1/servers";
pub const REGISTRY_CACHE_TTL_MS: i64 = 24 * 60 * 60 * 1000;
const REGISTRY_CACHE_FILE: &str = "mcp-registry-cache.json";
const REGISTRY_STATUS_META_KEY: &str = "io.modelcontextprotocol.registry/official";
const MAX_CACHE_ENTRIES: usize = 50;
const SEARCH_LIMIT: usize = 24;
const MIN_QUERY_LEN: usize = 3;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RegistryCacheEntry {
    fetched_at_ms: i64,
    items: Vec<RegistryMcpEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RegistryCacheFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    queries: BTreeMap<String, RegistryCacheEntry>,
}

fn default_version() -> u32 {
    1
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn cache_path(cache_dir: &Path) -> PathBuf {
    cache_dir.join(REGISTRY_CACHE_FILE)
}

/// 对查询词执行 RFC 3986 URL 百分号编码。
pub fn percent_encode_query(raw: &str) -> String {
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

/// 解析官方 MCP Registry `/v0.1/servers` JSON 响应为可运行条目列表（零 IO 纯函数）。
pub fn parse_mcp_registry_search_response(
    json_text: &str,
) -> Result<Vec<RegistryMcpEntry>, String> {
    let root: Value = serde_json::from_str(json_text)
        .map_err(|err| format!("解析 MCP Registry JSON 失败：{err}"))?;
    let servers = root
        .get("servers")
        .and_then(Value::as_array)
        .ok_or_else(|| "MCP Registry 响应缺少 servers 数组".to_owned())?;

    let mut seen_ids = HashSet::new();
    let mut out = Vec::new();
    for item in servers {
        if let Some(entry) = parse_registry_server_item(item) {
            if seen_ids.insert(entry.id.clone()) {
                out.push(entry);
            }
        }
    }
    Ok(out)
}

fn parse_registry_server_item(item: &Value) -> Option<RegistryMcpEntry> {
    let server = item.get("server")?.as_object()?;
    let id = server.get("name")?.as_str()?.trim();
    if id.is_empty() || id.len() > 200 || !id.contains('/') {
        return None;
    }
    let version = server.get("version")?.as_str()?.trim();
    if version.is_empty() || version.len() > 100 {
        return None;
    }

    let meta = item
        .get("_meta")
        .and_then(|m| m.get(REGISTRY_STATUS_META_KEY))
        .and_then(Value::as_object);
    if let Some(status) = meta.and_then(|m| m.get("status")).and_then(Value::as_str) {
        if status != "active" {
            return None;
        }
    }
    let updated_at = meta
        .and_then(|m| m.get("updatedAt"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    let (transport, auth_kind, inputs) =
        parse_registry_remotes(server.get("remotes").and_then(Value::as_array)).or_else(|| {
            parse_registry_packages(server.get("packages").and_then(Value::as_array))
        })?;

    let repository = server
        .get("repository")
        .and_then(|r| r.get("url"))
        .and_then(Value::as_str)
        .and_then(clean_https_url);
    let website = server
        .get("websiteUrl")
        .and_then(Value::as_str)
        .and_then(clean_https_url);
    let publisher = derive_registry_publisher(id, repository.as_deref());
    let default_name = derive_registry_default_name(id);
    let title = server
        .get("title")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| id.split('/').next_back().unwrap_or(id).to_owned());
    let description = server
        .get("description")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(400)
        .collect();

    Some(RegistryMcpEntry {
        id: id.to_owned(),
        default_name,
        title,
        publisher,
        description,
        version: version.to_owned(),
        updated_at,
        repository,
        website,
        auth_kind,
        transport,
        inputs,
    })
}

fn clean_https_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.starts_with("https://") && trimmed.len() <= 2048 && !trimmed.contains(['\r', '\n']) {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

fn parse_registry_remotes(
    remotes: Option<&Vec<Value>>,
) -> Option<(McpTransport, ConnectorAuthKind, Vec<RegistryInputSpec>)> {
    let list = remotes?;
    for wanted in ["streamable-http", "sse"] {
        for remote in list {
            let Some(obj) = remote.as_object() else {
                continue;
            };
            if obj.get("type").and_then(Value::as_str) != Some(wanted) {
                continue;
            }
            let Some(url) = obj
                .get("url")
                .and_then(Value::as_str)
                .and_then(clean_https_url)
            else {
                continue;
            };
            if url.contains('{') || url.contains('}') {
                continue;
            }
            let (headers, inputs) =
                parse_registry_kv_inputs(obj.get("headers").and_then(Value::as_array), true);
            let has_secret = inputs.iter().any(|i| i.secret);
            let auth_kind = if has_secret {
                ConnectorAuthKind::RemoteApiKey
            } else {
                ConnectorAuthKind::RemoteOAuth
            };
            return Some((McpTransport::Http { url, headers }, auth_kind, inputs));
        }
    }
    None
}

fn parse_registry_packages(
    packages: Option<&Vec<Value>>,
) -> Option<(McpTransport, ConnectorAuthKind, Vec<RegistryInputSpec>)> {
    let list = packages?;
    for pkg in list {
        let Some(obj) = pkg.as_object() else {
            continue;
        };
        let transport_type = obj
            .get("transport")
            .and_then(|t| t.get("type"))
            .and_then(Value::as_str);
        if transport_type != Some("stdio") {
            continue;
        }
        let Some(identifier) = obj.get("identifier").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if identifier.is_empty()
            || identifier.starts_with('-')
            || identifier.chars().any(char::is_whitespace)
        {
            continue;
        }
        let version = obj
            .get("version")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty() && !v.chars().any(char::is_whitespace));
        let (command, args) = match obj.get("registryType").and_then(Value::as_str) {
            Some("npm") => {
                let pkg_ref = match version {
                    Some(v) => format!("{identifier}@{v}"),
                    None => identifier.to_owned(),
                };
                ("npx".to_owned(), vec!["-y".to_owned(), pkg_ref])
            }
            Some("pypi") => {
                let pkg_ref = match version {
                    Some(v) => format!("{identifier}=={v}"),
                    None => identifier.to_owned(),
                };
                ("uvx".to_owned(), vec![pkg_ref])
            }
            _ => continue,
        };
        let (env, inputs) = parse_registry_kv_inputs(
            obj.get("environmentVariables").and_then(Value::as_array),
            false,
        );
        return Some((
            McpTransport::Stdio { command, args, env },
            ConnectorAuthKind::LocalStdio,
            inputs,
        ));
    }
    None
}

fn parse_registry_kv_inputs(
    items: Option<&Vec<Value>>,
    is_header: bool,
) -> (BTreeMap<String, String>, Vec<RegistryInputSpec>) {
    let mut fixed = BTreeMap::new();
    let mut inputs = Vec::new();
    let Some(list) = items else {
        return (fixed, inputs);
    };
    for item in list {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(key) = obj.get("name").and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if key.is_empty() || key.len() > 128 || key.contains(['\r', '\n']) {
            continue;
        }
        let is_secret = obj
            .get("isSecret")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let is_required = obj
            .get("isRequired")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let raw_val = obj.get("value").and_then(Value::as_str);
        let default_val = obj.get("default").and_then(Value::as_str);
        let desc = obj
            .get("description")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");

        if let Some(v) = raw_val {
            if !v.contains('{') && !v.contains('}') && !v.contains(['\r', '\n']) {
                fixed.insert(key.to_owned(), v.to_owned());
                continue;
            }
            if let Some(brace_idx) = v.find('{') {
                if v.ends_with('}') && brace_idx > 0 {
                    let prefix = &v[..brace_idx];
                    inputs.push(RegistryInputSpec {
                        key: key.to_owned(),
                        label: key.to_owned(),
                        placeholder: format!("推荐填写 ${{{}}}", key.to_ascii_uppercase()),
                        prefix: prefix.to_owned(),
                        required: is_required,
                        secret: is_secret,
                        hint: if desc.is_empty() {
                            format!("自动补全前缀「{prefix}」，推荐使用 ${{ENV_VAR}}")
                        } else {
                            desc.chars().take(160).collect()
                        },
                    });
                    continue;
                }
            }
        }
        if !is_secret {
            if let Some(d) = default_val {
                if !d.contains(['\r', '\n']) {
                    fixed.insert(key.to_owned(), d.to_owned());
                    continue;
                }
            }
        }
        let prefix = if is_header && key.eq_ignore_ascii_case("Authorization") {
            "Bearer "
        } else {
            ""
        };
        inputs.push(RegistryInputSpec {
            key: key.to_owned(),
            label: key.to_owned(),
            placeholder: format!("推荐填写 ${{{}}}", key.to_ascii_uppercase()),
            prefix: prefix.to_owned(),
            required: is_required,
            secret: is_secret,
            hint: if desc.is_empty() {
                "推荐使用 ${ENV_VAR} 引用避免明文落盘".to_owned()
            } else {
                desc.chars().take(160).collect()
            },
        });
    }
    (fixed, inputs)
}

fn derive_registry_publisher(id: &str, repository: Option<&str>) -> String {
    if let Some(rest) = id.strip_prefix("io.github.") {
        if let Some((owner, _)) = rest.split_once('/') {
            if !owner.is_empty() {
                return owner.to_owned();
            }
        }
    }
    if let Some(repo) = repository {
        for host in ["https://github.com/", "https://gitlab.com/"] {
            if let Some(rest) = repo.strip_prefix(host) {
                if let Some((owner, _)) = rest.split_once('/') {
                    if !owner.is_empty() {
                        return owner.to_owned();
                    }
                }
            }
        }
    }
    id.split('/')
        .next()
        .unwrap_or(id)
        .split('.')
        .rev()
        .collect::<Vec<_>>()
        .join(".")
}

fn derive_registry_default_name(id: &str) -> String {
    let tail = id.split('/').next_back().unwrap_or(id).to_ascii_lowercase();
    let mut slug: String = tail
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    for pat in ["mcp-server-", "mcp_server_", "-mcp-server", "_mcp_server"] {
        slug = slug.replace(pat, "");
    }
    if slug.len() > 4 && slug.starts_with("mcp-") {
        slug = slug[4..].to_owned();
    }
    if slug.len() > 4 && slug.ends_with("-mcp") {
        slug.truncate(slug.len() - 4);
    }
    let trimmed = slug.trim_matches(['-', '_']);
    if trimmed.is_empty() {
        "mcp-server".to_owned()
    } else {
        trimmed.chars().take(40).collect()
    }
}

fn load_cache(cache_dir: &Path) -> RegistryCacheFile {
    let path = cache_path(cache_dir);
    let Ok(text) = fs::read_to_string(path) else {
        return RegistryCacheFile {
            version: 1,
            queries: BTreeMap::new(),
        };
    };
    serde_json::from_str(&text).unwrap_or_else(|_| RegistryCacheFile {
        version: 1,
        queries: BTreeMap::new(),
    })
}

fn save_cache(cache_dir: &Path, cache: &mut RegistryCacheFile) -> Result<(), String> {
    if cache.queries.len() > MAX_CACHE_ENTRIES {
        let mut pairs: Vec<(String, i64)> = cache
            .queries
            .iter()
            .map(|(k, v)| (k.clone(), v.fetched_at_ms))
            .collect();
        pairs.sort_by_key(|(_, ts)| *ts);
        let drop_count = cache.queries.len() - MAX_CACHE_ENTRIES;
        for (key, _) in pairs.into_iter().take(drop_count) {
            cache.queries.remove(&key);
        }
    }

    fs::create_dir_all(cache_dir).map_err(|err| format!("创建缓存目录失败：{err}"))?;
    let target = cache_path(cache_dir);
    let tmp = cache_dir.join(format!("{REGISTRY_CACHE_FILE}.tmp"));
    let json =
        serde_json::to_string(cache).map_err(|err| format!("序列化 Registry 缓存失败：{err}"))?;
    fs::write(&tmp, json).map_err(|err| format!("写入临时缓存失败：{err}"))?;
    if target.exists() {
        let _ = fs::remove_file(&target);
    }
    fs::rename(&tmp, &target).map_err(|err| format!("更新 Registry 缓存失败：{err}"))
}

fn fetch_registry_json_via_curl(url: &str, timeout: Duration) -> Result<String, String> {
    let secs = timeout.as_secs().max(1).to_string();
    #[cfg(windows)]
    let program = "curl.exe";
    #[cfg(not(windows))]
    let program = "curl";

    let mut cmd = Command::new(program);
    cmd.args([
        "-fsSL",
        "--max-time",
        &secs,
        "-H",
        "Accept: application/json",
        "-H",
        "User-Agent: ArcPi/0.1",
        url,
    ]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let output = cmd
        .output()
        .map_err(|err| format!("调用 {program} 失败：{err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("网络请求失败（退出码 {:?}）", output.status.code())
        } else {
            detail.chars().take(160).collect()
        });
    }
    String::from_utf8(output.stdout).map_err(|_| "Registry 响应不是有效 UTF-8".to_owned())
}

/// 在线搜索官方 MCP Registry（优先命中 24h 本地缓存，失败时自动降级展示过期缓存）。
pub fn search_mcp_registry(
    query: &str,
    cache_dir: &Path,
    timeout: Duration,
) -> RegistrySearchResult {
    let trimmed = query.trim();
    if trimmed.chars().count() < MIN_QUERY_LEN {
        return RegistrySearchResult {
            query: trimmed.to_owned(),
            items: Vec::new(),
            from_cache: false,
            fetched_at_ms: None,
            error: Some("请输入至少 3 个字符后再搜索官方 MCP Registry".to_owned()),
        };
    }

    let key = trimmed.to_ascii_lowercase();
    let now = now_unix_ms();
    let mut cache = load_cache(cache_dir);
    if let Some(entry) = cache.queries.get(&key) {
        if now.saturating_sub(entry.fetched_at_ms) < REGISTRY_CACHE_TTL_MS {
            return RegistrySearchResult {
                query: trimmed.to_owned(),
                items: entry.items.clone(),
                from_cache: true,
                fetched_at_ms: Some(entry.fetched_at_ms),
                error: None,
            };
        }
    }

    let url = format!(
        "{MCP_REGISTRY_SERVERS_URL}?search={}&limit={SEARCH_LIMIT}",
        percent_encode_query(trimmed)
    );
    match fetch_registry_json_via_curl(&url, timeout)
        .and_then(|body| parse_mcp_registry_search_response(&body))
    {
        Ok(items) => {
            cache.queries.insert(
                key,
                RegistryCacheEntry {
                    fetched_at_ms: now,
                    items: items.clone(),
                },
            );
            let _ = save_cache(cache_dir, &mut cache);
            RegistrySearchResult {
                query: trimmed.to_owned(),
                items,
                from_cache: false,
                fetched_at_ms: Some(now),
                error: None,
            }
        }
        Err(err) => {
            if let Some(stale) = cache.queries.get(&key) {
                RegistrySearchResult {
                    query: trimmed.to_owned(),
                    items: stale.items.clone(),
                    from_cache: true,
                    fetched_at_ms: Some(stale.fetched_at_ms),
                    error: Some(format!("在线查询失败，已展示缓存结果：{err}")),
                }
            } else {
                RegistrySearchResult {
                    query: trimmed.to_owned(),
                    items: Vec::new(),
                    from_cache: false,
                    fetched_at_ms: None,
                    error: Some(format!("在线查询失败：{err}")),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::{
        build_managed_mcp_from_registry, find_matching_managed_for_registry, McpTargetScope,
    };

    fn temp_cache_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("arcpi-registry-test-{tag}-{}", now_unix_ms()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_entry(id: &str) -> RegistryMcpEntry {
        RegistryMcpEntry {
            id: id.to_owned(),
            default_name: "demo".to_owned(),
            title: "Demo".to_owned(),
            publisher: "acme".to_owned(),
            description: "sample".to_owned(),
            version: "1.0.0".to_owned(),
            updated_at: None,
            repository: None,
            website: None,
            auth_kind: ConnectorAuthKind::RemoteOAuth,
            transport: McpTransport::Http {
                url: "https://example.com/mcp".to_owned(),
                headers: BTreeMap::new(),
            },
            inputs: Vec::new(),
        }
    }

    #[test]
    fn parse_registry_response_handles_http_npm_pypi_and_filters_invalid() {
        let fixture = r#"{
          "servers": [
            {
              "server": {
                "name": "io.github.acme/demo-mcp-server",
                "title": "Acme Demo",
                "description": "Remote demo server",
                "version": "1.2.3",
                "repository": { "url": "https://github.com/acme/demo-mcp" },
                "remotes": [
                  {
                    "type": "streamable-http",
                    "url": "https://mcp.acme.example/v1",
                    "headers": [
                      { "name": "Authorization", "value": "Bearer {token}", "isSecret": true, "isRequired": true }
                    ]
                  }
                ]
              },
              "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active", "updatedAt": "2026-12-01T00:00:00Z" } }
            },
            {
              "server": {
                "name": "com.example/npm-tool",
                "description": "NPM package server",
                "version": "2.0.0",
                "packages": [
                  {
                    "registryType": "npm",
                    "identifier": "@example/mcp-tool",
                    "version": "2.0.0",
                    "transport": { "type": "stdio" },
                    "environmentVariables": [
                      { "name": "API_KEY", "isSecret": true, "isRequired": true }
                    ]
                  }
                ]
              },
              "_meta": { "io.modelcontextprotocol.registry/official": { "status": "active" } }
            },
            {
              "server": {
                "name": "com.example/py-tool",
                "description": "PyPI package server",
                "version": "0.5.0",
                "packages": [
                  {
                    "registryType": "pypi",
                    "identifier": "example-mcp",
                    "version": "0.5.0",
                    "transport": { "type": "stdio" }
                  }
                ]
              }
            },
            {
              "server": {
                "name": "io.github.old/deleted-mcp",
                "version": "0.1.0",
                "remotes": [{ "type": "streamable-http", "url": "https://old.example/mcp" }]
              },
              "_meta": { "io.modelcontextprotocol.registry/official": { "status": "deleted" } }
            },
            {
              "server": {
                "name": "invalid-no-slash",
                "version": "1.0.0"
              }
            }
          ]
        }"#;

        let items = parse_mcp_registry_search_response(fixture).unwrap();
        assert_eq!(items.len(), 3);

        let remote = &items[0];
        assert_eq!(remote.id, "io.github.acme/demo-mcp-server");
        assert_eq!(remote.default_name, "demo");
        assert_eq!(remote.publisher, "acme");
        assert_eq!(remote.auth_kind, ConnectorAuthKind::RemoteApiKey);
        assert_eq!(remote.inputs.len(), 1);
        assert_eq!(remote.inputs[0].prefix, "Bearer ");
        assert!(build_managed_mcp_from_registry(remote, "demo", &[], McpTargetScope::All).is_err());

        let built = build_managed_mcp_from_registry(
            remote,
            "demo",
            &[("Authorization".to_owned(), "${ACME_TOKEN}".to_owned())],
            McpTargetScope::All,
        )
        .unwrap();
        assert_eq!(built.source_label.as_deref(), Some("MCP Registry"));
        assert!(find_matching_managed_for_registry(remote, std::slice::from_ref(&built)).is_some());
        match built.redacted().transport {
            McpTransport::Http { headers, .. } => {
                assert_eq!(
                    headers.get("Authorization").map(String::as_str),
                    Some("Bearer ${ACME_TOKEN}")
                );
            }
            _ => panic!("expected http"),
        }

        let npm = &items[1];
        assert_eq!(npm.auth_kind, ConnectorAuthKind::LocalStdio);
        match &npm.transport {
            McpTransport::Stdio { command, args, .. } => {
                assert_eq!(command, "npx");
                assert_eq!(args, &["-y", "@example/mcp-tool@2.0.0"]);
            }
            _ => panic!("expected stdio"),
        }

        let py = &items[2];
        match &py.transport {
            McpTransport::Stdio { command, args, .. } => {
                assert_eq!(command, "uvx");
                assert_eq!(args, &["example-mcp==0.5.0"]);
            }
            _ => panic!("expected stdio"),
        }
    }

    #[test]
    fn percent_encode_handles_spaces_and_unicode() {
        assert_eq!(percent_encode_query("github mcp"), "github%20mcp");
        assert_eq!(percent_encode_query("a-b_c.d~e"), "a-b_c.d~e");
        assert_eq!(percent_encode_query("a&b=c"), "a%26b%3Dc");
    }

    #[test]
    fn short_query_is_rejected_without_network() {
        let dir = temp_cache_dir("short");
        let res = search_mcp_registry("ab", &dir, Duration::from_secs(1));
        assert!(res.items.is_empty());
        assert!(!res.from_cache);
        assert!(res.error.unwrap().contains("3"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn fresh_cache_hit_skips_network_and_lru_caps_entries() {
        let dir = temp_cache_dir("cache");
        let now = now_unix_ms();
        let mut cache = RegistryCacheFile {
            version: 1,
            queries: BTreeMap::new(),
        };
        for i in 0..55 {
            cache.queries.insert(
                format!("query-{i:02}"),
                RegistryCacheEntry {
                    fetched_at_ms: now - (60 - i as i64) * 1000,
                    items: vec![sample_entry(&format!("io.github.acme/srv-{i}"))],
                },
            );
        }
        save_cache(&dir, &mut cache).unwrap();

        let reloaded = load_cache(&dir);
        assert_eq!(reloaded.queries.len(), MAX_CACHE_ENTRIES);
        assert!(!reloaded.queries.contains_key("query-00"));
        assert!(reloaded.queries.contains_key("query-54"));

        let res = search_mcp_registry("QUERY-54", &dir, Duration::from_secs(1));
        assert!(res.from_cache);
        assert!(res.error.is_none());
        assert_eq!(res.items.len(), 1);
        assert_eq!(res.items[0].id, "io.github.acme/srv-54");

        let _ = fs::remove_dir_all(&dir);
    }
}
