# ADR-022：Agent 衔接 P2 收尾（Pi WSL 门控、能力矩阵接入、WSL transcript 超时）

- **状态**：已采纳
- **日期**：2026-12-24
- **关联**：`crates/arcpi-adapters`、`crates/arcpi-ui`；ADR-018~ADR-021；Agent 衔接修复后复查

## 背景

复查剩余 P2 中，本轮可安全落地的三项：Pi 在 WSL 下仍无权限门控（非 FullAccess 拒绝启动）、能力矩阵只驱动了 Fast/Ultracode 未接入其余 UI 点、WSL Claude transcript 读取使用同步 `wsl.exe output()` 且无超时。其余项（ProtocolWarning 持久化、transcript 全异步、版本自动探测、WSL 进程树实机验证）依赖并行进行中的 `arcpi-host`/远程 UI 迁移或实机环境，本轮暂缓。

## 决策

1. **Pi WSL 权限门控**
   - `PiAdapter::build_spawn_args` 对本机与 WSL 统一调用 `install_pi_permission_gate` 生成模式文件与 `arcpi-permission-gate.mjs`。
   - WSL 场景通过 `arcpi_contract::map_windows_path_to_wsl` 将扩展与模式文件路径转换为发行版内 `/mnt/<drive>/...`，`-e` 传 Linux 路径；路径无法映射时返回 `AdapterProtocolError`（fail closed）。
   - `PiAdapter` 新增 `spawn_env_pairs`：`ARCPI_PI_PERMISSION_FILE` 使用实际可被 Pi 进程读取的路径（WSL 为 Linux 路径），并追加 `WSLENV`（保留既有值并确保包含 `ARCPI_PI_PERMISSION_FILE`）使 `wsl.exe` 转发该环境变量。
   - `SetPermissionMode` 在 WSL 下继续写回同一 Windows 模式文件，扩展经 `/mnt/...` 读取；`impl Drop for PiAdapter` 删除会话模式文件，避免 `%LOCALAPPDATA%\ArcPi\pi-extensions\mode-*.txt` 累积。
2. **能力矩阵接入剩余 UI**
   - `background_dock.rs`：子 Agent 任务栏停止按钮按 `AgentCapabilities::supports_subagent_stop` 控制显隐。
   - `new_chat_popovers.rs` 权限菜单：活跃会话中按 `supports_permission_switch` 守卫，当前 Agent 不支持运行时切换时提示而不下发命令（当前三家均为 true，作为契约守卫）。
3. **WSL Claude transcript 有界超时**
   - `read_wsl_transcript` 启动 `wsl.exe` 后用独立线程排空 stdout/stderr，`wait_child_with_timeout` 最长等待 `WSL_TRANSCRIPT_TIMEOUT = 5s`；超时则 `kill` + `wait` 并返回 `None`。
   - 抽取 `wait_child_with_timeout` 并补单测（快速命令返回状态、慢命令被终止）；仍为同步调用，但最坏阻塞从无界收敛为 ≤5s。

## 边界

- ProtocolWarning 持久化/聊天时间线、WSL transcript 全异步预取、版本兼容自动探测、WSL 进程树实机验证与真实登录态端到端验收本轮未做，待并行迁移合并或实机环境可用后处理。
- Pi WSL 门控依赖发行版默认挂载 `/mnt/<drive>` 且 WSL 内 Node 可读取该路径；未在实机 WSL 发行版验证，失败时表现为扩展无法加载（需人工验收确认）。
- `wait_child_with_timeout` 超时后只保证终止直接子进程；其管道由读线程持有，随进程结束回收。

## 后果

- Pi 在 WSL 下支持全部权限模式门控，不再被限制为仅 FullAccess；会话结束清理模式文件。
- 子 Agent 停止按钮与权限切换入口改由契约能力矩阵驱动，后续接入 Codex/Pi 子任务或限制能力时无需散落修改 UI。
- WSL transcript 读取遇到卡死的 `wsl.exe` 会在 5 秒内放弃并回退为无历史计量，避免无限阻塞发送首条消息。
- 新增测试：Pi WSL `/mnt/...` 扩展参数 + Linux 模式路径 + `WSLENV` 转发、`SetPermissionMode` WSL 写回、PiAdapter Drop 删除模式文件、`wait_child_with_timeout` 正常/超时路径。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-24 | 初版 | 记录 Agent 衔接 P2 收尾项 |
