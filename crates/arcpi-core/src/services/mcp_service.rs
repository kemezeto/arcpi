//! MCP 托管库 CRUD、多源发现与账本防覆盖同步服务（ADR-027）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use arcpi_contract::{
    AgentMcpSyncStatus, AppError, AppErrorCode, AppResult, DiscoveredMcpServer,
    ExtensionAgentTarget, ManagedMcpServer, McpOverview, McpTargetScope, McpTransport,
};
use serde::{Deserialize, Serialize};

use super::mcp_config_io::{
    agent_mcp_config_path, apply_codex_toml_mcp_changes, apply_json_mcp_changes, atomic_write_text,
    build_mcp_discovery_sources, mcp_transport_digest, parse_mcp_json_snippet,
    read_discovered_from_source, read_existing_digests, McpConfigFormat,
};
use super::now_unix_ms;

const MAX_BACKUPS_PER_AGENT: usize = 10;

/// 返回默认 ArcPi 拓展托管目录（`%LOCALAPPDATA%\ArcPi\extensions`）。
pub fn default_extensions_root() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ArcPi")
        .join("extensions")
}

/// 返回默认用户主目录（`USERPROFILE` / `HOME`）。
pub fn default_home_dir() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct McpLibraryFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    servers: Vec<ManagedMcpServer>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct McpSyncAgentLedger {
    #[serde(default)]
    enabled: bool,
    /// ArcPi 写入的条目映射：server_name -> content_digest。
    #[serde(default)]
    entries: BTreeMap<String, String>,
    #[serde(default)]
    skipped_conflicts: Vec<String>,
    #[serde(default)]
    last_synced_at_ms: Option<i64>,
    #[serde(default)]
    last_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct McpSyncLedgerFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    agents: BTreeMap<String, McpSyncAgentLedger>,
}

fn default_version() -> u32 {
    1
}

fn library_path(ext_root: &Path) -> PathBuf {
    ext_root.join("mcp.json")
}

fn ledger_path(ext_root: &Path) -> PathBuf {
    ext_root.join("mcp-sync-ledger.json")
}

fn backup_dir(ext_root: &Path) -> PathBuf {
    ext_root.join("backups")
}

fn load_library(ext_root: &Path) -> AppResult<McpLibraryFile> {
    let path = library_path(ext_root);
    if !path.is_file() {
        return Ok(McpLibraryFile {
            version: 1,
            servers: Vec::new(),
        });
    }
    let text = fs::read_to_string(&path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 MCP 托管库失败：{err}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("解析 MCP 托管库失败：{err}"),
        )
    })
}

fn save_library(ext_root: &Path, lib: &McpLibraryFile) -> AppResult<()> {
    let text = serde_json::to_string_pretty(lib).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 MCP 托管库失败：{err}"),
        )
    })?;
    atomic_write_text(&library_path(ext_root), &text)
}

fn load_ledger(ext_root: &Path) -> AppResult<McpSyncLedgerFile> {
    let path = ledger_path(ext_root);
    if !path.is_file() {
        return Ok(McpSyncLedgerFile {
            version: 1,
            agents: BTreeMap::new(),
        });
    }
    let text = fs::read_to_string(&path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 MCP 同步账本失败：{err}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("解析 MCP 同步账本失败：{err}"),
        )
    })
}

fn save_ledger(ext_root: &Path, ledger: &McpSyncLedgerFile) -> AppResult<()> {
    let text = serde_json::to_string_pretty(ledger).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 MCP 同步账本失败：{err}"),
        )
    })?;
    atomic_write_text(&ledger_path(ext_root), &text)
}

fn generate_mcp_id(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let ts = now_unix_ms();
    format!("mcp-{slug}-{ts}")
}

/// 校验 MCP 服务名称与传输配置（禁止输出密钥明文）。
pub fn validate_mcp_server(name: &str, transport: &McpTransport) -> AppResult<()> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "MCP 服务名称长度须在 1～64 之间",
        ));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace() || ch == '/' || ch == '\\')
    {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "MCP 服务名称不能包含空白、控制字符或路径分隔符",
        ));
    }
    match transport {
        McpTransport::Stdio { command, .. } => {
            if command.trim().is_empty() {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "stdio 传输的 command 不能为空",
                ));
            }
        }
        McpTransport::Http { url, .. } => {
            let u = url.trim();
            if !(u.starts_with("http://") || u.starts_with("https://")) {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "http 传输的 URL 必须以 http:// 或 https:// 开头",
                ));
            }
        }
    }
    Ok(())
}

