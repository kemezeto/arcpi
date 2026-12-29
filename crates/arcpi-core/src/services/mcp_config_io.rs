//! MCP 配置文件多源探测、JSON/TOML 无损读写与内容摘要。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use arcpi_contract::{
    AppError, AppErrorCode, AppResult, DiscoveredMcpServer, ExtensionAgentTarget, ManagedMcpServer,
    McpTransport,
};
use serde_json::{Map, Value};
use toml_edit::{Array, DocumentMut, Item, Table};

/// 外部配置文件格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpConfigFormat {
    /// `{ "mcpServers": { name: ... } }`（Claude Desktop / Cursor / Pi / Windsurf / `.mcp.json` / `.claude.json`）
    StandardJson,
    /// `{ "servers": { name: ... } }`（VS Code）
    VsCodeJson,
    /// `[mcp_servers.<name>]`（Codex `config.toml`）
    CodexToml,
}

/// 待扫描的 MCP 配置来源。
#[derive(Debug, Clone)]
pub struct McpConfigSource {
    pub source_app: String,
    pub path: PathBuf,
    pub format: McpConfigFormat,
    /// 若为 Claude `~/.claude.json`，可额外读取 `projects[cwd].mcpServers`。
    pub claude_project_cwd: Option<String>,
}

/// 计算单条 `McpTransport` 的规范化 64 位 FNV-1a 摘要（用于账本防覆盖比对）。
pub fn mcp_transport_digest(transport: &McpTransport) -> String {
    let canonical = match transport {
        McpTransport::Stdio { command, args, env } => {
            let mut root = Map::new();
            root.insert("type".to_owned(), Value::String("stdio".to_owned()));
            root.insert("command".to_owned(), Value::String(command.clone()));
            root.insert(
                "args".to_owned(),
                Value::Array(args.iter().map(|s| Value::String(s.clone())).collect()),
            );
            let mut env_obj = Map::new();
            for (k, v) in env {
                env_obj.insert(k.clone(), Value::String(v.clone()));
            }
            root.insert("env".to_owned(), Value::Object(env_obj));
            Value::Object(root)
        }
        McpTransport::Http { url, headers } => {
            let mut root = Map::new();
            root.insert("type".to_owned(), Value::String("http".to_owned()));
            root.insert("url".to_owned(), Value::String(url.clone()));
            let mut headers_obj = Map::new();
            for (k, v) in headers {
                headers_obj.insert(k.clone(), Value::String(v.clone()));
            }
            root.insert("headers".to_owned(), Value::Object(headers_obj));
            Value::Object(root)
        }
    };
    let bytes = canonical.to_string();
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in bytes.as_bytes() {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// 获取指定 Agent 的主 MCP 配置文件路径与格式。
pub fn agent_mcp_config_path(
    home_dir: &Path,
    agent: ExtensionAgentTarget,
) -> (PathBuf, McpConfigFormat) {
    match agent {
        ExtensionAgentTarget::Claude => {
            (home_dir.join(".claude.json"), McpConfigFormat::StandardJson)
        }
        ExtensionAgentTarget::Codex => (
            home_dir.join(".codex").join("config.toml"),
            McpConfigFormat::CodexToml,
        ),
        ExtensionAgentTarget::Pi => (
            home_dir.join(".pi").join("agent").join("mcp.json"),
            McpConfigFormat::StandardJson,
        ),
    }
}

/// 枚举所有待扫描的本机 MCP 配置文件来源（对齐 Kettu `mcp-config-paths.ts`）。
pub fn build_mcp_discovery_sources(
    home_dir: &Path,
    project_cwd: Option<&Path>,
) -> Vec<McpConfigSource> {
    let mut sources = Vec::new();
    let claude_path = home_dir.join(".claude.json");
    sources.push(McpConfigSource {
        source_app: "Claude Code".to_owned(),
        path: claude_path,
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: project_cwd.map(|p| p.to_string_lossy().into_owned()),
    });
    if let Some(cwd) = project_cwd {
        sources.push(McpConfigSource {
            source_app: "项目 .mcp.json".to_owned(),
            path: cwd.join(".mcp.json"),
            format: McpConfigFormat::StandardJson,
            claude_project_cwd: None,
        });
    }
    sources.push(McpConfigSource {
        source_app: "Codex".to_owned(),
        path: home_dir.join(".codex").join("config.toml"),
        format: McpConfigFormat::CodexToml,
        claude_project_cwd: None,
    });
    sources.push(McpConfigSource {
        source_app: "Pi".to_owned(),
        path: home_dir.join(".pi").join("agent").join("mcp.json"),
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: None,
    });

    let appdata = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| home_dir.join("AppData").join("Roaming"));
    sources.push(McpConfigSource {
        source_app: "Claude Desktop".to_owned(),
        path: appdata.join("Claude").join("claude_desktop_config.json"),
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: None,
    });
    sources.push(McpConfigSource {
        source_app: "Cursor".to_owned(),
        path: home_dir.join(".cursor").join("mcp.json"),
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: None,
    });
    sources.push(McpConfigSource {
        source_app: "VS Code".to_owned(),
        path: appdata.join("Code").join("User").join("mcp.json"),
        format: McpConfigFormat::VsCodeJson,
        claude_project_cwd: None,
    });
    sources.push(McpConfigSource {
        source_app: "Windsurf".to_owned(),
        path: home_dir
            .join(".codeium")
            .join("windsurf")
            .join("mcp_config.json"),
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: None,
    });
    sources
}

/// 原子写入文本文件（先写同目录临时文件再 rename）。
pub(crate) fn atomic_write_text(path: &Path, content: &str) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("创建目录失败 ({}): {err}", parent.display()),
            )
        })?;
    }
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("config");
    let tmp_path = path.with_file_name(format!(".{file_name}.arcpi-tmp-{}", std::process::id()));
    fs::write(&tmp_path, content).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("写入临时文件失败 ({}): {err}", tmp_path.display()),
        )
    })?;
    if path.exists() {
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp_path, path).map_err(|err| {
        let _ = fs::remove_file(&tmp_path);
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("替换配置文件失败 ({}): {err}", path.display()),
        )
    })?;
    Ok(())
}

