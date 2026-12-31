# ADR-030：通用 ACP 协议适配器与多 Agent 扩展

## 状态
已采纳（2026-12-31）

## 背景
ArcPi 此前已通过原生协议适配器接入 `Claude Code`（`stream-json`）、`Codex`（`app-server --stdio`）和 `Pi`（`--mode rpc`）。随着社区编码 Agent 普遍采用 **ACP（Agent Client Protocol，NDJSON JSON-RPC 2.0 over stdio）** 标准协议，逐家手写适配器维护成本高，且无法支持用户接入自有或新出现的 ACP CLI。

同时，冻结的数据库迁移 `V001__init.sql` 中 `agent_profiles.kind` 和 `sessions.agent_kind` 存在硬编码 `CHECK (IN ('claude', 'codex', 'pi'))` 约束，限制了多 Agent 扩展。

## 决策
1. **单套零依赖 ACP 适配器**：
   - 在 `crates/arcpi-adapters/src/acp.rs` 与 `acp/codec.rs` 实现 `AcpAdapter`（实现既有 `ProtocolCodec` trait），零新增三方 crate（P7）。
   - 同时接入 `arcpi-app`（本机与 WSL）和 `arcpi-hostd`（远程宿主），保持三端协议一致。
   - 支持核心生命周期：`initialize`（`protocolVersion: 1`）→ `session/new` / `session/load` → `session/prompt`（文本/图片块与握手期队列）→ `session/update`（文本、思考、工具调用、命令目录、配置/模型目录、用量更新）→ `session/request_permission`（默认 `Manual` 人工审批）→ `session/cancel`。
   - 对未知服务端请求（带 `id` 与 `method`）立即回复 JSON-RPC `-32601`，防止子进程阻塞等待；非法 JSON 行降级为截断 ≤ 256 字符的 `ProtocolWarning`（C8）。

2. **12 种内置 `AgentKind` 清单**：
   | 类别 | `AgentKind` | 存储键 (`as_str`) | 协议 | 默认 CLI 与参数 |
   | --- | --- | --- | --- | --- |
   | 原生 | `Claude` | `claude` | `stream-json` | `claude` |
   | 原生 | `Codex` | `codex` | `app-server` | `codex app-server --stdio` |
   | 原生 | `Pi` | `pi` | `rpc` | `pi --mode rpc` |
   | ACP | `Gemini` | `gemini` | `ACP` | `gemini --acp` |
   | ACP | `OpenCode` | `opencode` | `ACP` | `opencode acp` |
   | ACP | `Copilot` | `copilot` | `ACP` | `copilot --acp` |
   | ACP | `Qwen` | `qwen` | `ACP` | `qwen --acp` |
   | ACP | `Kimi` | `kimi` | `ACP` | `kimi acp` |
   | ACP | `Cursor` | `cursor` | `ACP` | `cursor-agent acp` |
   | ACP | `Codebuddy` | `codebuddy` | `ACP` | `codebuddy --acp` |
   | ACP | `Trae` | `trae` | `ACP` | `traecli acp serve` |
   | 自定义 ACP | `Acp` | `acp` | `ACP` | 用户指定可执行文件与参数 |

3. **SQLite 无损迁移 `V003__extensible_agents.sql`**：
   - 不修改已冻结的 `V001__init.sql`、`V002__remote.sql`（C7/R8）。
   - 在事务外临时关闭 `PRAGMA foreign_keys = OFF`，事务内重建 `agent_profiles` 与 `sessions`（将 `IN ('claude','codex','pi')` 替换为 `CHECK (length(trim(...)) > 0)` 并重建索引、全量拷贝行），提交后立即恢复 `PRAGMA foreign_keys = ON` 并执行 `PRAGMA foreign_key_check`。

4. **Kettu 风格动态选择器与目录管理**：
   - 模型切换弹窗左侧 Agent 图标轨默认展示 3 个核心原生 Agent（`Claude`、`Codex`、`Pi`）加上 `fm.profiles` 中已启用/已配置的 ACP Agent 以及当前活跃会话所属 Agent；超过 6 个时允许纵向滚动，避免弹窗遮挡。
   - 「设置 → 智能体」展示完整 11 家内置目录（含协议标签、默认命令、探测版本、一键「启用」与「安装引导」），并提供「+ 自定义 ACP Agent」入口。
   - 新增 `extra_agent_models` 与 `extra_agent_commands`（`BTreeMap<String, ...>`）随 `ui_state.json` 持久化，保留旧字段确保向后兼容。

5. **安全边界**：
   - **P7**：不引入任何新的 Cargo 依赖。
   - **P8**：所有新增 ACP Agent 默认 `PermissionMode::Manual`；`build_spawn_args` 拒绝 `--dangerously-skip-permissions`、`--dangerously-bypass-approvals-and-sandbox`、`--yolo`、`--allow-all`；`session/request_permission` 绝不自动放行。
   - **C8**：非法 JSONL 行仅产出 `ProtocolWarning`（≤ 256 字符），不中断会话读取循环。
   - **C5**：参数严格数组传递，不拼接 shell 字符串。

## 后果
- 正面：后续新增任何 ACP 编码 Agent 只需配置枚举元数据或由用户在界面填写自定义 ACP 模板，无需再编写协议编解码器；WSL 与远程宿主自动获得相同能力。
- 代价：`V003` 重建两张核心表，已在单元测试中验证旧数据零丢失与外键完整性；ACP 各家 CLI 的私有扩展（如用量账单、子 Agent 树）按最小公共子集渐进支持。