/// 聚合加载 MCP 托管库、外部发现列表与各 Agent 同步状态。
pub fn load_mcp_overview(
    ext_root: &Path,
    home_dir: &Path,
    project_cwd: Option<&Path>,
) -> AppResult<McpOverview> {
    let lib = load_library(ext_root)?;
    let ledger = load_ledger(ext_root)?;
    let managed_names: Vec<String> = lib.servers.iter().map(|s| s.name.clone()).collect();
    let mut discovered = Vec::new();
    let mut warnings = Vec::new();

    for source in build_mcp_discovery_sources(home_dir, project_cwd) {
        let (items, mut w) = read_discovered_from_source(&source, &managed_names);
        discovered.extend(items);
        warnings.append(&mut w);
    }

    let sync_statuses = ExtensionAgentTarget::ALL
        .iter()
        .map(|&agent| {
            let (cfg_path, _) = agent_mcp_config_path(home_dir, agent);
            let entry = ledger.agents.get(agent.as_key());
            AgentMcpSyncStatus {
                agent,
                enabled: entry.is_some_and(|e| e.enabled),
                config_path: cfg_path.to_string_lossy().into_owned(),
                synced_names: entry
                    .map(|e| e.entries.keys().cloned().collect())
                    .unwrap_or_default(),
                skipped_conflicts: entry
                    .map(|e| e.skipped_conflicts.clone())
                    .unwrap_or_default(),
                last_synced_at_ms: entry.and_then(|e| e.last_synced_at_ms),
                last_error: entry.and_then(|e| e.last_error.clone()),
            }
        })
        .collect();

    Ok(McpOverview {
        servers: lib.servers,
        discovered,
        sync_statuses,
        discovery_warnings: warnings,
    })
}

/// 新增或更新托管 MCP 服务（按 `id` 匹配；若 `id` 为空则自动生成）。
pub fn upsert_managed_mcp(
    ext_root: &Path,
    mut server: ManagedMcpServer,
) -> AppResult<ManagedMcpServer> {
    server.name = server.name.trim().to_owned();
    validate_mcp_server(&server.name, &server.transport)?;
    server.updated_at_ms = now_unix_ms();

    let mut lib = load_library(ext_root)?;
    if server.id.trim().is_empty() {
        if let Some(existing) = lib
            .servers
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&server.name))
        {
            server.id = existing.id.clone();
        } else {
            server.id = generate_mcp_id(&server.name);
        }
    }
    if let Some(pos) = lib.servers.iter().position(|s| s.id == server.id) {
        lib.servers[pos] = server.clone();
    } else {
        if lib
            .servers
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&server.name))
        {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("已存在同名 MCP 服务：{}", server.name),
            ));
        }
        lib.servers.push(server.clone());
    }
    save_library(ext_root, &lib)?;
    Ok(server)
}

/// 删除指定托管 MCP 服务。
pub fn delete_managed_mcp(ext_root: &Path, id: &str) -> AppResult<bool> {
    let mut lib = load_library(ext_root)?;
    let before = lib.servers.len();
    lib.servers.retain(|s| s.id != id);
    let removed = lib.servers.len() < before;
    if removed {
        save_library(ext_root, &lib)?;
    }
    Ok(removed)
}

/// 切换托管 MCP 启用状态。
pub fn set_managed_mcp_enabled(ext_root: &Path, id: &str, enabled: bool) -> AppResult<()> {
    let mut lib = load_library(ext_root)?;
    let Some(srv) = lib.servers.iter_mut().find(|s| s.id == id) else {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("未找到 MCP 服务：{id}"),
        ));
    };
    srv.enabled = enabled;
    srv.updated_at_ms = now_unix_ms();
    save_library(ext_root, &lib)
}

