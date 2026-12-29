//! Skill 托管库 CRUD、多源发现与账本防覆盖同步服务（ADR-027）。

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use arcpi_contract::{
    AgentSkillSyncStatus, AppError, AppErrorCode, AppResult, DiscoveredSkill, ExtensionAgentTarget,
    ManagedSkill, McpTargetScope, SkillOverview,
};
use serde::{Deserialize, Serialize};

use super::mcp_config_io::atomic_write_text;
use super::now_unix_ms;
use super::skill_frontmatter::{parse_skill_frontmatter, validate_skill_name};

const MAX_SKILL_FILES: usize = 500;
const MAX_SKILL_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MANAGED_MARKER_FILE: &str = ".arcpi-managed";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkillLibraryFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    skills: Vec<ManagedSkill>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum SkillSyncMode {
    Symlink,
    ManagedCopy,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SkillSyncRecord {
    skill_id: String,
    mode: SkillSyncMode,
    target_dir: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkillSyncAgentLedger {
    #[serde(default)]
    enabled: bool,
    /// skill_name -> 同步记录。
    #[serde(default)]
    links: BTreeMap<String, SkillSyncRecord>,
    #[serde(default)]
    skipped_conflicts: Vec<String>,
    #[serde(default)]
    last_synced_at_ms: Option<i64>,
    #[serde(default)]
    last_error: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct SkillSyncLedgerFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    agents: BTreeMap<String, SkillSyncAgentLedger>,
}

fn default_version() -> u32 {
    1
}

fn index_path(ext_root: &Path) -> PathBuf {
    ext_root.join("skills.json")
}

fn ledger_path(ext_root: &Path) -> PathBuf {
    ext_root.join("skill-sync-ledger.json")
}

fn skills_store_dir(ext_root: &Path) -> PathBuf {
    ext_root.join("skills")
}

/// 获取指定 Agent 的用户级 Skills 目录。
pub fn agent_skill_dir(home_dir: &Path, agent: ExtensionAgentTarget) -> PathBuf {
    match agent {
        ExtensionAgentTarget::Claude => home_dir.join(".claude").join("skills"),
        ExtensionAgentTarget::Codex => home_dir.join(".agents").join("skills"),
        ExtensionAgentTarget::Pi => home_dir.join(".pi").join("agent").join("skills"),
    }
}

fn build_skill_discovery_dirs(
    home_dir: &Path,
    project_cwd: Option<&Path>,
) -> Vec<(String, PathBuf)> {
    let mut dirs = vec![
        (
            "Claude Code".to_owned(),
            agent_skill_dir(home_dir, ExtensionAgentTarget::Claude),
        ),
        (
            "Codex".to_owned(),
            agent_skill_dir(home_dir, ExtensionAgentTarget::Codex),
        ),
        (
            "Pi".to_owned(),
            agent_skill_dir(home_dir, ExtensionAgentTarget::Pi),
        ),
    ];
    if let Some(cwd) = project_cwd {
        dirs.push(("项目 Claude".to_owned(), cwd.join(".claude").join("skills")));
        dirs.push(("项目 Codex".to_owned(), cwd.join(".agents").join("skills")));
    }
    dirs
}

fn load_library(ext_root: &Path) -> AppResult<SkillLibraryFile> {
    let path = index_path(ext_root);
    if !path.is_file() {
        return Ok(SkillLibraryFile {
            version: 1,
            skills: Vec::new(),
        });
    }
    let text = fs::read_to_string(&path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 Skills 索引失败：{err}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("解析 Skills 索引失败：{err}"),
        )
    })
}

fn save_library(ext_root: &Path, lib: &SkillLibraryFile) -> AppResult<()> {
    let text = serde_json::to_string_pretty(lib).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 Skills 索引失败：{err}"),
        )
    })?;
    atomic_write_text(&index_path(ext_root), &text)
}

