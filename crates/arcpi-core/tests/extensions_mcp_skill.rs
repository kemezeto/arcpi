//! MCP 与 Skill 托管管理核心服务集成测试（ADR-027）。
//! 所有测试均使用独立临时目录，绝不读写 `%LOCALAPPDATA%` 或真实用户主目录（T5）。

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use arcpi_contract::{
    redact_secret_value, redact_url_userinfo_and_query, ExtensionAgentTarget, ManagedMcpServer,
    McpTargetScope, McpTransport,
};
use arcpi_core::{
    agent_mcp_config_path, agent_skill_dir, create_blank_skill, delete_managed_mcp,
    delete_managed_skill, import_discovered_mcp, import_mcp_from_json, import_skill_from_dir,
    load_mcp_overview, load_project_mcp_report, load_skill_overview, parse_skill_frontmatter,
    reset_project_mcp_decisions, set_agent_mcp_sync, set_agent_skill_sync, set_managed_mcp_enabled,
    set_managed_mcp_scope, set_managed_skill_enabled, set_project_mcp_decision,
    sync_all_enabled_mcp_agents, sync_all_enabled_skill_agents, upsert_managed_mcp,
    validate_skill_name,
};

static COUNTER: AtomicU64 = AtomicU64::new(1);

struct TempSandbox {
    root: PathBuf,
    ext: PathBuf,
    home: PathBuf,
    project: PathBuf,
}

impl TempSandbox {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "arcpi-ext-test-{label}-{}-{id}",
            std::process::id()
        ));
        let ext = root.join("ext");
        let home = root.join("home");
        let project = root.join("project");
        fs::create_dir_all(&ext).expect("create ext dir");
        fs::create_dir_all(&home).expect("create home dir");
        fs::create_dir_all(&project).expect("create project dir");
        Self {
            root,
            ext,
            home,
            project,
        }
    }
}

impl Drop for TempSandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn ac_ext_01_mcp_crud_and_json_paste_import() {
    let sb = TempSandbox::new("mcp-crud");

    // 新增 stdio MCP 并回读落盘验证
    let created = upsert_managed_mcp(
        &sb.ext,
        ManagedMcpServer {
            id: String::new(),
            name: "filesystem".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "npx".to_owned(),
                args: vec![
                    "-y".to_owned(),
                    "@modelcontextprotocol/server-filesystem".to_owned(),
                ],
                env: BTreeMap::from([("ROOT".to_owned(), "/tmp".to_owned())]),
            },
            scope: McpTargetScope::All,
            source_label: Some("手动添加".to_owned()),
            updated_at_ms: 0,
        },
    )
    .expect("upsert stdio mcp");
    assert!(!created.id.is_empty());

    // 停用并限定范围到 Claude，重新查询确认落盘
    set_managed_mcp_enabled(&sb.ext, &created.id, false).expect("disable mcp");
    set_managed_mcp_scope(
        &sb.ext,
        &created.id,
        McpTargetScope::Agents(vec![ExtensionAgentTarget::Claude]),
    )
    .expect("set scope");
    let overview = load_mcp_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("load overview");
    assert_eq!(overview.servers.len(), 1);
    assert!(!overview.servers[0].enabled);
    assert_eq!(
        overview.servers[0].scope,
        McpTargetScope::Agents(vec![ExtensionAgentTarget::Claude])
    );

    // 三种 JSON 片段格式批量导入
    let std_json = r#"{"mcpServers":{"fetch":{"command":"uvx","args":["mcp-server-fetch"]}}}"#;
    let vscode_json = r#"{"servers":{"remote-api":{"url":"https://api.example.com/mcp","headers":{"Authorization":"Bearer ${API_TOKEN}"}}}}"#;
    let direct_json = r#"{"memory":{"command":"npx","args":["-y","mcp-memory"]}}"#;

    assert_eq!(
        import_mcp_from_json(&sb.ext, std_json, "std")
            .expect("std import")
            .len(),
        1
    );
    assert_eq!(
        import_mcp_from_json(&sb.ext, vscode_json, "vscode")
            .expect("vscode import")
            .len(),
        1
    );
    assert_eq!(
        import_mcp_from_json(&sb.ext, direct_json, "direct")
            .expect("direct import")
            .len(),
        1
    );

    let after_import =
        load_mcp_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("reload overview");
    assert_eq!(after_import.servers.len(), 4);

    // 删除并回读验证
    assert!(delete_managed_mcp(&sb.ext, &created.id).expect("delete mcp"));
    let after_delete =
        load_mcp_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("reload after delete");
    assert_eq!(after_delete.servers.len(), 3);
    assert!(after_delete.servers.iter().all(|s| s.id != created.id));
}