/// 更新托管 MCP 可用 Agent 范围。
pub fn set_managed_mcp_scope(ext_root: &Path, id: &str, scope: McpTargetScope) -> AppResult<()> {
    let mut lib = load_library(ext_root)?;
    let Some(srv) = lib.servers.iter_mut().find(|s| s.id == id) else {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("未找到 MCP 服务：{id}"),
        ));
    };
    srv.scope = scope;
    srv.updated_at_ms = now_unix_ms();
    save_library(ext_root, &lib)
}

/// 从粘贴的 JSON 片段批量导入到托管库（同名称覆盖更新，保留既有 id）。
pub fn import_mcp_from_json(
    ext_root: &Path,
    raw_json: &str,
    source_label: &str,
) -> AppResult<Vec<ManagedMcpServer>> {
    let (items, warnings) = parse_mcp_json_snippet(raw_json);
    if items.is_empty() {
        let detail = if warnings.is_empty() {
            "未解析出有效 MCP 服务".to_owned()
        } else {
            warnings.join("；")
        };
        return Err(AppError::new(AppErrorCode::AdapterProtocolError, detail));
    }
    let mut imported = Vec::new();
    for (name, transport) in items {
        let srv = ManagedMcpServer {
            id: String::new(),
            name,
            enabled: true,
            transport,
            scope: McpTargetScope::All,
            source_label: Some(source_label.to_owned()),
            updated_at_ms: now_unix_ms(),
        };
        imported.push(upsert_managed_mcp(ext_root, srv)?);
    }
    Ok(imported)
}

/// 一键导入外部发现的 MCP 服务。
pub fn import_discovered_mcp(
    ext_root: &Path,
    discovered: &DiscoveredMcpServer,
) -> AppResult<ManagedMcpServer> {
    let srv = ManagedMcpServer {
        id: String::new(),
        name: discovered.name.clone(),
        enabled: true,
        transport: discovered.transport.clone(),
        scope: McpTargetScope::All,
        source_label: Some(discovered.source_app.clone()),
        updated_at_ms: now_unix_ms(),
    };
    upsert_managed_mcp(ext_root, srv)
}

fn backup_config_file(
    ext_root: &Path,
    agent: ExtensionAgentTarget,
    cfg_path: &Path,
) -> AppResult<()> {
    if !cfg_path.is_file() {
        return Ok(());
    }
    let content = fs::read_to_string(cfg_path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("备份配置文件失败 ({}): {err}", cfg_path.display()),
        )
    })?;
    let dir = backup_dir(ext_root);
    fs::create_dir_all(&dir).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("创建备份目录失败：{err}"),
        )
    })?;
    let prefix = format!("mcp-{}-", agent.as_key());
    let ts = now_unix_ms();
    let dest = dir.join(format!("{prefix}{ts}.bak"));
    fs::write(&dest, content).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("写入备份文件失败：{err}"),
        )
    })?;

    // 仅保留最近 MAX_BACKUPS_PER_AGENT 份
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|s| s.starts_with(&prefix) && s.ends_with(".bak"))
            })
            .collect();
        files.sort();
        if files.len() > MAX_BACKUPS_PER_AGENT {
            let remove_count = files.len() - MAX_BACKUPS_PER_AGENT;
            for old in files.into_iter().take(remove_count) {
                let _ = fs::remove_file(old);
            }
        }
    }
    Ok(())
}

/// 切换指定 Agent 的 MCP 受管同步开关并立即执行防覆盖同步/撤回。
pub fn set_agent_mcp_sync(
    ext_root: &Path,
    home_dir: &Path,
    agent: ExtensionAgentTarget,
    enabled: bool,
) -> AppResult<AgentMcpSyncStatus> {
    set_agent_mcp_sync_with_overrides(ext_root, home_dir, agent, enabled, &BTreeMap::new())
}

/// 切换指定 Agent 的 MCP 受管同步开关，并应用本地 OAuth 代理传输覆盖映射。
pub fn set_agent_mcp_sync_with_overrides(
    ext_root: &Path,
    home_dir: &Path,
    agent: ExtensionAgentTarget,
    enabled: bool,
    overrides: &BTreeMap<String, McpTransport>,
) -> AppResult<AgentMcpSyncStatus> {
    let lib = load_library(ext_root)?;
    let mut ledger = load_ledger(ext_root)?;
    let status = sync_single_agent(
        ext_root,
        home_dir,
        agent,
        enabled,
        &lib.servers,
        overrides,
        &mut ledger,
    );
    save_ledger(ext_root, &ledger)?;
    Ok(status)
}

