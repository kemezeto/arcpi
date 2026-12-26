# ADR-015：Claude Code 协议接入对齐与实时模型/会话配置

- **状态**：已采纳
- **日期**：2026-12-23
- **关联**：`specs/project.md` P3 / P4 / P7 / P8；`specs/rust-core.md` C1 / C5 / C8；`docs/decisions/ADR-014-显式权限模式与适配器协议补齐.md`

## 背景

此前 Claude Code 通过 `claude -p --input-format stream-json --output-format stream-json ...` 直接启动，但存在与 Kettu / Claude Agent SDK 的实际协议不一致之处：

- 错误地传入 `--permission-prompt-tool stdio`：Claude CLI 2.1.332 将该参数定义为 MCP tool 名，而不是 stdio 通道；
- 没有发送 `control_request subtype:"initialize"` 握手，模型列表使用硬编码 `MODEL_PRESETS`，无法反映 CLI 实际提供的模型（如 `default` / `opus` / `sonnet` / 自定义 provider 模型及各自 `supportedEffortLevels`）；
- `SetModel` / `InterruptTurn` 使用固定 `request_id`，且不处理 CLI 返回的 `control_response`；
- 活跃会话切换权限模式只修改本地 UI 状态，不下发 `set_permission_mode`；
- Effort / Fast / Ultracode 控件仅存在于界面，未传给 CLI；
- 忽略 `system/status` 中的 `permissionMode` 等实时状态。

本机 `claude 2.1.332` 实测确认：`--permission-prompts host` + stream-json 控制通道可用；`initialize` 返回 `models`、`current_permission_mode`、`fast_mode_state`、`claude_code_version`；`set_model` 返回实际解析模型；`set_permission_mode` 返回规范化 mode 并产生 `system/status`；`apply_flag_settings` 返回成功。

## 决策

1. **启动参数与 Kettu/CLI 对齐**：
   - 移除 `--permission-prompt-tool stdio`，保留 `--permission-prompts host`；
   - 增加 `--setting-sources user,project,local`、`--replay-user-messages`、`--forward-subagent-text`；
   - `effort` 通过 `--effort` 传入；
   - 默认模型为 `default` 时不传 `--model`；
   - 仅在用户显式选择 `FullAccess` 时追加 `--allow-dangerously-skip-permissions`（默认仍为 Manual，遵守 P8）。
2. **契约扩展**：
   - `AgentCommand::StartSession` 增加可选 `effort`、`fast_mode`、`ultracode`；
   - 新增 `AgentCommand::SetPermissionMode` / `SetEffort` / `SetFastMode` / `SetUltracode`；
   - 新增 `AgentModelInfo` 与 `AgentEvent::SessionConfig { models, current_model, permission_mode, fast_mode_state, claude_code_version }`。
3. **Claude 适配器控制通道**：
   - 启动后由 `encode_command(StartSession)` 发出 `initialize` 请求，如有初始配置再发 `apply_flag_settings`；
   - 所有控制请求使用递增唯一 `request_id`，记录待响应类型；解析 `control_response` 的成功/失败与实际 payload；失败以 `ProtocolWarning` 上报；
   - 解析 `initialize` 的实时模型目录与权限/Fast 状态，`set_model` 后更新实际解析模型，`set_permission_mode` 后更新权限模式；同时解析 `system/status` 的 `permissionMode`。
4. **右下角模型按钮与配置面板（对齐 Kettu `AgentModelPicker`）**：
   - 活跃会话与新会话共用实时模型目录；无目录时 Claude 使用 `default/opus/sonnet/haiku/fable` 兜底；
   - 显示当前模型 `displayName`，默认模型显示为默认项；切换模型向活跃会话发送 `SetModel`，并按新模型 `supportedEffortLevels` 校正 effort；
   - 活跃会话 footer 补齐 Effort / Fast / Ultracode 控件（按模型能力显示/隐藏），分别发送 `SetEffort` / `SetFastMode` / `SetUltracode`；
   - 活跃会话权限按钮使用会话真实模式，切换发送 `SetPermissionMode`；新会话继续修改草稿并在启动时传入；
   - 会话配置快照扩展 effort / fast_mode / ultracode 随 `ui_state` 持久化，重启恢复。
5. **测试**：
   - 新增 Claude 全回合 JSONL fixture（`tests/fixtures/claude_full_turn.jsonl`）与协议单测：启动参数、initialize/模型目录、set_model、set_permission_mode、control_response 错误、system/status 权限模式；不依赖外网或真实付费调用。

## 后果

- Claude Code 接入遵循 CLI 2.1.332 的真实 stream-json 控制协议，不引入 Node/SDK 或新第三方 crate（保持 P7）。
- 模型按钮展示与切换来自实时模型目录；切换模型会同步校正 effort，权限模式、Effort、Fast、Ultracode 可实际下发并持久化。
- 仍受限于当前 UI 单进程模型；子 Agent 卡片、PostModelSwitch hook 同步、`--fork-session` 真实上下文分叉等留待后续迭代。

## 修订补充（2026-12-26）

- 经本机与 WSL `claude 2.1.337` 实测确认：仅有 `--permission-prompts host` 而缺少 `--permission-prompt-tool stdio` 时，CLI 内部 `permissionPromptToolName() === "stdio"` 为假，会在约 60–90ms 内直接自动拒绝需审批工具而不会向宿主发出 `control_request / can_use_tool`。
- 因此恢复 `--permission-prompt-tool stdio` 并与 `--permission-prompts host` 同时传入（与 `@anthropic-ai/claude-agent-sdk` 启用 `canUseTool` 回调时的实际启动参数一致）；同时在允许响应中回传原始 `updatedInput` 对象以确保 schema 校验通过。