/// 解析粘贴的 JSON 片段：
/// 兼容 `{"mcpServers": {...}}`、`{"servers": {...}}` 与直接 `{ "name": { command/url ... } }`。
pub fn parse_mcp_json_snippet(raw: &str) -> (Vec<(String, McpTransport)>, Vec<String>) {
    let mut warnings = Vec::new();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        warnings.push("JSON 内容为空".to_owned());
        return (Vec::new(), warnings);
    }
    let value: Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(err) => {
            warnings.push(format!("JSON 解析失败（第 {} 行）", err.line()));
            return (Vec::new(), warnings);
        }
    };
    let Some(root) = value.as_object() else {
        warnings.push("JSON 根节点必须是对象".to_owned());
        return (Vec::new(), warnings);
    };
    let table = if let Some(Value::Object(m)) = root.get("mcpServers") {
        m
    } else if let Some(Value::Object(m)) = root.get("servers") {
        m
    } else {
        root
    };
    parse_mcp_json_table(table, &mut warnings)
}

fn parse_mcp_json_table(
    table: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> (Vec<(String, McpTransport)>, Vec<String>) {
    let mut items = Vec::new();
    for (name, val) in table {
        let Some(obj) = val.as_object() else {
            warnings.push(format!("已跳过非对象 MCP 条目：{name}"));
            continue;
        };
        match parse_json_transport(obj) {
            Some(transport) => items.push((name.clone(), transport)),
            None => warnings.push(format!(
                "已跳过无效 MCP 条目：{name}（缺少 command 或有效 url）"
            )),
        }
    }
    (items, std::mem::take(warnings))
}

fn parse_json_transport(obj: &Map<String, Value>) -> Option<McpTransport> {
    if let Some(command) = obj.get("command").and_then(Value::as_str) {
        let cmd = command.trim();
        if cmd.is_empty() {
            return None;
        }
        let args = obj
            .get("args")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let env = parse_string_map(obj.get("env"));
        return Some(McpTransport::Stdio {
            command: cmd.to_owned(),
            args,
            env,
        });
    }
    if let Some(url) = obj.get("url").and_then(Value::as_str) {
        let u = url.trim();
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            return None;
        }
        let headers = parse_string_map(obj.get("headers"));
        return Some(McpTransport::Http {
            url: u.to_owned(),
            headers,
        });
    }
    None
}