fn load_ledger(ext_root: &Path) -> AppResult<SkillSyncLedgerFile> {
    let path = ledger_path(ext_root);
    if !path.is_file() {
        return Ok(SkillSyncLedgerFile {
            version: 1,
            agents: BTreeMap::new(),
        });
    }
    let text = fs::read_to_string(&path).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 Skills 同步账本失败：{err}"),
        )
    })?;
    serde_json::from_str(&text).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("解析 Skills 同步账本失败：{err}"),
        )
    })
}

fn save_ledger(ext_root: &Path, ledger: &SkillSyncLedgerFile) -> AppResult<()> {
    let text = serde_json::to_string_pretty(ledger).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("序列化 Skills 同步账本失败：{err}"),
        )
    })?;
    atomic_write_text(&ledger_path(ext_root), &text)
}

fn count_skill_files(dir: &Path) -> usize {
    let mut count = 0;
    let Ok(rd) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in rd.filter_map(Result::ok) {
        let name = entry.file_name();
        if name == ".git" || name == "node_modules" || name == MANAGED_MARKER_FILE {
            continue;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            count += count_skill_files(&entry.path());
        } else if ft.is_file() {
            count += 1;
        }
    }
    count
}

/// 聚合加载 Skill 托管库、外部发现列表与各 Agent 同步状态。
pub fn load_skill_overview(
    ext_root: &Path,
    home_dir: &Path,
    project_cwd: Option<&Path>,
) -> AppResult<SkillOverview> {
    let mut lib = load_library(ext_root)?;
    let ledger = load_ledger(ext_root)?;

    // 刷新元数据中的实时描述与文件数（便于用户在快速预览编辑 SKILL.md 后同步显示）
    for skill in &mut lib.skills {
        let md_path = Path::new(&skill.skill_md_path);
        if let Ok(md) = fs::read_to_string(md_path) {
            let fm = parse_skill_frontmatter(&md);
            if let Some(desc) = fm.description {
                skill.description = desc;
            }
            skill.allowed_tools = fm.allowed_tools;
            skill.license = fm.license;
        }
        skill.file_count = count_skill_files(Path::new(&skill.skill_dir));
    }

    let managed_names: Vec<String> = lib.skills.iter().map(|s| s.name.clone()).collect();
    let mut discovered = Vec::new();
    let mut warnings = Vec::new();

    for (source_app, dir) in build_skill_discovery_dirs(home_dir, project_cwd) {
        if !dir.is_dir() {
            continue;
        }
        let rd = match fs::read_dir(&dir) {
            Ok(r) => r,
            Err(err) => {
                warnings.push(format!("无法扫描 {source_app} Skills 目录：{err}"));
                continue;
            }
        };
        for entry in rd.filter_map(Result::ok) {
            let path = entry.path();
            let md_path = path.join("SKILL.md");
            if !path.is_dir() || !md_path.is_file() {
                continue;
            }
            // 跳过 ArcPi 自身同步产生的受管目录或软链
            if path.join(MANAGED_MARKER_FILE).is_file() {
                continue;
            }
            if let Ok(meta) = fs::symlink_metadata(&path) {
                if meta.file_type().is_symlink() {
                    if let Ok(target) = fs::read_link(&path) {
                        if target.starts_with(skills_store_dir(ext_root)) {
                            continue;
                        }
                    }
                }
            }
            let dir_name = entry.file_name().to_string_lossy().into_owned();
            let md_text = fs::read_to_string(&md_path).unwrap_or_default();
            let fm = parse_skill_frontmatter(&md_text);
            let name = fm.name.unwrap_or(dir_name);
            let already_managed = managed_names.iter().any(|m| m.eq_ignore_ascii_case(&name));
            discovered.push(DiscoveredSkill {
                name,
                description: fm.description.unwrap_or_default(),
                source_app: source_app.clone(),
                skill_dir: path.to_string_lossy().into_owned(),
                skill_md_path: md_path.to_string_lossy().into_owned(),
                already_managed,
            });
        }
    }

    let sync_statuses = ExtensionAgentTarget::ALL
        .iter()
        .map(|&agent| {
            let target_dir = agent_skill_dir(home_dir, agent);
            let entry = ledger.agents.get(agent.as_key());
            AgentSkillSyncStatus {
                agent,
                enabled: entry.is_some_and(|e| e.enabled),
                target_dir: target_dir.to_string_lossy().into_owned(),
                synced_names: entry
                    .map(|e| e.links.keys().cloned().collect())
                    .unwrap_or_default(),
                skipped_conflicts: entry
                    .map(|e| e.skipped_conflicts.clone())
                    .unwrap_or_default(),
                last_synced_at_ms: entry.and_then(|e| e.last_synced_at_ms),
                last_error: entry.and_then(|e| e.last_error.clone()),
            }
        })
        .collect();

    Ok(SkillOverview {
        skills: lib.skills,
        discovered,
        sync_statuses,
        discovery_warnings: warnings,
    })
}

