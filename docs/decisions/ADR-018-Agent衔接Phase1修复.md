# ADR-018：Agent 衔接 Phase 1 修复（死会话重启、Pi 门控 fail-closed、失败回合状态）

- **状态**：已采纳
- **日期**：2026-12-24
- **关联**：`crates/arcpi-adapters`、`crates/arcpi-contract`、`crates/arcpi-app`、`crates/arcpi-ui`；ADR-014、ADR-016；`docs/decisions/ADR-017-组件库P0修复与首批通用组件.md`

## 背景

Agent 衔接审查发现三项 P0：进程退出后 `ProcessRuntimeBridge` 仍保留死 `ProcessSession`，导致再次发送无法真正重启；Pi 权限门控在 WSL 或扩展安装失败时静默跳过，且工具分类使用子串启发式可能把编辑工具误判为只读；Codex/Claude/Pi 的失败回合被当作正常 `TurnCompleted`，会话状态落到 `Done` 且错误可能不可见。

## 决策

1. **死会话重启**
   - `ProcessSession` 增加 `exit_status: Option<Option<i32>>` 缓存与 `is_running()`：`try_wait` 只探测并缓存一次退出状态，`try_recv_events` 在 stdout 关闭后复用缓存，保证 `ProcessExited` 仍带真实退出码且只发一次。
   - `SessionRuntime` 新增默认方法 `session_is_running(&mut self, session_id) -> bool`（默认 `true`，兼容 `NoopRuntime`）。`ProcessRuntimeBridge` 实现该查询；`ensure_started` 发现槽位中是死会话时移除并重新构造 codec/spawn（Claude resume 的 transcript baseline 同时重新读取）；`send_command` 对死会话移除条目并返回 `AdapterProtocolError`。
   - UI 发送前检查 `live_sessions` 对应进程是否存活，不存活则清理映射并走正常启动/resume 分支；轮询器处理 `ProcessExited` 后调用 `runtime.stop_session` 释放死条目。

2. **Pi 权限门控 fail-closed 与精确白名单**
   - 本机 Windows 会话所有权限模式都写入每会话模式文件并安装 `arcpi-permission-gate.mjs`；目录/文件/扩展写入失败统一返回 `AdapterProtocolError`，不再静默跳过。`StartSession` 的 `write_permission_mode_file` 错误改为传播。
   - WSL 会话 Phase 1 采用 fail-closed：非 `FullAccess` 模式拒绝启动并提示“Pi 在 WSL 中暂不支持工具审批门控”；仅显式 `FullAccess` 允许启动且不挂载扩展。完整 WSL 门控留待后续。
   - 重写扩展内 `toolKind`：移除所有 `.includes(...)` 子串判断，改为精确集合（先 `EDIT_TOOLS`、再 `READ_TOOLS`，未知工具一律 `exec` 走审批）。
   - UI `switch_active_permission_mode` 在活跃会话 `SetPermissionMode` 发送失败时回滚 `thread.config_permission` 与 launch snapshot 到原权限，避免显示模式与实际门控不一致。

3. **失败回合显式状态**
   - `arcpi_contract::AgentEvent` 新增 `TurnFailed { reason: String }`。
   - Codex：新增 `last_error_reason` 记录 `error` 通知；`turn/completed` 检查 `turn.status`（`failed`）与 `turn.error.message`，失败时发 `TurnFailed`（无原因时复用最近 error 通知），`interrupted` 维持 `TurnCompleted`，正常路径不变。
   - Claude：`result.is_error == true` 时提取 `result`/`errors` 文本（空则“Claude 回合失败”），发单个 `TurnFailed` 而非 `ProtocolWarning + TurnCompleted`。
   - Pi：解析 `message_end`（assistant `stopReason == "error"` → `errorMessage`）与 `agent_settled.aborted`；在 stats 响应/回退处若存在未中止的回合错误发 `TurnFailed`，`aborted` 或正常结束发 `TurnCompleted`；`error`/`extension_error` 继续作为 `ProtocolWarning` 保留。
   - `live_store`：`TurnFailed` 将草稿以 `status = "error"` 刷盘、取消未决审批/运行中工具，仅当会话状态为 `Running | WaitingApproval` 时转 `ProcessFailed` 写入 `last_error`；已中断（Idle）/已完成（Done）不误标 Error。
   - UI `apply_agent_event`：`TurnFailed` 结束流式、清空未决审批、运行中 trace step 标记 Cancelled、记录 `last_error` 并追加 `"<Agent> · 回合失败"` 错误卡片。

## 边界

- 本轮不实现 WSL Pi 权限门控、resume 失败自动新建线程 fallback、握手超时、进程树清理与 Codex 多问题 `requestUserInput`（见 Agent 衔接缺口分析 Phase 2/3）。
- `TurnFailed` 暂不携带 usage；失败回合的 Token/费用计量不更新。
- 非致命 `ProtocolWarning` 仍沿用现有展示规则，本轮只把失败回合提升为显式错误事件。

## 后果

- 进程异常退出后再次发送可自动重新 spawn/resume，不再写向已退出进程或停留在 Running；死会话对象及时释放。
- Pi 在无法安装门控时拒绝不安全启动，编辑类工具不会被误判为只读；UI 不会显示未生效的权限模式。
- 三家 Agent 的失败回合统一落到 `Error` 状态并显示可读原因，草稿消息状态为 `error`，重启恢复时显示“出错”。
- 新增/更新测试覆盖：`process.rs` 退出状态缓存、`arcpi-app/runtime.rs` 死会话替换、Pi WSL/门控安装/白名单/回合失败与中止、Codex 失败/中断回合、Claude `TurnFailed`、`live_session.rs` 失败状态与中断不误标、`fm_state/tests.rs` 错误卡片。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-24 | 初版 | 记录 Agent 衔接 Phase 1 修复方案与范围 |