fn parse_string_map(val: Option<&Value>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(obj) = val.and_then(Value::as_object) else {
        return out;
    };
    for (k, v) in obj {
        if let Some(s) = v.as_str() {
            out.insert(k.clone(), s.to_owned());
        }
    }
    out
}

/// 将 `McpTransport` 序列化为对应 JSON 格式对象。
pub(crate) fn transport_to_json(transport: &McpTransport, vscode_format: bool) -> Value {
    let mut obj = Map::new();
    match transport {
        McpTransport::Stdio { command, args, env } => {
            if vscode_format {
                obj.insert("type".to_owned(), Value::String("stdio".to_owned()));
            }
            obj.insert("command".to_owned(), Value::String(command.clone()));
            if !args.is_empty() {
                obj.insert(
                    "args".to_owned(),
                    Value::Array(args.iter().map(|s| Value::String(s.clone())).collect()),
                );
            }
            if !env.is_empty() {
                let mut env_obj = Map::new();
                for (k, v) in env {
                    env_obj.insert(k.clone(), Value::String(v.clone()));
                }
                obj.insert("env".to_owned(), Value::Object(env_obj));
            }
        }
        McpTransport::Http { url, headers } => {
            obj.insert("type".to_owned(), Value::String("http".to_owned()));
            obj.insert("url".to_owned(), Value::String(url.clone()));
            if !headers.is_empty() {
                let mut headers_obj = Map::new();
                for (k, v) in headers {
                    headers_obj.insert(k.clone(), Value::String(v.clone()));
                }
                obj.insert("headers".to_owned(), Value::Object(headers_obj));
            }
        }
    }
    Value::Object(obj)
}

/// 读取单个外部 MCP 配置文件并转为发现条目列表。
pub fn read_discovered_from_source(
    source: &McpConfigSource,
    managed_names: &[String],
) -> (Vec<DiscoveredMcpServer>, Vec<String>) {
    let mut found = Vec::new();
    let mut warnings = Vec::new();
    if !source.path.is_file() {
        return (found, warnings);
    }
    let content = match fs::read_to_string(&source.path) {
        Ok(text) => text,
        Err(err) => {
            warnings.push(format!(
                "无法读取 {} 配置（{}）：{err}",
                source.source_app,
                source.path.display()
            ));
            return (found, warnings);
        }
    };
    let entries = match source.format {
        McpConfigFormat::StandardJson => read_json_servers_from_text(
            &content,
            "mcpServers",
            source.claude_project_cwd.as_deref(),
            &mut warnings,
        ),
        McpConfigFormat::VsCodeJson => {
            read_json_servers_from_text(&content, "servers", None, &mut warnings)
        }
        McpConfigFormat::CodexToml => read_codex_toml_servers(&content, &mut warnings),
    };
    for (name, transport) in entries {
        let already_managed = managed_names.iter().any(|m| m.eq_ignore_ascii_case(&name));
        found.push(DiscoveredMcpServer {
            name,
            transport,
            source_app: source.source_app.clone(),
            config_path: source.path.to_string_lossy().into_owned(),
            already_managed,
        });
    }
    (found, warnings)
}

fn read_json_servers_from_text(
    content: &str,
    root_key: &str,
    claude_project_cwd: Option<&str>,
    warnings: &mut Vec<String>,
) -> Vec<(String, McpTransport)> {
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        warnings.push("外部 JSON 配置文件解析失败".to_owned());
        return Vec::new();
    };
    let Some(root) = value.as_object() else {
        return Vec::new();
    };
    let mut result = Vec::new();
    if let Some(Value::Object(table)) = root.get(root_key) {
        let (items, mut w) = parse_mcp_json_table(table, warnings);
        result.extend(items);
        warnings.append(&mut w);
    }
    if let (Some(cwd), Some(Value::Object(projects))) = (claude_project_cwd, root.get("projects")) {
        let matched = projects.get(cwd).or_else(|| {
            let norm = cwd.replace('\\', "/").to_ascii_lowercase();
            projects
                .iter()
                .find(|(k, _)| k.replace('\\', "/").to_ascii_lowercase() == norm)
                .map(|(_, v)| v)
        });
        if let Some(Value::Object(proj_obj)) = matched {
            if let Some(Value::Object(table)) = proj_obj.get("mcpServers") {
                let (items, mut w) = parse_mcp_json_table(table, warnings);
                for (name, transport) in items {
                    if !result.iter().any(|(existing, _)| existing == &name) {
                        result.push((name, transport));
                    }
                }
                warnings.append(&mut w);
            }
        }
    }
    result
}