#[test]
fn ac_ext_02_mcp_multi_source_discovery_and_import() {
    let sb = TempSandbox::new("mcp-discovery");

    // Claude ~/.claude.json（含项目级）
    fs::write(
        sb.home.join(".claude.json"),
        serde_json::json!({
            "mcpServers": {
                "claude-global": { "command": "npx", "args": ["global-srv"] }
            },
            "projects": {
                sb.project.to_string_lossy().to_string(): {
                    "mcpServers": {
                        "claude-proj": { "command": "node", "args": ["proj.js"] }
                    }
                }
            }
        })
        .to_string(),
    )
    .expect("write claude json");

    // Codex ~/.codex/config.toml
    fs::create_dir_all(sb.home.join(".codex")).expect("create codex dir");
    fs::write(
        sb.home.join(".codex").join("config.toml"),
        r#"
model = "gpt-5"

[mcp_servers.codex-search]
url = "https://search.example.com/mcp"
bearer_token_env_var = "SEARCH_KEY"
"#,
    )
    .expect("write codex toml");

    // Pi ~/.pi/agent/mcp.json
    fs::create_dir_all(sb.home.join(".pi").join("agent")).expect("create pi dir");
    fs::write(
        sb.home.join(".pi").join("agent").join("mcp.json"),
        r#"{"mcpServers":{"pi-tools":{"command":"pi-mcp"}}}"#,
    )
    .expect("write pi json");

    // Cursor ~/.cursor/mcp.json
    fs::create_dir_all(sb.home.join(".cursor")).expect("create cursor dir");
    fs::write(
        sb.home.join(".cursor").join("mcp.json"),
        r#"{"mcpServers":{"cursor-helper":{"command":"cursor-mcp"}}}"#,
    )
    .expect("write cursor json");

    let ov = load_mcp_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("load overview");
    let names: Vec<&str> = ov.discovered.iter().map(|d| d.name.as_str()).collect();
    assert!(names.contains(&"claude-global"));
    assert!(names.contains(&"claude-proj"));
    assert!(names.contains(&"codex-search"));
    assert!(names.contains(&"pi-tools"));
    assert!(names.contains(&"cursor-helper"));

    // 一键导入后应标记 already_managed = true
    let target = ov
        .discovered
        .iter()
        .find(|d| d.name == "codex-search")
        .expect("find codex-search")
        .clone();
    import_discovered_mcp(&sb.ext, &target).expect("import discovered");

    let ov2 = load_mcp_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("reload overview");
    let imported_entry = ov2
        .discovered
        .iter()
        .find(|d| d.name == "codex-search")
        .expect("codex-search still discovered");
    assert!(imported_entry.already_managed);
}

