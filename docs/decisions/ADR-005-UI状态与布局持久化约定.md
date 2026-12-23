# ADR-005：UI 状态、布局与侧栏操作持久化约定

- **状态**：已采纳（2026-12-22）
- **涉及**：`crates/arcpi-ui/src/ui_store.rs`、`live_session.rs`、`fm_state.rs`、`shell.rs`；`crates/arcpi-core/src/services/*`、`state_machine.rs`

## 背景

Claude Code 主链路落库后，设置页、布局、侧栏项目/会话操作与 Profile 仍需持久化；同时存在超大 UI 文件、同名会话标签键碰撞、孤儿恢复绕过状态机、进程退出码缺失等问题。需要在冻结表结构（`V001__init.sql`）不变的前提下统一约定。

## 决策

1. **冻结表结构不变**：不新增迁移。UI 专属偏好写入既有 `app_settings` 键值表（`ui_state` JSON）；布局写入既有 `layout_state`（`id='main'`）。
2. **`ui_state` 内容**：设置页开关与 `tab_strip_place`、侧栏宽度、双窗格开关、右侧面板开关/自定义宽度、项目级偏好（置顶/归档/排序/显示归档会话，按项目路径为键）。
3. **`layout_state` 映射**：`sidebar_collapsed` 对应侧栏折叠；`panes` 保存最多 4 个已打开的真实会话 `SessionId`；`maximized_pane_id` 保存当前活跃会话；`split_ratios[0]` 保存侧栏宽度（px）；`active_space_id` 保存当前活跃标签所属 Space。
4. **写盘时机**：`ArcPiShell::render` 前做快照脏检查，仅在快照变化且未处于拖拽（侧栏/右侧栏拖动）时写入，避免逐帧写库；启动时恢复并打开上次会话标签。
5. **侧栏映射**：
   - 此电脑与 WSL `HostProject` 均对应 SQLite Space（`HostProject.db_space_id`）；WSL 项目规范化为 `\\wsl.localhost\<distro>\...` 后以该路径作为 `spaces.root_dir` 落库，重启时按 `wsl_target_for_path` 识别并恢复到 `HostKind::Wsl`（ADR-013）；
   - 项目新增/重命名/删除映射 `ensure_space_and_profile` / `rename_space` / `soft_delete_space`，撤销走 `restore_space`；
   - 会话重命名/置顶/归档/删除映射 Core 对应方法（含 `soft_delete_session` / `restore_deleted_session`），撤销动作由 `FmState::undo_last` 返回并由 Shell 同步 Core；
   - 项目归档/置顶/排序属 UI 分组状态，存于 `ui_state`。
6. **会话线程身份**：真实 Claude 会话在 `chat_threads` 与 `PaneTab` 中以 `SessionId` 字符串作为线程键（`PaneTab.thread_key` / `chat_key()`），Mock/文件标签回退显示路径，消除同名标题碰撞。
7. **状态机与恢复**：工具调用与审批决议新增 `next_tool_call_status` / `next_approval_decision` 单一入口；`recover_orphans` 逐会话经 `StartupRecover` 校验；`TurnCompleted` 在仍有未决审批时由 `ClaudeLiveStore` 记录待完成标记，最后一条审批决议后补完 `Running → Done`。
8. **流式写盘（C10）**：助手消息草稿在内存累积，按 ≥500ms 批量刷新同一行，回合结束/中断/退出强制终刷。

## 后果

- 重启后可恢复设置、侧栏宽度/折叠、项目分组偏好与最多 4 个会话标签，并继续 `--resume` 对话。
- 不改变任何 SQLite 表结构，不违反门禁 2 冻结清单。
- 后续若需持久化更多 UI 字段，优先扩展 `PersistedUiState` 的向后兼容字段（`#[serde(default)]`）。