/// 从 Codex `config.toml` 解析 `[mcp_servers.*]`（使用 `toml_edit` 无损解析）。
pub fn read_codex_toml_servers(
    content: &str,
    warnings: &mut Vec<String>,
) -> Vec<(String, McpTransport)> {
    let doc: DocumentMut = match content.parse() {
        Ok(d) => d,
        Err(_) => {
            warnings.push("Codex config.toml 解析失败".to_owned());
            return Vec::new();
        }
    };
    let Some(servers_item) = doc.get("mcp_servers") else {
        return Vec::new();
    };
    let Some(servers_table) = servers_item.as_table_like() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (name, item) in servers_table.iter() {
        let Some(tbl) = item.as_table_like() else {
            warnings.push(format!("已跳过非表 Codex MCP 条目：{name}"));
            continue;
        };
        match parse_codex_table_transport(tbl) {
            Some(transport) => out.push((name.to_owned(), transport)),
            None => warnings.push(format!("已跳过无效 Codex MCP 条目：{name}")),
        }
    }
    out
}

fn parse_codex_table_transport(tbl: &dyn toml_edit::TableLike) -> Option<McpTransport> {
    if let Some(command) = tbl.get("command").and_then(Item::as_str) {
        let cmd = command.trim();
        if cmd.is_empty() {
            return None;
        }
        let args = tbl
            .get("args")
            .and_then(Item::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|v| v.as_str())
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let env = parse_toml_string_table(tbl.get("env"));
        return Some(McpTransport::Stdio {
            command: cmd.to_owned(),
            args,
            env,
        });
    }
    if let Some(url) = tbl.get("url").and_then(Item::as_str) {
        let u = url.trim();
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            return None;
        }
        let mut headers = parse_toml_string_table(tbl.get("http_headers"));
        if let Some(bearer_env) = tbl.get("bearer_token_env_var").and_then(Item::as_str) {
            let var = bearer_env.trim();
            if !var.is_empty() && !headers.contains_key("Authorization") {
                headers.insert("Authorization".to_owned(), format!("Bearer ${{{var}}}"));
            }
        }
        return Some(McpTransport::Http {
            url: u.to_owned(),
            headers,
        });
    }
    None
}

fn parse_toml_string_table(item: Option<&Item>) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(tbl) = item.and_then(Item::as_table_like) else {
        return out;
    };
    for (k, v) in tbl.iter() {
        if let Some(s) = v.as_str() {
            out.insert(k.to_owned(), s.to_owned());
        }
    }
    out
}

/// 读取目标 Agent 配置文件当前的 MCP 条目摘要表（name -> digest）。
pub(crate) fn read_existing_digests(
    path: &Path,
    format: McpConfigFormat,
) -> AppResult<BTreeMap<String, String>> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let content = fs::read_to_string(path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 Agent MCP 配置失败 ({}): {err}", path.display()),
        )
    })?;
    let mut warnings = Vec::new();
    let entries = match format {
        McpConfigFormat::StandardJson => {
            read_json_servers_from_text(&content, "mcpServers", None, &mut warnings)
        }
        McpConfigFormat::VsCodeJson => {
            read_json_servers_from_text(&content, "servers", None, &mut warnings)
        }
        McpConfigFormat::CodexToml => read_codex_toml_servers(&content, &mut warnings),
    };
    if !warnings.is_empty() && entries.is_empty() {
        if matches!(format, McpConfigFormat::CodexToml) && content.parse::<DocumentMut>().is_err() {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("Codex 配置文件 TOML 语法无效：{}", path.display()),
            ));
        }
        if !matches!(format, McpConfigFormat::CodexToml)
            && serde_json::from_str::<Value>(&content).is_err()
        {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("MCP 配置文件 JSON 语法无效：{}", path.display()),
            ));
        }
    }
    let mut digests = BTreeMap::new();
    for (name, transport) in entries {
        digests.insert(name, mcp_transport_digest(&transport));
    }
    Ok(digests)
}

