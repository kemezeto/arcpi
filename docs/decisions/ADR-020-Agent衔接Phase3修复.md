# ADR-020：Agent 衔接 Phase 3 修复（进程健壮性、握手超时、确认提示、能力与版本矩阵）

- **状态**：已采纳
- **日期**：2026-12-24
- **关联**：`crates/arcpi-adapters`、`crates/arcpi-contract`、`crates/arcpi-ui`；ADR-015、ADR-016、ADR-018、ADR-019；`docs/03-详细设计/多Agent协议与实机验收.md` 第 6 节

## 背景

Phase 1/2 解决了死会话重启、Pi 门控、失败回合、恢复降级、交接与 WSL 路径问题。剩余健壮性与验收缺口：非 WSL 进程只终止直接子进程；stdout 读取遇非法 UTF-8 会终止整条事件流；启动握手无超时；配置切换 Toast 在写入 stdin 后立即宣称成功且异步警告仅落在 `last_error`；Agent 能力与 CLI 版本约束分散在 UI/适配器中，缺少契约化的能力矩阵与最低版本提示；实机验收记录与 ADR 实测版本不一致。

## 决策

1. **进程清理与 lossy 行读取**
   - `ProcessSession::terminate` 统一调用 `crate::wsl::kill_process_tree`（Windows `taskkill /T /F` 杀进程树，其他平台回退 `kill`），移除 `is_wsl` 字段。
   - 新增 `read_lossy_lines`：按字节 `read_until(b'\n')` 读取、`from_utf8_lossy` 解码并去除行尾；stdout/stderr 读取线程均采用，单行非法 UTF-8 不再中止后续事件流（由 JSON 解析产生 `ProtocolWarning`）。
2. **握手超时 watchdog**
   - `ProtocolCodec` 增加默认 `handshake_complete() -> bool { true }`。
   - Claude 在收到 `initialize` 的 `control_response`（成功或失败）后完成；Codex 在线程绑定成功（或 init/thread 请求错误响应）后完成；Pi 在 `get_state` 响应（成功或失败）后完成；各适配器在 `StartSession` 重置状态。
   - `ProcessSession` 设置 `HANDSHAKE_TIMEOUT = 20s`；`try_recv_events` 超时且未完成握手时终止进程并产出 `ProcessExited { exit_code: None, stderr_summary: Some("启动握手超时（20s），已终止进程") }`，由既有落库/UI 路径转 Error 并展示原因。
3. **配置命令确认与警告可见性**
   - 活跃会话的 `SetModel` / `SetPermissionMode` / `SetEffort` / `SetFastMode` / `SetUltracode` 成功写入 stdin 后 Toast 改为“已向活跃会话发送 … 请求，等待 Agent 确认”，失败仍显示错误并保留权限模式回滚逻辑。
   - 轮询器收到 `ProtocolWarning` 时弹出“Agent 警告：…”Toast（截断 180 字），使异步控制请求失败可见。
4. **Agent 能力矩阵与 CLI 版本兼容**
   - 新增 `arcpi_contract::agent`：`AgentCapabilities`（effort / fast / ultracode / permission switch / subagent events & stop / native fork / `ImageTransport`）、`AgentKind::from_label`、`AgentKind::capabilities`、`AgentKind::display_label`。
   - 版本基准：`minimum_supported_version(kind)` 对应 ADR-015/016 实测版本（Claude `2.1.332`、Codex `0.180.0`、Pi `1.11.0`）；`parse_version_triplet` 从 `--version` 首行提取版本；`version_compat_warning` 在低于基准时返回非阻塞警告。
   - UI：`new_chat_popovers` 的 Fast / Ultracode 显隐改由能力矩阵驱动；Profile 检测 Toast 与会话启动（Profile 已有 `detected_version`）追加版本兼容警告；`shell.rs::agent_kind_from_label` 委托 `AgentKind::from_label`。
5. **验收文档同步**
   - `docs/03-详细设计/多Agent协议与实机验收.md` 第 6 节同步实测版本基准与 Phase 1~3 覆盖项，保留原始记录并明确仍需人工完成的真实登录态端到端验收。

## 边界

- 版本低于基准只做非阻塞 Toast 警告，不阻断启动（避免错误阻断可用旧版本）。
- 能力矩阵描述当前实现能力（如 Codex/Pi 子 Agent 事件仍为 false、Pi Fast/Ultracode 为 false）；宿主相关差异（如 Pi WSL 门控）继续由运行时 fail-closed 错误与 UI 回滚兜底。
- 握手超时通过 `ProcessExited` 既有路径转 Error，不新增契约事件；测试中通过缩短 `handshake_timeout` 验证。
- `docs/03-详细设计/多Agent协议与实机验收.md` 的第 1/2/5 节作为历史记录保留，不追改。

## 后果

- Windows 本机停止/切换/退出会话时清理整棵子进程树；非法 UTF-8 协议行不再导致事件流静默中断。
- 卡死的 CLI 握手在 20 秒内被终止并给用户明确原因；异步配置失败通过 Toast 可见，成功提示不再误导。
- UI 按契约能力矩阵展示 Fast/Ultracode；Profile 检测与启动时提示低于实测基准的 CLI 版本；验收文档与 ADR 版本一致且不虚构实机结论。
- 新增测试覆盖：lossy 行读取、握手超时终止、Claude/Codex/Pi 握手完成状态、能力矩阵、版本解析与低版本警告。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-24 | 初版 | 记录 Agent 衔接 Phase 3 修复范围 |