/// 在托管库创建空白 Skill（生成标准 `SKILL.md` 模板）。
pub fn create_blank_skill(
    ext_root: &Path,
    name: &str,
    description: &str,
) -> AppResult<ManagedSkill> {
    validate_skill_name(name)?;
    let mut lib = load_library(ext_root)?;
    if lib.skills.iter().any(|s| s.name.eq_ignore_ascii_case(name)) {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("已存在同名 Skill：{name}"),
        ));
    }
    let skill_dir = skills_store_dir(ext_root).join(name);
    fs::create_dir_all(&skill_dir).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("创建 Skill 目录失败：{err}"),
        )
    })?;
    let desc = description.trim();
    let md_content = format!(
        "---\nname: {name}\ndescription: {desc}\n---\n\n# {name}\n\n{desc}\n\n## 使用说明\n\n在此编写该 Skill 的工作流与约束。\n"
    );
    let md_path = skill_dir.join("SKILL.md");
    atomic_write_text(&md_path, &md_content)?;

    let skill = ManagedSkill {
        id: format!("skill-{name}-{}", now_unix_ms()),
        name: name.to_owned(),
        description: desc.to_owned(),
        enabled: true,
        scope: McpTargetScope::All,
        allowed_tools: Vec::new(),
        license: None,
        skill_dir: skill_dir.to_string_lossy().into_owned(),
        skill_md_path: md_path.to_string_lossy().into_owned(),
        file_count: 1,
        source_label: Some("本地新建".to_owned()),
        updated_at_ms: now_unix_ms(),
    };
    lib.skills.push(skill.clone());
    save_library(ext_root, &lib)?;
    Ok(skill)
}