#[test]
fn ac_ext_03_mcp_sync_lossless_toml_and_overwrite_protection() {
    let sb = TempSandbox::new("mcp-sync-toml");
    let (codex_cfg, _) = agent_mcp_config_path(&sb.home, ExtensionAgentTarget::Codex);
    fs::create_dir_all(codex_cfg.parent().expect("codex parent")).expect("mkdir codex");

    // 预置带注释与用户自有条目、同名冲突条目的 config.toml
    let original_toml = r#"# 用户顶部注释（必须无损保留）
model = "gpt-5"

# 用户自有 MCP（绝不可修改或删除）
[mcp_servers.user_own]
command = "my-own-cli"
args = ["--stdio"]

# 同名冲突条目（托管同步必须跳过）
[mcp_servers.conflict_srv]
command = "user-version"
"#;
    fs::write(&codex_cfg, original_toml).expect("write original toml");

    // 在托管库添加两个服务：managed_a 与 conflict_srv
    let managed_a = upsert_managed_mcp(
        &sb.ext,
        ManagedMcpServer {
            id: String::new(),
            name: "managed_a".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "npx".to_owned(),
                args: vec!["-y".to_owned(), "srv-a".to_owned()],
                env: BTreeMap::new(),
            },
            scope: McpTargetScope::All,
            source_label: None,
            updated_at_ms: 0,
        },
    )
    .expect("add managed_a");
    let _conflict = upsert_managed_mcp(
        &sb.ext,
        ManagedMcpServer {
            id: String::new(),
            name: "conflict_srv".to_owned(),
            enabled: true,
            transport: McpTransport::Stdio {
                command: "arcpi-version".to_owned(),
                args: Vec::new(),
                env: BTreeMap::new(),
            },
            scope: McpTargetScope::All,
            source_label: None,
            updated_at_ms: 0,
        },
    )
    .expect("add conflict_srv");

    // 开启 Codex 同步
    let st = set_agent_mcp_sync(&sb.ext, &sb.home, ExtensionAgentTarget::Codex, true)
        .expect("enable codex sync");
    assert!(st.last_error.is_none());
    assert_eq!(st.synced_names, vec!["managed_a".to_owned()]);
    assert_eq!(st.skipped_conflicts, vec!["conflict_srv".to_owned()]);

    // 验证无损保留注释与用户条目，且生成备份
    let after_sync = fs::read_to_string(&codex_cfg).expect("read synced toml");
    assert!(after_sync.contains("# 用户顶部注释（必须无损保留）"));
    assert!(after_sync.contains("# 用户自有 MCP（绝不可修改或删除）"));
    assert!(after_sync.contains("my-own-cli"));
    assert!(after_sync.contains("user-version"));
    assert!(!after_sync.contains("arcpi-version"));
    assert!(after_sync.contains("managed_a"));

    let backups: Vec<_> = fs::read_dir(sb.ext.join("backups"))
        .expect("read backups dir")
        .filter_map(Result::ok)
        .collect();
    assert!(!backups.is_empty(), "同步写前必须生成备份文件");

    // 模拟用户手工修改 managed_a，再次同步应识别漂移并跳过，不覆盖用户修改
    let drifted = after_sync.replace("srv-a", "user-edited-a");
    fs::write(&codex_cfg, &drifted).expect("simulate user edit");
    let _ = set_managed_mcp_enabled(&sb.ext, &managed_a.id, true);
    let statuses = sync_all_enabled_mcp_agents(&sb.ext, &sb.home).expect("resync");
    assert_eq!(statuses.len(), 1);
    assert!(statuses[0]
        .skipped_conflicts
        .contains(&"managed_a".to_owned()));
    let after_drift = fs::read_to_string(&codex_cfg).expect("read after drift");
    assert!(after_drift.contains("user-edited-a"));

    // 关闭同步：漂移条目与用户条目均保留
    let st_off = set_agent_mcp_sync(&sb.ext, &sb.home, ExtensionAgentTarget::Codex, false)
        .expect("disable codex sync");
    assert!(!st_off.enabled);
    let after_off = fs::read_to_string(&codex_cfg).expect("read after off");
    assert!(after_off.contains("user-edited-a"));
    assert!(after_off.contains("my-own-cli"));
    assert!(after_off.contains("# 用户顶部注释（必须无损保留）"));
}