/// 将变更应用到 JSON 配置文件（无损保留其他顶层键与非受管条目）。
pub(crate) fn apply_json_mcp_changes(
    original: Option<&str>,
    vscode_format: bool,
    upserts: &[&ManagedMcpServer],
    removals: &[String],
) -> AppResult<String> {
    let mut root: Value = match original {
        Some(text) if !text.trim().is_empty() => serde_json::from_str(text).map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("原 JSON 配置解析失败（第 {} 行）", err.line()),
            )
        })?,
        _ => Value::Object(Map::new()),
    };
    let root_obj = root.as_object_mut().ok_or_else(|| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            "原 JSON 配置根节点不是对象",
        )
    })?;
    let key = if vscode_format {
        "servers"
    } else {
        "mcpServers"
    };
    if !root_obj.contains_key(key) {
        root_obj.insert(key.to_owned(), Value::Object(Map::new()));
    }
    let servers = root_obj
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .ok_or_else(|| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("原 JSON 配置中的 `{key}` 字段不是对象"),
            )
        })?;
    for name in removals {
        servers.remove(name);
    }
    for srv in upserts {
        servers.insert(
            srv.name.clone(),
            transport_to_json(&srv.transport, vscode_format),
        );
    }
    serde_json::to_string_pretty(&root).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 JSON 配置失败：{err}"),
        )
    })
}

/// 将变更无损应用到 Codex `config.toml`（保留原有注释、空行、其他表与键顺序）。
pub(crate) fn apply_codex_toml_mcp_changes(
    original: Option<&str>,
    upserts: &[&ManagedMcpServer],
    removals: &[String],
) -> AppResult<String> {
    let mut doc: DocumentMut = match original {
        Some(text) if !text.trim().is_empty() => text.parse().map_err(|_| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                "原 Codex config.toml 语法无效，已拒绝覆盖",
            )
        })?,
        _ => DocumentMut::new(),
    };
    if !upserts.is_empty() && !doc.contains_key("mcp_servers") {
        let mut tbl = Table::new();
        tbl.set_implicit(true);
        doc["mcp_servers"] = Item::Table(tbl);
    }
    if let Some(servers_item) = doc.get_mut("mcp_servers") {
        if let Some(servers_tbl) = servers_item.as_table_like_mut() {
            for name in removals {
                servers_tbl.remove(name);
            }
            for srv in upserts {
                servers_tbl.insert(
                    &srv.name,
                    Item::Table(transport_to_codex_table(&srv.transport)),
                );
            }
        } else if !upserts.is_empty() {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Codex config.toml 中的 `mcp_servers` 不是表",
            ));
        }
    }
    Ok(doc.to_string())
}

fn transport_to_codex_table(transport: &McpTransport) -> Table {
    let mut tbl = Table::new();
    match transport {
        McpTransport::Stdio { command, args, env } => {
            tbl["command"] = toml_edit::value(command.clone());
            if !args.is_empty() {
                let mut arr = Array::new();
                for arg in args {
                    arr.push(arg.clone());
                }
                tbl["args"] = toml_edit::value(arr);
            }
            if !env.is_empty() {
                let mut env_tbl = Table::new();
                for (k, v) in env {
                    env_tbl[k.as_str()] = toml_edit::value(v.clone());
                }
                tbl["env"] = Item::Table(env_tbl);
            }
        }
        McpTransport::Http { url, headers } => {
            tbl["url"] = toml_edit::value(url.clone());
            if !headers.is_empty() {
                let mut h_tbl = Table::new();
                for (k, v) in headers {
                    h_tbl[k.as_str()] = toml_edit::value(v.clone());
                }
                tbl["http_headers"] = Item::Table(h_tbl);
            }
        }
    }
    tbl
}