/// 从本地文件夹安全导入 Skill 到托管库（跳过 `.git`/`node_modules` 与符号链接）。
pub fn import_skill_from_dir(
    ext_root: &Path,
    source_dir: &Path,
    source_label: &str,
) -> AppResult<ManagedSkill> {
    if !source_dir.is_dir() {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("Skill 目录不存在：{}", source_dir.display()),
        ));
    }
    let src_md = source_dir.join("SKILL.md");
    if !src_md.is_file() {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "所选目录缺少 SKILL.md 文件",
        ));
    }
    let md_text = fs::read_to_string(&src_md).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取 SKILL.md 失败：{err}"),
        )
    })?;
    let fm = parse_skill_frontmatter(&md_text);
    let fallback_name = source_dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("skill")
        .trim();
    let name = fm
        .name
        .as_deref()
        .unwrap_or(fallback_name)
        .trim()
        .to_owned();
    validate_skill_name(&name)?;

    let dest_dir = skills_store_dir(ext_root).join(&name);
    let mut lib = load_library(ext_root)?;
    if dest_dir.exists()
        && !lib
            .skills
            .iter()
            .any(|s| s.name.eq_ignore_ascii_case(&name))
    {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("托管目录已存在未登记的同名目录：{name}"),
        ));
    }

    let tmp_dir = skills_store_dir(ext_root).join(format!(".import-{name}-{}", now_unix_ms()));
    if tmp_dir.exists() {
        let _ = fs::remove_dir_all(&tmp_dir);
    }
    let mut file_count = 0usize;
    if let Err(err) = copy_dir_safe(source_dir, &tmp_dir, &mut file_count) {
        let _ = fs::remove_dir_all(&tmp_dir);
        return Err(err);
    }
    if dest_dir.exists() {
        fs::remove_dir_all(&dest_dir).map_err(|err| {
            let _ = fs::remove_dir_all(&tmp_dir);
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("更新托管 Skill 目录失败：{err}"),
            )
        })?;
    }
    fs::rename(&tmp_dir, &dest_dir).map_err(|err| {
        let _ = fs::remove_dir_all(&tmp_dir);
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("提交托管 Skill 目录失败：{err}"),
        )
    })?;

    let dest_md = dest_dir.join("SKILL.md");
    let now = now_unix_ms();
    let id = lib
        .skills
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&name))
        .map(|s| s.id.clone())
        .unwrap_or_else(|| format!("skill-{name}-{now}"));
    let skill = ManagedSkill {
        id: id.clone(),
        name,
        description: fm.description.unwrap_or_default(),
        enabled: true,
        scope: McpTargetScope::All,
        allowed_tools: fm.allowed_tools,
        license: fm.license,
        skill_dir: dest_dir.to_string_lossy().into_owned(),
        skill_md_path: dest_md.to_string_lossy().into_owned(),
        file_count,
        source_label: Some(source_label.to_owned()),
        updated_at_ms: now,
    };
    if let Some(pos) = lib.skills.iter().position(|s| s.id == id) {
        lib.skills[pos] = skill.clone();
    } else {
        lib.skills.push(skill.clone());
    }
    save_library(ext_root, &lib)?;
    Ok(skill)
}

fn copy_dir_safe(src: &Path, dst: &Path, file_count: &mut usize) -> AppResult<()> {
    fs::create_dir_all(dst).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("创建目标目录失败：{err}"),
        )
    })?;
    let rd = fs::read_dir(src).map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("读取源目录失败：{err}"),
        )
    })?;
    for entry in rd.filter_map(Result::ok) {
        let name = entry.file_name();
        if name == ".git" || name == "node_modules" || name == MANAGED_MARKER_FILE {
            continue;
        }
        let ft = entry.file_type().map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!("读取文件类型失败：{err}"),
            )
        })?;
        if ft.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&name);
        if ft.is_dir() {
            copy_dir_safe(&src_path, &dst_path, file_count)?;
        } else if ft.is_file() {
            *file_count += 1;
            if *file_count > MAX_SKILL_FILES {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    format!("Skill 文件数量超过上限（最多 {MAX_SKILL_FILES} 个）"),
                ));
            }
            let meta = fs::metadata(&src_path).map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("读取文件元数据失败：{err}"),
                )
            })?;
            if meta.len() > MAX_SKILL_FILE_BYTES {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    format!("单个 Skill 文件超过 2MB 上限：{}", name.to_string_lossy()),
                ));
            }
            fs::copy(&src_path, &dst_path).map_err(|err| {
                AppError::new(
                    AppErrorCode::DbWriteFailed,
                    format!("复制 Skill 文件失败：{err}"),
                )
            })?;
        }
    }
    Ok(())
}

/// 删除托管 Skill（同时清理托管目录与索引项）。
pub fn delete_managed_skill(ext_root: &Path, id: &str) -> AppResult<bool> {
    let mut lib = load_library(ext_root)?;
    let Some(pos) = lib.skills.iter().position(|s| s.id == id) else {
        return Ok(false);
    };
    let removed = lib.skills.remove(pos);
    let store_root = skills_store_dir(ext_root);
    let target = Path::new(&removed.skill_dir);
    if target.starts_with(&store_root) && target.is_dir() {
        let _ = fs::remove_dir_all(target);
    }
    save_library(ext_root, &lib)?;
    Ok(true)
}

