# 多 Agent 协议与实机验收记录

> 关联规划：`docs/04-规划/ArcPi后续项目规划.md` 工作流 B
> 记录日期：2026-12-22
> 环境：Windows 11 Pro 10.0.26200 x64，Rust 1.100.1 MSVC

## 1. 本机 CLI 探测

| Agent | 探测命令 | 本机结果 | 结论 |
| --- | --- | --- | --- |
| Claude Code | `claude --version` | `2.1.332 (Claude Code)` | 可实机验证 |
| Codex | `codex --version` | `command not found` / `where.exe codex` 无结果 | 当前机器未安装，无法实机联调 |
| Pi | `pi --version` | `command not found` / `where.exe pi` 无结果 | 当前机器未安装，无法实机联调 |

补充说明：
- PRD 风险表记录过的 Codex `0.177.4` app-server 协议 Schema 是本机此前版本信息；本轮无法重新读取 `codex --version`，因此不将其视为当前实机验收结论。
- 应用内 Profile「检测」统一通过 `arcpi-adapters::probe::probe_executable_version` 执行 `<executable> --version`（3s 超时、数组传参、无 shell 拼接）；CLI 缺失时返回 `ProfileExecNotFound`，不会把 Profile 误标记为可用。

## 2. 验收矩阵

| 场景 | Claude | Codex | Pi |
| --- | --- | --- | --- |
| 新建会话 + 首条消息 | 现有主链路 | 伪 CLI 进程级测试通过 | 伪 CLI 进程级测试通过 |
| 流式文本 / Thinking | 现有 fixture + 单测 | `tests/fixtures/codex_full_turn.jsonl` 通过 | `tests/fixtures/pi_full_turn.jsonl` 通过 |
| 工具调用卡片 / 输出 | 现有 fixture + 单测 | commandExecution / fileChange 解析通过 | tool_execution_start/end 解析通过 |
| 权限审批允许/拒绝 | 现有主链路 | 审批请求解析 + 响应编码单测通过 | 审批请求解析通过（CLI 实际审批能力待实机确认） |
| 迟到握手与队列补发 | 不适用 | 伪 CLI 进程级集成通过 | 不适用 |
| 中断 / 停止本轮 | 现有主链路 | 编码单测通过 | `abort` 编码待实机 |
| 进程异常退出 | 现有主链路 | 通用 `ProcessSession` 退出码测试通过 | 通用 `ProcessSession` 退出码测试通过 |
| 重启恢复 + 外部会话 ID | 现有主链路 | 握手响应绑定 thread + 恢复字段待实机 | `session_started` 解析通过，恢复字段待实机 |
| 多栏同时运行 | 现有基础 | 适配器隔离，待实机 | 适配器隔离，待实机 |

## 3. 新增回归资产

- `crates/arcpi-adapters/tests/fixtures/codex_full_turn.jsonl`：thread/turn 事件、思考/正文 delta、命令与文件变更工具、审批请求、turn/completed。
- `crates/arcpi-adapters/tests/fixtures/pi_full_turn.jsonl`：session、thinking、message_update、工具调用、审批、agent_settled、错误告警与未知事件忽略。
- `crates/arcpi-adapters/tests/fixtures/fake_cli.ps1`：仅用于测试的伪 CLI，读取 stdin 协议帧并按 JSONL 响应，验证 Codex 迟到握手后补发 `turn/start` 与 Pi prompt 往返。
- `crates/arcpi-adapters/tests/agent_protocol_fixtures.rs`：4 项测试（2 个 fixture 回放 + 2 个进程级伪 CLI 集成），不访问外网、不调用付费 API。

## 4. 多 Agent 界面文案一致性

- `ChatThread` 增加 `agent_label`，流式输出、告警、进程退出与启动失败文案统一使用会话所属 Agent 名称，不再硬编码 “Claude 进程退出”。
- 进程异常退出时，`ClaudeLiveStore` 按 `sessions.agent_kind` 写入对应 Agent 名称；恢复后的持久化会话统一按 live 会话处理。
- 鉴权失败提示按 Agent CLI 给出对应登录命令（`claude` / `codex` / `pi`），Claude 额外保留 `ANTHROPIC_API_KEY` 提示。

## 5. 待实机项（阻塞原因）

当前机器未安装 Codex 与 Pi CLI，且网络受限；待对应 CLI 可用后按第 2 节矩阵执行真实登录态端到端验收，并更新本记录。应用层协议解析、审批回传、握手队列与进程生命周期已由 fixture 与伪 CLI 测试覆盖。

## 6. 2026-12-24 同步：实测版本与 Phase 1~3 覆盖

> 说明：第 1、2、5 节保留 2026-12-22 当时的记录；以下为按 ADR-015 / ADR-016 / ADR-018~ADR-020 的后续实测与修复同步。

- **实测版本基准**（来自 ADR-015 / ADR-016 本机实测，版本兼容检查以之作为最低支持基准）：
  | Agent | 实测版本 | 最低支持基准 |
  | --- | --- | --- |
  | Claude Code | `2.1.332 (Claude Code)` | `2.1.332` |
  | Codex | `codex-cli 0.180.0` | `0.180.0` |
  | Pi | `1.11.0` | `1.11.0` |
- **协议与健壮性覆盖（fixture / 单测 / 伪 CLI 进程级测试）**：
  - 启动握手超时 watchdog（默认 20s 终止进程并上报 `ProcessExited` 原因）、进程树终止、非法 UTF-8 行 lossy 读取；
  - resume 恢复点失效清除并降级 handoff；切换 Agent 清理未决审批/工具、补齐 profile、交接加入工具摘要并持久化来源；
  - 末尾分叉使用原生 fork，中间位置分叉改走 DB 前缀 + handoff；Codex 多问题 `requestUserInput` 逐题解析回传；
  - 失败回合统一 `TurnFailed` 进入 `Error` 状态并在 UI 显示；Pi 权限门控（本机及 WSL `/mnt` + WSLENV 路径）与精确工具白名单；
  - WSL Claude transcript 读取 5s 超时终止；能力矩阵驱动子 Agent 停止按钮与权限切换守卫；
  - WSL 下 Claude transcript 计量、附件提示词路径转换与 Codex `localImage` 路径转换。
- **仍需人工实机验收**：第 2 节矩阵中标记“待实机”的真实登录态端到端场景（Codex / Pi 登录态、UI 决策卡、多栏同时运行、WSL 实机附件与计量等）。本次未新增未执行的实机结论。
