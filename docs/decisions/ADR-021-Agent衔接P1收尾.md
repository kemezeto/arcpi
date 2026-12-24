# ADR-021：Agent 衔接剩余 P1 修复（自由文本审批、握手失败、工具摘要与 fork 清理）

- **状态**：已采纳
- **日期**：2026-12-24
- **关联**：`crates/arcpi-adapters`、`crates/arcpi-core`、`crates/arcpi-ui`；ADR-018、ADR-019、ADR-020；Agent 衔接修复后复查

## 背景

第二次复查发现 4 项 P1：决策卡只支持有选项题目，Pi `input`/`editor` 与 Codex `options:null` / `isOther` / `isSecret` 无法输入回答（Pi 甚至必回 `cancelled`）；三家适配器把手握错误响应仅作为 `ProtocolWarning` 且标记握手完成，会话可能停在 Running 且不再触发超时；切换 Agent 的工具摘要对超过 200 次工具调用的会话取到的是第 191~200 条而非最新 10 条；resume 失效后未清理 fork 启动标志。当前工作区并行进行 `arcpi-host` 迁移，本修复避开其修改中的 `live_session.rs`/`runtime.rs`/`arcpi-host/store.rs`。

## 决策

1. **自由文本 / 密钥审批输入**
   - `DecisionQuestion` 增加 `allows_text: bool` 与 `secret: bool`；`parse_decision_questions` 对 `isOther == true` 或 `options` 为空的题目保留并允许文本，`isSecret == true` 标记密钥题。
   - Pi `extension_ui_request` 的 `input` / `editor` 在 `details_json` 中构造单题 `questions`（`options: []`、`isOther: true`、保留 `isSecret`），不再回退通用“允许/拒绝”卡。
   - `FmOverlay` 新增 `ApprovalTextInput { tab_key, approval_id, question_idx, title, secret, input: TextFieldState }`，纳入 `active_text_field` / `active_text_field_mut` 的 modal 最高优先级分支，复用现有键盘/IME/右键菜单链路。
   - `FmState` 新增 `approval_text_answers: HashMap<String, HashMap<usize, String>>`（approval_id → 题号 → 回答）。
   - 决策卡对文本题显示“填写回答 / 修改回答”摘要按钮，点击打开 `ApprovalTextInput` 浮层；浮层确认后写入 `approval_text_answers`；密钥题用圆点掩码显示（原始值保留在 `TextFieldState`）。选择选项时清除该题文本回答；文本回答非空时优先生效。
   - `decision_feedback(questions, selections, texts)`：单题返回最终文本、多题返回 `{问题: 答案}` JSON；`respond_to_approval_with_feedback` 成功后清理 `decision_selections` 与 `approval_text_answers`。
2. **握手错误响应转为启动失败（复用 `ProcessExited`）**
   - Claude `initialize` 错误、Codex `initialize`/`thread/start` 错误或响应缺少 thread id、Pi `get_state` 失败时：置握手完成标志并返回 `AgentEvent::ProcessExited { exit_code: None, stderr_summary: Some("启动 <Agent> 会话失败：<原因>") }`，不再只发 `ProtocolWarning`。
   - 既有 `live_store` 的 `ProcessExited` 路径将会话置 `Error`、取消未决项；轮询器移除 `live_sessions` 并终止进程；若启动带 `pending_resume`，既有 resume 降级逻辑会清除恢复点并写入 handoff。
   - 非握手阶段的控制请求错误仍保持 `ProtocolWarning`（Toast 可见）。
3. **交接工具摘要取最新调用**
   - `AppCore::list_recent_tool_calls(session_id, limit)` 按 `started_at DESC, id DESC LIMIT` 取最新后反转为时间正序；`dispatch_live_agent_message` 交接摘要直接使用最近 10 条。
4. **resume 失效清理 fork 标志**
   - `ProcessExited` 的 `resume_failed` 分支重置 `thread.launch_fork_session = false`，并把 `launch_snapshots[tab_key].fork_session` 置 false。

## 边界

- 自由文本输入采用“决策卡摘要按钮 → 模态浮层”，不是内嵌输入框；避免与并行修改中的焦点/IME 链路冲突。
- 握手失败复用 `ProcessExited` 作为启动失败信号，不新增 `AgentEvent` 变体，避免触碰并行迁移中的 `arcpi-host/store.rs` 匹配分支。
- 密钥浮层仅做显示层掩码（圆点 + 闪烁光标），不改变 `TextFieldState` 存储与键盘编辑行为。
- WSL Pi 权限门控、同步 transcript 读取、能力矩阵全面接入、协议告警持久化等仍属后续工作。

## 后果

- Pi `input`/`editor` 与 Codex 无选项/`isOther`/`isSecret` 问题可通过浮层填写回答并正确回传；有选项题目行为不变。
- 握手阶段错误响应会立即把会话置为 Error 并终止进程，不再卡在 Running 或被误判为握手完成。
- 长会话交接摘要始终包含最新 10 次工具调用；resume 失效后的 fork 状态与启动快照保持一致。
- 新增/更新测试：Pi `input`/`editor` 问题解析与握手失败启动失败、Claude/Codex 握手失败启动失败、`decision_feedback` 文本/选项混合与文本优先、`list_recent_tool_calls` 最新子集、resume 失败 fork 标志与快照重置；并修复 Pi 测试共享模式文件导致的并行竞态（`start_cmd` 使用唯一会话 ID）。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-24 | 初版 | 记录 Agent 衔接剩余 P1 修复范围 |