/// 重新同步所有已开启 MCP 同步的 Agent（在托管库增删改后调用）。
pub fn sync_all_enabled_mcp_agents(
    ext_root: &Path,
    home_dir: &Path,
) -> AppResult<Vec<AgentMcpSyncStatus>> {
    sync_all_enabled_mcp_agents_with_overrides(ext_root, home_dir, &BTreeMap::new())
}

/// 重新同步所有已开启 MCP 同步的 Agent，并应用本地 OAuth 代理传输覆盖映射。
pub fn sync_all_enabled_mcp_agents_with_overrides(
    ext_root: &Path,
    home_dir: &Path,
    overrides: &BTreeMap<String, McpTransport>,
) -> AppResult<Vec<AgentMcpSyncStatus>> {
    let lib = load_library(ext_root)?;
    let mut ledger = load_ledger(ext_root)?;
    let mut statuses = Vec::new();
    for agent in ExtensionAgentTarget::ALL {
        let enabled = ledger.agents.get(agent.as_key()).is_some_and(|e| e.enabled);
        if enabled {
            let st = sync_single_agent(
                ext_root,
                home_dir,
                agent,
                true,
                &lib.servers,
                overrides,
                &mut ledger,
            );
            statuses.push(st);
        }
    }
    save_ledger(ext_root, &ledger)?;
    Ok(statuses)
}

fn sync_single_agent(
    ext_root: &Path,
    home_dir: &Path,
    agent: ExtensionAgentTarget,
    enabled: bool,
    servers: &[ManagedMcpServer],
    overrides: &BTreeMap<String, McpTransport>,
    ledger: &mut McpSyncLedgerFile,
) -> AgentMcpSyncStatus {
    let (cfg_path, format) = agent_mcp_config_path(home_dir, agent);
    let agent_ledger = ledger.agents.entry(agent.as_key().to_owned()).or_default();
    agent_ledger.enabled = enabled;

    let effective_servers: Vec<ManagedMcpServer> = servers
        .iter()
        .map(|s| match overrides.get(&s.id) {
            Some(ov) => ManagedMcpServer {
                transport: ov.clone(),
                ..s.clone()
            },
            None => s.clone(),
        })
        .collect();

    let result = apply_agent_mcp_sync(
        ext_root,
        agent,
        &cfg_path,
        format,
        enabled,
        &effective_servers,
        agent_ledger,
    );
    match result {
        Ok(()) => {
            agent_ledger.last_synced_at_ms = Some(now_unix_ms());
            agent_ledger.last_error = None;
        }
        Err(err) => {
            agent_ledger.last_error = Some(err.message);
        }
    }

    AgentMcpSyncStatus {
        agent,
        enabled: agent_ledger.enabled,
        config_path: cfg_path.to_string_lossy().into_owned(),
        synced_names: agent_ledger.entries.keys().cloned().collect(),
        skipped_conflicts: agent_ledger.skipped_conflicts.clone(),
        last_synced_at_ms: agent_ledger.last_synced_at_ms,
        last_error: agent_ledger.last_error.clone(),
    }
}