/// 切换托管 Skill 启用状态。
pub fn set_managed_skill_enabled(ext_root: &Path, id: &str, enabled: bool) -> AppResult<()> {
    let mut lib = load_library(ext_root)?;
    let Some(skill) = lib.skills.iter_mut().find(|s| s.id == id) else {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("未找到 Skill：{id}"),
        ));
    };
    skill.enabled = enabled;
    skill.updated_at_ms = now_unix_ms();
    save_library(ext_root, &lib)
}

/// 更新托管 Skill 可用 Agent 范围。
pub fn set_managed_skill_scope(ext_root: &Path, id: &str, scope: McpTargetScope) -> AppResult<()> {
    let mut lib = load_library(ext_root)?;
    let Some(skill) = lib.skills.iter_mut().find(|s| s.id == id) else {
        return Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("未找到 Skill：{id}"),
        ));
    };
    skill.scope = scope;
    skill.updated_at_ms = now_unix_ms();
    save_library(ext_root, &lib)
}

/// 切换指定 Agent 的 Skill 受管同步开关并立即执行防覆盖同步/清理。
pub fn set_agent_skill_sync(
    ext_root: &Path,
    home_dir: &Path,
    agent: ExtensionAgentTarget,
    enabled: bool,
) -> AppResult<AgentSkillSyncStatus> {
    let lib = load_library(ext_root)?;
    let mut ledger = load_ledger(ext_root)?;
    let status = sync_single_agent(ext_root, home_dir, agent, enabled, &lib.skills, &mut ledger);
    save_ledger(ext_root, &ledger)?;
    Ok(status)
}

