# ADR-016：Codex / Pi 协议接入对齐与实时模型配置

- **状态**：已采纳
- **日期**：2026-12-23
- **关联**：`specs/project.md` P3 / P4 / P7 / P8；`specs/rust-core.md` C1 / C5 / C8；`docs/decisions/ADR-015-Claude-Code协议接入与实时模型配置.md`

## 背景

ArcPi 已有统一契约 `AgentCommand::SetModel / SetPermissionMode / SetEffort / SetFastMode / SetUltracode` 与 `AgentEvent::SessionConfig`，但只有 Claude Code 对齐了真实 CLI 协议，Codex 与 Pi 仍存在与 Kettu 参考实现及本机 CLI 不一致之处：

- Codex 启动后直接发送 `thread/start`，没有 `initialize` → `initialized` 握手；`model/list` 未调用，模型目录为空；`SetModel` / `SetPermissionMode` 为空实现；`thread/resume` 与权限/沙盒参数映射不完整；审批回传未覆盖 `permissions` / `requestUserInput`。
- Pi 启动后没有发送 `get_state` / `get_available_models` / `get_available_thinking_levels` 握手；模型目录与 thinking levels 固定或为空；`SetModel` / `SetEffort` 未走 RPC；`InterruptTurn` 未先清空队列；`--model` / `--thinking` 启动参数未传入。
- UI 模型弹窗按 Agent 取实时目录时只缓存了 Claude，Codex / Pi 新会话仍回退到过期硬编码预设（`gpt-5.3-codex`、`pi-coder` 等）。

本机实测确认：`codex-cli 0.180.0 app-server --stdio` 支持 `initialize`（`clientInfo` + `capabilities`）、`initialized`、`model/list` 分页、`thread/start`、`thread/settings/update`、`turn/start`、`turn/steer`、`turn/interrupt`；`pi 1.11.0 --mode rpc` 支持 `get_state`、`get_available_models`、`get_available_thinking_levels`、`set_model`、`set_thinking_level`、`prompt`、`steer`、`clear_queue`、`abort`、`extension_ui_response`。

## 决策

1. **Codex 适配器（JSON-RPC 2.0）**：
   - `StartSession` 只发送 `initialize`，收到响应后依次发送 `initialized` 通知、分页 `model/list` 与 `thread/start`（或 `thread/resume`）；
   - `model/list` 结果映射为 `AgentModelInfo`（`id`、`displayName`、`description`、`supportedReasoningEfforts`、`serviceTiers` / `additionalSpeedTiers`），并缓存各模型可用 speed tiers；
   - `thread/start` / `thread/resume` 携带 `approvalPolicy`、`approvalsReviewer`、`sandbox`，权限映射为：Manual/AcceptEdits → `workspace-write` + `on-request`/`user`，ReadOnly → `read-only`，Auto → `workspace-write` + `auto_review`，FullAccess → `danger-full-access` + `never`；不默认绕过审批（P8）；
   - `turn/start` 携带 `model`、`effort`、`serviceTier`（Fast 开启时选择 fast/priority tier，否则 `default`）、`collaborationMode`（`default`）与权限/沙盒覆盖；线程建立前的用户消息先入队，绑定线程后补发；
   - `SetModel` / `SetPermissionMode` / `SetEffort` / `SetFastMode` 发送 `thread/settings/update` 并更新状态、按新模型能力校正 effort；`SetUltracode` 明确报错；
   - 支持 `turn/steer`、`turn/interrupt`、`turn/completed`、`thread/settings/updated`，解析 `item/commandExecution/requestApproval`、`item/fileChange/requestApproval`、`item/permissions/requestApproval`、`item/tool/requestUserInput` 等审批并回传 `decision` / `permissions+scope` / `answers`。
2. **Pi 适配器（`--mode rpc` JSONL）**：
   - `StartSession` 依次发送 `get_state`、`get_available_models`、`get_available_thinking_levels` 三个请求，统一按请求 `id` 关联响应；
   - `get_state` 返回 `sessionId` 时发出 `SessionStarted`，并解析当前模型 / thinking level；模型目录以 `provider/id` 为值，按 `thinkingLevelMap` 与 `reasoning` 计算可用 thinking levels；
   - `SetModel` 按 `provider/modelId` 拆分并发送 `set_model`，成功后刷新状态与 levels；`SetEffort` 发送 `set_thinking_level`（默认 `default` 时回退到当前模型可用级别）；
   - `SendUserMessage` 的 Steer 发送 `steer`，普通发送 `prompt`（带 `streamingBehavior`）；`InterruptTurn` 先 `clear_queue` 再 `abort`；
   - 启动参数支持 `--model` 与 `--thinking`（`default` 不传）；继续拒绝跳过审批类参数；
   - `SetPermissionMode` / `SetFastMode` / `SetUltracode` 明确返回不支持/需要权限门控扩展的错误，不静默成功。
3. **UI 模型弹窗与实时配置**：
   - `FmState` 新增 `codex_models` / `pi_models` 缓存，`SessionConfig` 按会话 Agent 类型写入对应缓存与线程 `model_catalog`；
   - 新会话与活跃会话均按当前 Agent 读取 `thread.model_catalog` → 对应 Agent 缓存；目录为空时 Claude 使用 `default/opus/sonnet/haiku/fable` 兜底，Codex / Pi 只显示 `Default`（CLI 默认模型），不再使用过期硬编码模型；
   - Effort 根据 `supported_effort_levels` 生成并校正；Fast 仅在模型支持 speed tier 或当前 Fast 状态非 off 时显示（无目录时仅 Claude 默认显示）；Ultracode 仅 Claude 显示；
   - 活跃会话切换模型 / 权限 / Effort / Fast 分别下发对应 `AgentCommand`，并更新启动快照；`switch_active_chat_model` 的目录兜底同样按 Agent 选择缓存。
4. **测试**：
   - Codex 单测覆盖握手顺序与参数、`model/list` 目录与 `turn/start` 设置、`thread/settings/update`、审批与流式事件；Pi 单测覆盖三个握手请求、模型/levels 映射、`set_model` / `set_thinking_level`、`steer`、`clear_queue`+`abort` 与扩展 UI 回传；
   - 更新 `tests/fixtures/fake_cli.ps1` 使伪 CLI 按真实握手顺序响应 Codex 与 Pi，进程级集成测试继续通过。

## 后果

- Codex 与 Pi 会话启动后即可从 CLI 获取真实模型目录、Effort 选项与（Codex）Fast 能力；在活跃会话中切换模型/配置会实际下发协议命令。
- 未引入 Node/SDK 或新第三方 crate（P7）；Pi 权限门控扩展尚未内置，Pi 的权限模式切换会如实报错而不是静默忽略。
- Codex 子 Agent 用量事件、多 speed tier 手动选择与 Pi 权限门控扩展可作为后续迭代。
