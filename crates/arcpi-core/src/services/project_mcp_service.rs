//! 项目级 `.mcp.json` 摘要审批服务（参考 Kettu `project-mcp.ts`）。
//! 按「规范化项目路径 + 服务名 + 内容摘要」记录用户允许/跳过决议；
//! 仓库修改 command/args/url/env/headers 中任意字段后摘要变化，自动回退为待审批。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use arcpi_contract::{
    AppError, AppErrorCode, AppResult, ProjectMcpDecision, ProjectMcpItem, ProjectMcpReport,
};
use serde::{Deserialize, Serialize};

use super::mcp_config_io::{
    atomic_write_text, mcp_transport_digest, read_discovered_from_source, McpConfigFormat,
    McpConfigSource,
};
use super::now_unix_ms;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ProjectMcpRecordedDecision {
    digest: String,
    allowed: bool,
    #[serde(default)]
    updated_at_ms: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct ProjectMcpDecisionsFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    folders: BTreeMap<String, BTreeMap<String, ProjectMcpRecordedDecision>>,
}

fn default_version() -> u32 {
    1
}

fn decisions_path(ext_root: &Path) -> PathBuf {
    ext_root.join("project-mcp-decisions.json")
}

/// 统一规范化项目目录路径作为审批记录键。
pub fn normalize_project_folder_key(project_cwd: &Path) -> String {
    let raw = project_cwd.to_string_lossy().replace('\\', "/");
    let trimmed = raw.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_owned()
    }
}

fn load_decisions(ext_root: &Path) -> AppResult<ProjectMcpDecisionsFile> {
    let path = decisions_path(ext_root);
    if !path.is_file() {
        return Ok(ProjectMcpDecisionsFile {
            version: 1,
            folders: BTreeMap::new(),
        });
    }
    let text = fs::read_to_string(&path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取项目 MCP 审批记录失败：{err}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("解析项目 MCP 审批记录失败：{err}"),
        )
    })
}

fn save_decisions(ext_root: &Path, data: &ProjectMcpDecisionsFile) -> AppResult<()> {
    let text = serde_json::to_string_pretty(data).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化项目 MCP 审批记录失败：{err}"),
        )
    })?;
    atomic_write_text(&decisions_path(ext_root), &text)
}

/// 读取当前项目的 `.mcp.json` 并按内容摘要匹配用户审批状态；不存在 `.mcp.json` 返回 `Ok(None)`。
pub fn load_project_mcp_report(
    ext_root: &Path,
    project_cwd: &Path,
) -> AppResult<Option<ProjectMcpReport>> {
    let cfg_path = project_cwd.join(".mcp.json");
    if !cfg_path.is_file() {
        return Ok(None);
    }
    let source = McpConfigSource {
        source_app: "项目 .mcp.json".to_owned(),
        path: cfg_path.clone(),
        format: McpConfigFormat::StandardJson,
        claude_project_cwd: None,
    };
    let (entries, _warnings) = read_discovered_from_source(&source, &[]);
    if entries.is_empty() {
        return Ok(None);
    }

    let file = load_decisions(ext_root)?;
    let key = normalize_project_folder_key(project_cwd);
    let recorded_map = file.folders.get(&key);

    let items = entries
        .into_iter()
        .map(|entry| {
            let digest = mcp_transport_digest(&entry.transport);
            let decision = match recorded_map.and_then(|m| m.get(&entry.name)) {
                Some(rec) if rec.digest == digest => {
                    if rec.allowed {
                        ProjectMcpDecision::Allowed
                    } else {
                        ProjectMcpDecision::Skipped
                    }
                }
                _ => ProjectMcpDecision::Pending,
            };
            ProjectMcpItem {
                name: entry.name,
                digest,
                transport: entry.transport,
                decision,
            }
        })
        .collect();

    Ok(Some(ProjectMcpReport {
        project_cwd: project_cwd.to_string_lossy().into_owned(),
        config_path: cfg_path.to_string_lossy().into_owned(),
        items,
    }))
}

/// 保存单条项目 `.mcp.json` 服务的允许/跳过审批决策（绑定当前内容摘要）。
pub fn set_project_mcp_decision(
    ext_root: &Path,
    project_cwd: &Path,
    server_name: &str,
    digest: &str,
    allowed: bool,
) -> AppResult<()> {
    let name = server_name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "项目 MCP 服务名称不能为空",
        ));
    }
    let mut file = load_decisions(ext_root)?;
    let key = normalize_project_folder_key(project_cwd);
    let folder = file.folders.entry(key).or_default();
    folder.insert(
        name.to_owned(),
        ProjectMcpRecordedDecision {
            digest: digest.to_owned(),
            allowed,
            updated_at_ms: now_unix_ms(),
        },
    );
    save_decisions(ext_root, &file)
}

/// 清空指定项目的全部 `.mcp.json` 审批记录，全部回到待审批态。
pub fn reset_project_mcp_decisions(ext_root: &Path, project_cwd: &Path) -> AppResult<()> {
    let mut file = load_decisions(ext_root)?;
    let key = normalize_project_folder_key(project_cwd);
    if file.folders.remove(&key).is_some() {
        save_decisions(ext_root, &file)?;
    }
    Ok(())
}
