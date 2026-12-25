# ADR-024 新用户 Agent 检测与引导安装

| 项 | 内容 |
| --- | --- |
| 状态 | 已接受（用户显式确认） |
| 日期 | 2026-12-25 |
| 关联规范 | `specs/project.md` P2 / P3 / P7 / P8 / P9 · `specs/rust-core.md` C5 / C7 |

## 背景
新用户首次启动 ArcPi 时，虽然数据库会静默写入 3 个默认 Profile（`Claude Code`、`Codex`、`Pi`）并触发后台静默版本探测，但如果本机未安装对应 CLI，探测失败会被静默吞掉；界面仅显示「未检测 / 未检测版本」，发送消息遇到 `ProfileExecNotFound` 也仅返回裸错误，缺乏安装指引、前置依赖检查与一键在内置终端中执行的闭环体验。

## 决策
参考 Kettu 的引导体验并结合 ArcPi 已内置 ConPTY 交互式终端（ADR-023）的特点，采用**轻量、透明、零新增依赖、零表结构变更**方案：

1. **编译期静态白名单清单（`arcpi-contract::agent`）**
   - 定义 `AgentInstallEnv`（`Windows` / `Wsl`）、`InstallDepKind`、`InstallShellKind`、`AgentInstallRoute`、`AgentInstallGuide` 与 `agent_install_guide(kind, env)`。
   - 所有安装命令与官方文档 URL（强制 `https://`）均为静态编译期常量，绝不拼接用户输入，不含任何跳过审批参数（P8）。
   - Windows 下 Claude Code 不提供 npm 路线（仅生成 `.cmd` 垫片），Pi 不提供交互式脚本路线（推荐使用 `npm install -g --ignore-scripts @earendil-works/pi-coding-agent`）。

2. **免重启路径发现与前置依赖探测（`arcpi-adapters`）**
   - `resolve_executable_in_dirs` / `resolve_command_in_dirs` 在扫描进程继承 `PATH` 未命中时，按顺序回退扫描 Windows 常见官方安装目录：
     1. `%USERPROFILE%\.local\bin`
     2. `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin`
     3. `%USERPROFILE%\.pi\agent\bin`
     4. `%APPDATA%\npm`
     5. `%ProgramFiles%\nodejs`
   - 补齐 `npm` 的 `node_modules\npm\bin\npm-cli.js` 数组传参直连解析，以及 `powershell` 使用 `-NoProfile -NonInteractive -Command $PSVersionTable.PSVersion.ToString()` 的安全版本探测（C5）。

3. **透明确认弹窗 + 复用内置 ConPTY 终端（`arcpi-ui`）**
   - 任何「安装」点击均先打开 `AgentInstallModal`，展示目标环境（本机 / WSL 发行版）、白名单路线单选（标出推荐项）、前置依赖实时探测结果、只读完整命令预览、复制命令、官方文档外链（受 `browser_open_external` 控制）与「指定已有路径」。
   - 用户确认后调用 `run_agent_install_in_terminal`，在右侧面板新建独立终端标签并写入静态白名单命令；支持交互输出与装完后在同一终端运行 `claude` / `codex` / `pi` 完成登录（ArcPi 不接触任何 API Key / Token，符合 P9）。

4. **三处引导入口**
   - 新建对话页空态引导卡：仅在 `initial_probe_done && !install_guide_dismissed && !has_any_verified_local_agent()` 时展示，任一 Agent 检出版本后自动隐藏。
   - 「设置 → 智能体」与首页「bot」视图：新增「全部检测」与未检出行的「安装」按钮。
   - 对话页 `ProfileExecNotFound` 专项提示条：记录 `ChatThread.missing_cli`，提供「安装 {Agent}」与「修改路径」按钮，恢复或重发成功后自动清除。

## 分层与安全边界
- `arcpi-contract` 零 IO，仅承载纯静态数据与校验。
- `arcpi-ui` 不直接 spawn 子进程（P3），所有依赖探测、CLI 探测与安装终端执行均经 `SessionRuntime` 代理。
- 零新增第三方 crate（P7），零 SQLite 迁移（C7），不影响既有 `V001__init.sql` / `V002__remote.sql`。

## 后续演进
- 若后续需要无终端静默安装或版本过低一键升级，可在同一白名单结构上扩展后台任务与进度回传。
- 若后续引入更多 Agent（如 OpenCode），只需在 `agent_install_guide` 中补充对应静态定义。