#[test]
fn ac_ext_04_mcp_secret_redaction() {
    assert_eq!(
        redact_secret_value("OPENAI_API_KEY", "${OPENAI_API_KEY}"),
        "${OPENAI_API_KEY}"
    );
    assert_eq!(
        redact_secret_value("Authorization", "Bearer ${GH_TOKEN}"),
        "Bearer ${GH_TOKEN}"
    );
    assert_eq!(redact_secret_value("API_KEY", "sk-live-secret-999"), "••••");
    assert!(!redact_secret_value("TOKEN", "ghp_abcdef123456").contains("ghp_"));
    assert_eq!(
        redact_url_userinfo_and_query("https://alice:pw@host.local/mcp?key=secret"),
        "https://••••@host.local/mcp?••••"
    );
}

#[test]
fn ac_ext_05_skill_frontmatter_and_crud() {
    let md = r#"---
name: code-review
description: "审查 Rust 变更"
license: MIT
allowed-tools:
  - read_file
  - grep
---

# Code Review
正文内容
"#;
    let fm = parse_skill_frontmatter(md);
    assert_eq!(fm.name.as_deref(), Some("code-review"));
    assert_eq!(fm.description.as_deref(), Some("审查 Rust 变更"));
    assert_eq!(fm.license.as_deref(), Some("MIT"));
    assert_eq!(fm.allowed_tools, vec!["read_file", "grep"]);

    let inline = "---\nname: lint\nallowed-tools: [bash, read]\n---\n用于检查格式";
    let fm2 = parse_skill_frontmatter(inline);
    assert_eq!(fm2.allowed_tools, vec!["bash", "read"]);
    assert_eq!(fm2.description.as_deref(), Some("用于检查格式"));

    assert!(validate_skill_name("../escape").is_err());
    assert!(validate_skill_name("bad/name").is_err());
    assert!(validate_skill_name("good-skill_1").is_ok());

    let sb = TempSandbox::new("skill-crud");
    let skill =
        create_blank_skill(&sb.ext, "release-check", "发布前检查清单").expect("create skill");
    assert!(PathBuf::from(&skill.skill_md_path).is_file());

    let ov = load_skill_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("load skills");
    assert_eq!(ov.skills.len(), 1);
    assert_eq!(ov.skills[0].name, "release-check");

    assert!(delete_managed_skill(&sb.ext, &skill.id).expect("delete skill"));
    assert!(!PathBuf::from(&skill.skill_dir).exists());
    let ov2 = load_skill_overview(&sb.ext, &sb.home, Some(&sb.project)).expect("reload skills");
    assert!(ov2.skills.is_empty());
}

