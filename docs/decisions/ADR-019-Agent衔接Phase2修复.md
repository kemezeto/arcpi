# ADR-019：Agent 衔接 Phase 2 修复（恢复降级、交接增强、fork 语义、多问题作答与 WSL 适配）

- **状态**：已采纳
- **日期**：2026-12-24
- **关联**：`crates/arcpi-core`、`crates/arcpi-contract`、`crates/arcpi-adapters`、`crates/arcpi-ui`；ADR-018；Agent 衔接缺口分析 Phase 2

## 背景

Phase 1 解决了死会话重启、Pi 门控与失败回合状态。剩余衔接缺口包括：resume 恢复点失效后无限重试；切换 Agent 交接上下文缺少工具调用摘要、未决项清理与持久化、无匹配 profile 时数据库残留旧 `profile_id`；原生 fork 与中间位置截断上下文不一致；Codex 多问题 `requestUserInput` 无法逐题作答；WSL 下 Claude 计量基线读取不到、Codex 图片与附件提示词仍使用 Windows 路径。

## 决策

1. **resume 失败降级**
   - `AppCore::clear_session_external_id` 清除持久化恢复点。
   - `ChatThread` 增加 `pending_resume: bool`：带 `resume_external_id` 启动成功后置 true，`SessionStarted` 到达置 false。
   - `ProcessExited` 时若 `pending_resume` 仍为 true（从未握手成功）：poller 清除数据库恢复点；`apply_agent_event` 清空线程外部 ID、重置标记、写入 `pending_agent_handoff`（来源为当前 Agent 标签），错误卡片提示“已清除失效的恢复点，下次发送将继承历史重新开始”。
   - `build_handoff_prompt` 在 `from == to` 时使用中性措辞，避免出现“从 X 切换到 X”。
2. **切换 Agent 交接增强**
   - `switch_session_agent` 切换前取消未决审批/运行中工具，并将 `Running | WaitingApproval` 经状态机转 `TurnInterrupted → Idle`。
   - 目标 Agent 无 profile 时由 UI 用 `agent_default_profile(kind)` 创建默认 profile 并刷新列表，避免 `profile_id` 残留旧类型。
   - 交接上下文新增最近工具调用摘要（最近 10 条：名称 + 截断输入 + 状态），历史窗口提升到 60 条、总字符上限 16000，保留尾部截断保护。
   - `PersistedUiState` 增加 `pending_agent_handoffs`（`#[serde(default)]` 向后兼容）持久化交接来源；发送成功后无条件移除 pending 标记。
3. **fork 语义修正**
   - 新增 `fork_can_use_native_context(items, asst_idx, has_parent_external_id)`：仅当父会话有外部 ID 且所选助手回复后没有后续 User/Assistant 消息时使用原生 fork。
   - 中间位置分叉或父会话无外部 ID 时，不设外部 ID/`fork_session`，改为写入 `pending_agent_handoff`，首次发送用 DB 复制的历史前缀 + 新消息构造交接上下文。
4. **Codex 多问题 `requestUserInput`**
   - 新增 `parse_request_user_input_answers`：多问题优先解析 UI 生成的 JSON 映射（按 `question` / `id` / `header` 匹配，再按选项 label/description 归一化）；单问题沿用纯文本匹配与自由输入；多问题但非 JSON 文本仅回传匹配到选项的题目，不再复制到所有题。
   - 输出遵循 Codex schema：`answers: { question_id: { answers: [value] } }`。
5. **WSL 计量与附件路径**
   - `arcpi_contract::map_windows_path_to_wsl`：同发行版 `\\wsl.localhost\<distro>\...` → POSIX；`C:\...` → `/mnt/c/...`；拒绝 `..`、其他发行版与相对路径。
   - `composer_extras::format_prompt_with_attachments_for_host` 按目标会话/项目 WSL 发行版转换提示词附件路径；新会话、活跃回复、排队与广播按各自目标 cwd 计算。
   - Codex `turn_input` 在 WSL 会话中把 `localImage.path` 转换为发行版 POSIX 路径；Claude/Pi 继续宿主侧 base64 读取。
   - Claude transcript 计量：WSL cwd 时通过 `wsl.exe -d <distro> --exec sh -c`（位置参数、安全校验、`WSL_UTF8=1`）读取 `$HOME/.claude/projects/<encoded>/<session>.jsonl` 并复用现有解析器；失败返回 `None`。

## 边界

- resume 降级为“清除恢复点 + 下次发送自动 handoff”，不自动重发失败消息。
- 中间位置 fork 改为 DB 前缀 + handoff；仅末尾分叉保留原生 fork（Claude `--fork-session` / Codex `thread/fork` / Pi `--fork`）。
- WSL transcript 读取为同步调用，依赖 `wsl.exe` 可用；发行版不可用或文件不存在时回退为无历史计量。
- 进程树清理、lossy 行读取、握手超时、配置命令响应确认、能力矩阵与版本兼容仍属 Phase 3。

## 后果

- 失效恢复点不会无限重试旧会话，下一次发送自动基于历史对话开启新线程；切换 Agent 的未决状态、profile 与交接来源得到一致处理。
- 中间位置分叉的 Agent 上下文与 UI 历史截断点一致；Codex 多问题决策逐题回传；WSL 会话的 Claude 计量基线、附件提示词与 Codex 图片路径可用。
- 新增测试覆盖：`clear_session_external_id`、切换清理未决项/状态、`pending_resume` 降级与握手清除、handoff 工具摘要与同 Agent 措辞、`pending_agent_handoffs` 持久化、fork 原生上下文判定、Codex 多问题/自由文本作答与 WSL 图片路径、WSL 提示词附件转换、`map_windows_path_to_wsl`、WSL transcript 参数构造。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-24 | 初版 | 记录 Agent 衔接 Phase 2 修复范围 |