/// 重新同步所有已开启 Skill 同步的 Agent。
pub fn sync_all_enabled_skill_agents(
    ext_root: &Path,
    home_dir: &Path,
) -> AppResult<Vec<AgentSkillSyncStatus>> {
    let lib = load_library(ext_root)?;
    let mut ledger = load_ledger(ext_root)?;
    let mut statuses = Vec::new();
    for agent in ExtensionAgentTarget::ALL {
        let enabled = ledger.agents.get(agent.as_key()).is_some_and(|e| e.enabled);
        if enabled {
            let st = sync_single_agent(ext_root, home_dir, agent, true, &lib.skills, &mut ledger);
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
    skills: &[ManagedSkill],
    ledger: &mut SkillSyncLedgerFile,
) -> AgentSkillSyncStatus {
    let target_dir = agent_skill_dir(home_dir, agent);
    let agent_ledger = ledger.agents.entry(agent.as_key().to_owned()).or_default();
    agent_ledger.enabled = enabled;

    let result =
        apply_agent_skill_sync(ext_root, agent, &target_dir, enabled, skills, agent_ledger);
    match result {
        Ok(()) => {
            agent_ledger.last_synced_at_ms = Some(now_unix_ms());
            agent_ledger.last_error = None;
        }
        Err(err) => {
            agent_ledger.last_error = Some(err.message);
        }
    }

    AgentSkillSyncStatus {
        agent,
        enabled: agent_ledger.enabled,
        target_dir: target_dir.to_string_lossy().into_owned(),
        synced_names: agent_ledger.links.keys().cloned().collect(),
        skipped_conflicts: agent_ledger.skipped_conflicts.clone(),
        last_synced_at_ms: agent_ledger.last_synced_at_ms,
        last_error: agent_ledger.last_error.clone(),
    }
}

fn apply_agent_skill_sync(
    ext_root: &Path,
    agent: ExtensionAgentTarget,
    target_dir: &Path,
    enabled: bool,
    skills: &[ManagedSkill],
    agent_ledger: &mut SkillSyncAgentLedger,
) -> AppResult<()> {
    let store_root = skills_store_dir(ext_root);
    let desired: Vec<&ManagedSkill> = if enabled {
        skills
            .iter()
            .filter(|s| s.enabled && s.scope.includes(agent))
            .collect()
    } else {
        Vec::new()
    };

    let mut next_links: BTreeMap<String, SkillSyncRecord> = BTreeMap::new();
    let mut skipped_conflicts: Vec<String> = Vec::new();

    // 1. 清理不再需要的受管链接/副本（严格核验归属）
    for (name, rec) in &agent_ledger.links {
        if desired.iter().any(|s| &s.name == name) {
            continue;
        }
        let link_path = target_dir.join(name);
        if path_exists_any(&link_path) {
            if is_owned_skill_target(&link_path, rec, &store_root) {
                remove_owned_skill_target(&link_path, rec.mode)?;
            } else {
                skipped_conflicts.push(name.clone());
            }
        }
    }

    // 2. 创建或保留所需受管链接/副本
    if !desired.is_empty() {
        fs::create_dir_all(target_dir).map_err(|err| {
            AppError::new(
                AppErrorCode::DbWriteFailed,
                format!(
                    "创建 Agent Skills 目录失败 ({}): {err}",
                    target_dir.display()
                ),
            )
        })?;
    }

    for skill in &desired {
        let src_dir = Path::new(&skill.skill_dir);
        if !src_dir.is_dir() {
            continue;
        }
        let dest_path = target_dir.join(&skill.name);
        if path_exists_any(&dest_path) {
            if let Some(rec) = agent_ledger.links.get(&skill.name) {
                if is_owned_skill_target(&dest_path, rec, &store_root) {
                    next_links.insert(skill.name.clone(), rec.clone());
                    continue;
                }
            }
            // 用户自有同名目录或被替换，绝不覆盖
            skipped_conflicts.push(skill.name.clone());
            continue;
        }
        let mode = create_skill_link_or_copy(src_dir, &dest_path, &skill.id)?;
        next_links.insert(
            skill.name.clone(),
            SkillSyncRecord {
                skill_id: skill.id.clone(),
                mode,
                target_dir: skill.skill_dir.clone(),
            },
        );
    }

    skipped_conflicts.sort();
    skipped_conflicts.dedup();
    agent_ledger.links = next_links;
    agent_ledger.skipped_conflicts = skipped_conflicts;
    Ok(())
}

fn path_exists_any(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

fn is_owned_skill_target(link_path: &Path, rec: &SkillSyncRecord, store_root: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(link_path) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        if let Ok(target) = fs::read_link(link_path) {
            return target.starts_with(store_root) || target == Path::new(&rec.target_dir);
        }
        return false;
    }
    if rec.mode == SkillSyncMode::ManagedCopy && meta.is_dir() {
        let marker = link_path.join(MANAGED_MARKER_FILE);
        if let Ok(content) = fs::read_to_string(marker) {
            return content.trim() == rec.skill_id;
        }
    }
    false
}

fn remove_owned_skill_target(link_path: &Path, mode: SkillSyncMode) -> AppResult<()> {
    let res = match mode {
        SkillSyncMode::Symlink => {
            #[cfg(windows)]
            {
                fs::remove_dir(link_path).or_else(|_| fs::remove_file(link_path))
            }
            #[cfg(not(windows))]
            {
                fs::remove_file(link_path)
            }
        }
        SkillSyncMode::ManagedCopy => fs::remove_dir_all(link_path),
    };
    res.map_err(|err| {
        AppError::new(
            AppErrorCode::DbWriteFailed,
            format!("清理受管 Skill 同步项失败 ({}): {err}", link_path.display()),
        )
    })
}

fn create_skill_link_or_copy(
    src_dir: &Path,
    dest_path: &Path,
    skill_id: &str,
) -> AppResult<SkillSyncMode> {
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_dir(src_dir, dest_path).is_ok() {
            return Ok(SkillSyncMode::Symlink);
        }
    }
    #[cfg(unix)]
    {
        if std::os::unix::fs::symlink(src_dir, dest_path).is_ok() {
            return Ok(SkillSyncMode::Symlink);
        }
    }
    // 软链权限不足时安全降级为带 .arcpi-managed 归属标记的受管复制目录
    let mut count = 0usize;
    copy_dir_safe(src_dir, dest_path, &mut count)?;
    atomic_write_text(&dest_path.join(MANAGED_MARKER_FILE), skill_id)?;
    Ok(SkillSyncMode::ManagedCopy)
}
