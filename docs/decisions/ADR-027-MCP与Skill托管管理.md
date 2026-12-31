# ADR-027：MCP 与 Skill 托管管理及 `toml_edit` 依赖登记

- 日期：2026-12-29
- 状态：已接受

## 背景
ArcPi 目前仅通过聊天 `/mcp`、`/skills` 斜杠命令透传给 Agent，缺少类似 Kettu 的统一本机 MCP 与 Skill 托管管理能力。用户确认本期先落地 Phase 1 本机闭环：
1. 在设置页新增单一分类「拓展」（含 **MCP 服务** 与 **Skills** 双子标签），并接入命令面板与快捷跳转。
2. 支持本机 MCP 与 Skill 托管库 CRUD、多源只读发现（"Found elsewhere"）与一键导入、以及按 Agent（Claude Code / Codex / Pi）的安全受管同步。
3. Codex `~/.codex/config.toml` 采用**无损编辑**，保留原有注释、空行、其他表与键顺序。

## 决策
1. **分层边界（P2/P3/P5）**：
   - `arcpi-contract` 新增纯数据类型模块 `extensions.rs`（零 IO），含脱敏纯函数 `redact_secret_value`。
   - `arcpi-core` 新增 `mcp_config_io.rs`、`mcp_service.rs`、`skill_frontmatter.rs`、`skill_service.rs`，统一管理托管库文件、多源发现与防覆盖同步；不修改冻结的 `V001__init.sql` / `V002__remote.sql` SQLite 迁移。
   - `arcpi-ui` 仅调用 `arcpi-core` 服务并渲染「拓展」设置页与弹窗，不直接解析或读写底层 Agent 配置文件。
2. **托管库目录布局**：
   - MCP 托管库：`%LOCALAPPDATA%\ArcPi\extensions\mcp.json`
   - MCP 同步账本：`%LOCALAPPDATA%\ArcPi\extensions\mcp-sync-ledger.json`
   - 写前备份：`%LOCALAPPDATA%\ArcPi\extensions\backups\`（每个 Agent 保留最近 10 份）
   - Skill 托管库：`%LOCALAPPDATA%\ArcPi\extensions\skills\<name>\SKILL.md` 及索引 `skills.json`
   - Skill 同步账本：`%LOCALAPPDATA%\ArcPi\extensions\skill-sync-ledger.json`
3. **多源发现路径（参考 Kettu）**：
   - MCP：Claude Code（`~/.claude.json` 根与项目 `mcpServers`、`<project>/.mcp.json`）、Codex（`~/.codex/config.toml`）、Pi（`~/.pi/agent/mcp.json`），以及外部只读发现（Claude Desktop、Cursor、VS Code `servers`、Windsurf）。
   - Skill：Claude Code（`~/.claude/skills/`、`<project>/.claude/skills/`）、Codex（`~/.agents/skills/`、`<project>/.agents/skills/`）、Pi（`~/.pi/agent/skills/`）。
4. **账本防覆盖铁律**：
   - MCP：每次修改目标配置前先备份原文；若同名条目不在账本内，或其内容摘要与账本记录不一致（用户手工改过），则跳过该条目并记入 `skipped_conflicts`，绝不覆盖或删除；关闭同步或禁用/删除仅移除账本内且摘要仍匹配的受管条目。
   - Skill：同步目标路径若已存在且不在账本内（或既非指向托管库的目录软链，也不含 `.arcpi-managed` 归属标记文件），则跳过并记入 `skipped_conflicts`；Windows 下优先使用目录软链，权限不足时安全降级为带 `.arcpi-managed` 标记的受管复制目录；关闭同步或禁用仅清理经账本验证的条目。
5. **安全脱敏（P9）**：
   - `redact_secret_value` 保留 `${ENV_VAR}` 环境变量引用原样，将其余非空敏感值脱敏为 `••••` 供 UI 预览与告警使用；日志与错误文案严禁回显 `env`/`headers` 中的密钥值。
6. **锁定依赖登记（P7）**：
   - 在 `Cargo.toml` 显式锁定已在 `Cargo.lock` 中存在的 `toml_edit = "=0.22.27"`（`default-features = false, features = ["parse", "display"]`），仅由 `arcpi-core` 引入，用于无损编辑 Codex `config.toml`。

## 影响
- 无外网拉取新依赖，`Cargo.lock` 仅在显式引用处绑定既有版本。
- 不修改 `V001__init.sql` / `V002__remote.sql`、`checks/` 与 CI 配置。
- Phase 2（MCP 实时连接探活 `tools/list`、项目 `.mcp.json` 弹窗审批、GitHub/zip 远端 Skill 拉取、WSL 目录同步）将在后续 ADR 单独评估。

## Phase 2b：内置 MCP 连接器目录（2026-12-31）

参考 Kettu 市场连接器体验，在独立「拓展」页新增 **连接器** 子标签（`MCP 服务 | 连接器 | Skills`），提供低门槛一键接入入口：

1. **零 IO 纯契约目录**：在 `arcpi-contract::connectors` 内置 40 个高频官方 MCP 连接器（覆盖开发、云服务、设计、文档与数据、网页、效率工具 6 大分类），全部为静态预设，不新增第三方依赖（P5/P7）。
2. **真实元信息**：不伪造云端市场连接/安装次数；卡片底栏展示发布者、官方标记与真实认证/传输方式（远程 HTTP · OAuth / 免密 / Key / 本地桌面 HTTP / 本地 stdio）。
3. **闭环接入与安全脱敏**：
   - 未添加卡片按传输类型显示绿色「连接」（HTTP）或琥珀色「安装」（stdio）；已托管服务显示「已添加」并支持直达编辑弹窗。
   - 点击弹出轻量安装/连接向导（`McpConnectorInstallModal`），自动去重默认服务名、校验必填参数、为 `Authorization` 自动补全 `Bearer ` 前缀（兼容 `${ENV_VAR}` 引用避免明文落盘），确认后直接复用 `arcpi-core` 托管库写入、多 Agent 同步与可选即时探活。
4. **品牌图标与官方 MCP Registry 在线搜索（Phase 2）**：
   - 在 `assets/icons/brands/` 内嵌 **20** 个 Simple Icons（**CC0-1.0**）品牌图标（18 个单色 `currentColor` + `chrome`/`figma` 2 个多色通过 GPUI `img()` 渲染原色），其余连接器回退品牌色首字母徽章。
   - 在 `arcpi-contract::mcp_registry` 实现 `/v0.1/servers` 零 IO 纯解析器（优先 `streamable-http`/`sse`，回退 `npm`/`pypi` stdio，过滤下架与非法条目）。
   - 在 `arcpi-adapters::mcp_registry` 通过系统 `curl.exe`（数组传参 + `CREATE_NO_WINDOW`，零新增 crate）查询官方 MCP Registry，并在 `%LOCALAPPDATA%\ArcPi\extensions\mcp-registry-cache.json` 维护 **24 小时 LRU 本地缓存**（上限 50 条），离线或请求失败时自动降级展示过期缓存。
   - 后续边界：ArcPi 自托管 OAuth（PKCE / Device Flow + DPAPI 令牌）与本地 MCP HTTP 代理仍需另开 ADR 评估。
