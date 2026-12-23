# ADR-013：本机 WSL2 子系统集成

- **状态**：已采纳
- **日期**：2026-12-23
- **关联**：`specs/project.md` P1 / P2 / P3 / P5 / P7；`specs/rust-core.md` C1 / C5 / C8；`docs/01-需求/PRD.md`；`docs/02-架构/架构设计.md`

## 背景

ArcPi 的目标平台为 Windows x64。日常开发中大量项目位于本机 WSL2 发行版内，Windows 路径 `\\wsl.localhost\<distro>\...` 无法直接作为 Windows 侧 Agent CLI 的工作目录，且 UI 需要一种不依赖 SSH、不内置终端模拟器的目录选择方式。设置页已有 `remote_wsl_auto_detect` 开关，但此前没有真实行为。

## 决策

1. **纯路径与名称逻辑下沉到 `arcpi-contract`**：新增 `crates/arcpi-contract/src/wsl.rs`，提供 UNC 路径解析/规范化（`\\wsl.localhost\`、`\\wsl$\`、`\\?\UNC\`）、POSIX 路径到规范 UNC 映射（`map_wsl_path_to_canonical_unc`）、`/mnt/<drive>/...` 的 Windows 路径映射（保留为纯工具函数）、WSL 发行版名称安全校验、面包屑/父目录计算，以及 Windows Agent 可执行名到 WSL CLI 名的归一化（`normalize_wsl_agent_executable`）。该模块不执行任何 IO，遵守 P5 与分层边界。
2. **WSL 项目路径统一为规范 UNC**：`normalize_wsl_project_input` 对所有 POSIX 路径（含 `/mnt/<drive>/...`）生成 `\\wsl.localhost\<distro>\...`；`/mnt/e/proj` 仍以 `/mnt/e/proj` 作为 WSL 内 cwd 启动，不转换成 `E:\proj`，避免出现 "host=WSL 但路径不是 UNC" 的不可启动项目。项目根目录存入 SQLite `spaces.root_dir`，重启后依据 `wsl_target_for_path` 识别并恢复到 `HostKind::Wsl`。
3. **适配器只通过可信 `wsl.exe` 调用**：`crates/arcpi-adapters/src/wsl.rs` 优先解析 `%SystemRoot%\System32\wsl.exe`，设置 `WSL_UTF8=1`，兼容解码 UTF-16LE 与 UTF-8 输出；探测发行版时过滤 `docker-desktop` / `rancher-desktop` 等内部发行版。启动 Agent/终端统一使用参数数组 `wsl.exe -d <distro> --cd <posix> --exec ...`（C5，不拼接 shell 字符串），Agent 通过固定 `sh -c` shim 查找常见 PATH 并以 `$1 "$@"` 传递参数；目录浏览通过固定只读 `sh` 脚本列出子目录并检测 `.git`。停止会话仅用 `taskkill /T /F /PID` 终止当前 `wsl.exe` 进程树，绝不调用 `wsl --shutdown` / `--terminate` 影响其他应用。
4. **UI 异步消费，不阻塞主线程**：`SessionRuntime` 新增 `list_wsl_distros_async` / `list_wsl_dirs_async` / `probe_wsl_executable_async` 及对应结果通道，由 `arcpi-app` 的 `ProcessRuntimeBridge` 在后台线程调用适配器；UI 轮询器消费结果并更新设置页与「添加 WSL 项目」应用内目录浏览器。`remote_wsl_auto_detect` 控制打开 WSL 项目选择器时是否自动探测发行版，用户也可手动点击刷新。
5. **Profile 检测按项目宿主路由**：Profile 的「检测」按钮在活跃项目为 WSL 时调用 `probe_wsl_executable_async`（先归一化可执行名，再在对应发行版内执行 `--version`），否则保持 Windows 本机探测。
6. **文件与终端联动**：右侧终端打开 WSL UNC 目录时自动进入对应发行版的 `sh`；右侧文件面板与主文件工作区继续通过 Windows 文件系统访问 `\\wsl.localhost\...`（仅只读边界，不变更 ADR-004）。WSL 项目路径在添加/恢复/比较时做规范化，避免 `\\wsl$\` 与 `\\wsl.localhost\` 产生重复项目。
7. **安全边界不变**：默认审批保持 Manual，不新增跳过审批参数；不读取/持久化/打印 API Key / Token；WSL 发行版名称必须通过安全字符与路径穿越校验后才可作为 `-d` 参数或 UNC 段；未引入第三方 crate（P7），未突破 P6 终端限制（WSL 终端仍为逐行 `sh`，非 ConPTY）。

## 后果

- 用户可在侧栏「WSL」区块通过应用内目录浏览器选择发行版内目录并添加项目；项目会作为 Space 持久化，重启后仍保持在 WSL 分组并可续聊；Profile 检测、会话发送与右侧终端均在 WSL 发行版内运行对应 CLI / `sh`。
- `/mnt/<drive>/...` 项目保留在 WSL 内执行，不会错误映射为 Windows 盘符路径。
- Git 面板对 WSL 项目通过 `arcpi-core::git_service` 调用 `wsl.exe -d <distro> --cd <posix> --exec git` 在发行版内执行状态、Diff、分支与 Worktree 操作（参见 ADR-014）；远程 SSH/WSL daemon 不在本决策范围内。
- 本机未安装 `wsl.exe` 或目标发行版内未安装 Agent CLI 时，界面给出明确错误提示，不影响本机项目使用。