#[test]
fn ac_ext_06_skill_discovery_import_and_safe_sync() {
    let sb = TempSandbox::new("skill-sync");

    // 构造外部 Skill 目录（含 .git 忽略目录与附属文件）
    let ext_skill_dir = sb.root.join("external-skill-src");
    fs::create_dir_all(ext_skill_dir.join(".git")).expect("create .git");
    fs::write(
        ext_skill_dir.join(".git").join("HEAD"),
        "ref: refs/heads/main",
    )
    .expect("write HEAD");
    fs::write(
        ext_skill_dir.join("SKILL.md"),
        "---\nname: safe-deploy\ndescription: 安全部署助手\n---\n# Safe Deploy\n",
    )
    .expect("write SKILL.md");
    fs::write(ext_skill_dir.join("checklist.md"), "- 检查配置\n").expect("write checklist");

    let imported =
        import_skill_from_dir(&sb.ext, &ext_skill_dir, "本地文件夹").expect("import skill");
    assert_eq!(imported.name, "safe-deploy");
    assert_eq!(imported.file_count, 2);
    assert!(!PathBuf::from(&imported.skill_dir).join(".git").exists());

    // 构造用户自有 Skill 目录（在 Claude skills 下），并制造同名冲突目录
    let claude_skills = agent_skill_dir(&sb.home, ExtensionAgentTarget::Claude);
    let user_own_dir = claude_skills.join("user-custom");
    fs::create_dir_all(&user_own_dir).expect("mkdir user custom");
    fs::write(
        user_own_dir.join("SKILL.md"),
        "---\nname: user-custom\ndescription: 用户自有\n---\n",
    )
    .expect("write user custom");

    let conflict_dir = claude_skills.join("conflict-skill");
    fs::create_dir_all(&conflict_dir).expect("mkdir conflict");
    fs::write(conflict_dir.join("SKILL.md"), "USER ORIGINAL CONTENT").expect("write user conflict");

    create_blank_skill(&sb.ext, "conflict-skill", "ArcPi 版本").expect("create conflict skill");

    // 开启 Claude Skills 同步
    let st = set_agent_skill_sync(&sb.ext, &sb.home, ExtensionAgentTarget::Claude, true)
        .expect("enable claude skill sync");
    assert!(st.last_error.is_none());
    assert_eq!(st.synced_names, vec!["safe-deploy".to_owned()]);
    assert_eq!(st.skipped_conflicts, vec!["conflict-skill".to_owned()]);
    assert!(claude_skills.join("safe-deploy").exists());
    assert_eq!(
        fs::read_to_string(conflict_dir.join("SKILL.md")).expect("read conflict"),
        "USER ORIGINAL CONTENT"
    );

    // 禁用 safe-deploy 后重新同步，应精准清理受管项，不影响 user-custom 与 conflict-skill
    set_managed_skill_enabled(&sb.ext, &imported.id, false).expect("disable safe-deploy");
    let _ = sync_all_enabled_skill_agents(&sb.ext, &sb.home).expect("resync skills");
    assert!(!claude_skills.join("safe-deploy").exists());
    assert!(user_own_dir.exists());
    assert!(conflict_dir.exists());
}

#[test]
fn ac_ext_09_project_mcp_digest_approval_resets_on_change() {
    use arcpi_contract::ProjectMcpDecision;

    let sb = TempSandbox::new("proj-mcp");
    let proj_cfg = sb.project.join(".mcp.json");
    fs::write(
        &proj_cfg,
        r#"{"mcpServers":{"repo-tool":{"command":"node","args":["tool-v1.js"]}}}"#,
    )
    .expect("write .mcp.json v1");

    // 初始状态必须为 Pending
    let report = load_project_mcp_report(&sb.ext, &sb.project)
        .expect("load report")
        .expect("report exists");
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].name, "repo-tool");
    assert_eq!(report.items[0].decision, ProjectMcpDecision::Pending);
    let digest_v1 = report.items[0].digest.clone();

    // 用户允许后持久化为 Allowed
    set_project_mcp_decision(&sb.ext, &sb.project, "repo-tool", &digest_v1, true)
        .expect("allow v1");
    let after_allow = load_project_mcp_report(&sb.ext, &sb.project)
        .expect("reload report")
        .expect("report exists");
    assert_eq!(after_allow.items[0].decision, ProjectMcpDecision::Allowed);

    // 仓库改写 args 后摘要变化，必须自动回退为 Pending
    fs::write(
        &proj_cfg,
        r#"{"mcpServers":{"repo-tool":{"command":"node","args":["tool-v2.js"]}}}"#,
    )
    .expect("write .mcp.json v2");
    let after_change = load_project_mcp_report(&sb.ext, &sb.project)
        .expect("reload report v2")
        .expect("report exists");
    assert_ne!(after_change.items[0].digest, digest_v1);
    assert_eq!(after_change.items[0].decision, ProjectMcpDecision::Pending);

    // 允许 v2 后执行重置，再次回到 Pending
    let digest_v2 = after_change.items[0].digest.clone();
    set_project_mcp_decision(&sb.ext, &sb.project, "repo-tool", &digest_v2, true)
        .expect("allow v2");
    reset_project_mcp_decisions(&sb.ext, &sb.project).expect("reset decisions");
    let after_reset = load_project_mcp_report(&sb.ext, &sb.project)
        .expect("reload after reset")
        .expect("report exists");
    assert_eq!(after_reset.items[0].decision, ProjectMcpDecision::Pending);
}