fn apply_agent_mcp_sync(
    ext_root: &Path,
    agent: ExtensionAgentTarget,
    cfg_path: &Path,
    format: McpConfigFormat,
    enabled: bool,
    servers: &[ManagedMcpServer],
    agent_ledger: &mut McpSyncAgentLedger,
) -> AppResult<()> {
    let existing = read_existing_digests(cfg_path, format)?;
    let desired: Vec<&ManagedMcpServer> = if enabled {
        servers
            .iter()
            .filter(|s| s.enabled && s.scope.includes(agent))
            .collect()
    } else {
        Vec::new()
    };

    let mut upserts: Vec<&ManagedMcpServer> = Vec::new();
    let mut removals: Vec<String> = Vec::new();
    let mut next_entries: BTreeMap<String, String> = BTreeMap::new();
    let mut skipped_conflicts: Vec<String> = Vec::new();

    // 1. 计算待移除条目（只在账本内且内容未被用户手工改写时移除）
    for (name, recorded_digest) in &agent_ledger.entries {
        let still_desired = desired.iter().any(|s| &s.name == name);
        if still_desired {
            continue;
        }
        match existing.get(name) {
            Some(cur_digest) if cur_digest == recorded_digest => {
                removals.push(name.clone());
            }
            Some(_) => {
                // 用户手工改写过，保留文件条目并从受管集合脱钩
                skipped_conflicts.push(name.clone());
            }
            None => {}
        }
    }

    // 2. 计算待写入/更新条目
    for srv in &desired {
        let target_digest = mcp_transport_digest(&srv.transport);
        match (existing.get(&srv.name), agent_ledger.entries.get(&srv.name)) {
            // 文件中不存在：安全写入
            (None, _) => {
                upserts.push(*srv);
                next_entries.insert(srv.name.clone(), target_digest);
            }
            // 文件中存在且与账本完全一致：无漂移，按需更新或保留
            (Some(cur), Some(recorded)) if cur == recorded => {
                if cur != &target_digest {
                    upserts.push(*srv);
                }
                next_entries.insert(srv.name.clone(), target_digest);
            }
            // 文件中存在，但不在账本内或已被用户手工改写：跳过防覆盖
            (Some(_), _) => {
                skipped_conflicts.push(srv.name.clone());
            }
        }
    }

    if !upserts.is_empty() || !removals.is_empty() {
        let original = if cfg_path.is_file() {
            Some(fs::read_to_string(cfg_path).map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("读取原配置文件失败：{err}"),
                )
            })?)
        } else {
            None
        };
        let rendered = match format {
            McpConfigFormat::StandardJson => {
                apply_json_mcp_changes(original.as_deref(), false, &upserts, &removals)?
            }
            McpConfigFormat::VsCodeJson => {
                apply_json_mcp_changes(original.as_deref(), true, &upserts, &removals)?
            }
            McpConfigFormat::CodexToml => {
                apply_codex_toml_mcp_changes(original.as_deref(), &upserts, &removals)?
            }
        };
        backup_config_file(ext_root, agent, cfg_path)?;
        atomic_write_text(cfg_path, &rendered)?;
    }

    skipped_conflicts.sort();
    skipped_conflicts.dedup();
    agent_ledger.entries = next_entries;
    agent_ledger.skipped_conflicts = skipped_conflicts;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_with_overrides_writes_proxy_url_and_reverts_when_cleared() {
        let base = std::env::temp_dir().join(format!("arcpi-mcp-override-test-{}", now_unix_ms()));
        let ext_root = base.join("ext");
        let home_dir = base.join("home");
        fs::create_dir_all(&home_dir).unwrap();

        let saved = upsert_managed_mcp(
            &ext_root,
            ManagedMcpServer {
                id: String::new(),
                name: "notion".to_owned(),
                enabled: true,
                transport: McpTransport::Http {
                    url: "https://mcp.notion.com/mcp".to_owned(),
                    headers: BTreeMap::new(),
                },
                scope: McpTargetScope::All,
                source_label: None,
                updated_at_ms: 0,
            },
        )
        .unwrap();

        let mut overrides = BTreeMap::new();
        overrides.insert(
            saved.id.clone(),
            McpTransport::Http {
                url: format!("http://127.0.0.1:45678/mcp/{}", saved.id),
                headers: BTreeMap::from([(
                    "Authorization".to_owned(),
                    "Bearer local-proxy-tok".to_owned(),
                )]),
            },
        );

        let st = set_agent_mcp_sync_with_overrides(
            &ext_root,
            &home_dir,
            ExtensionAgentTarget::Claude,
            true,
            &overrides,
        )
        .unwrap();
        assert!(st.last_error.is_none());
        let written = fs::read_to_string(&st.config_path).unwrap();
        assert!(written.contains("http://127.0.0.1:45678/mcp/"));
        assert!(written.contains("local-proxy-tok"));
        assert!(!written.contains("https://mcp.notion.com/mcp"));

        // Clear override -> restores direct URL
        sync_all_enabled_mcp_agents_with_overrides(&ext_root, &home_dir, &BTreeMap::new()).unwrap();
        let reverted = fs::read_to_string(&st.config_path).unwrap();
        assert!(reverted.contains("https://mcp.notion.com/mcp"));
        assert!(!reverted.contains("local-proxy-tok"));

        let _ = fs::remove_dir_all(&base);
    }
}
