<p align="center"><img src="./assets/arcpi-logo.svg" alt="ArcPi" width="96" height="96"></p>

<h1 align="center">ArcPi</h1>

<p align="center"><strong>Windows 原生多 Agent 一站式专注工作台</strong></p>

<p align="center">用 Rust + GPUI 原生 GUI 把 <strong>Claude Code</strong>、<strong>Codex</strong>、<strong>Pi</strong> 以及 Gemini、OpenCode、Copilot、Qwen、Kimi、Cursor 等 <strong>ACP 生态 Agent</strong> 放进同一个窗口并排运行；通过结构化 JSON / JSON-RPC 协议直连，并集成 MCP 与 Skill 托管、高速 Git 工作台、ConPTY 交互终端、用量看板、端到端加密远程控制、多主机互连与 Android 伴生端。</p>

<p align="center"><img src="https://img.shields.io/badge/platform-Windows%20x64-0078D6?style=flat-square" alt="Platform"> <img src="https://img.shields.io/badge/Rust-1.100.1-DEA584?style=flat-square" alt="Rust"> <img src="https://img.shields.io/badge/UI-GPUI%200.3.0%20%2B%20gpui--component%201.1.0-2F80ED?style=flat-square" alt="UI"> <img src="https://img.shields.io/badge/license-AGPL--3.0--only-blue?style=flat-square" alt="License"></p>

![ArcPi 主工作区：左侧导航与常用瓷砖、中间结构化对话流与大纲轨道、底部权限与模型状态栏](./assets/screenshots/01-hero-workspace.png)

---

## 为什么做 ArcPi

在 Windows 上同时跑多个编码 Agent 时，命令行窗口很难一眼看清「谁在跑、谁卡在审批、谁已完成」。ArcPi 追求克制、流畅、专注的原生桌面体验：

- **纯原生 GPU 桌面界面**：基于 Rust + GPUI `0.3.0` 与 `gpui-component 1.1.0` 构建，内置轻量 ConPTY 交互终端与文件快速预览/轻编辑，兼具原生性能与完整工作流。
- **结构化协议直连**：原生对接 Claude Code（`stream-json`）、Codex（`app-server`）、Pi（`rpc`），并以统一 ACP（Agent Client Protocol）适配器接入更多 Agent，流式输出、思考过程、工具调用、审批决策与文件变更一目了然。
- **一站式 Agent 拓展管理**：内置 40 个官方 MCP 连接器目录、官方 MCP Registry 在线搜索、MCP 自托管 OAuth 与本地代理、Skills 托管库，并对 Claude Code / Codex / Pi 做带账本防覆盖的安全同步。
- **本地单文件持久化**：会话、项目、布局、设置与拓展账本存储在 `%LOCALAPPDATA%\ArcPi\`（SQLite WAL），重启自动恢复，支持 `--resume` 续聊。
- **默认安全边界**：不读取、不保存、不打印 API Key / Token，复用各 CLI 自身登录态；默认权限模式为手动确认，不默认跳过审批；OAuth 令牌经 Windows DPAPI 加密落盘。
- **不止一台电脑**：支持本机 WSL2、局域网/中继远程控制、多主机互连会话代理与无头宿主 `arcpi-hostd`，并附带原生 Android 伴生端。

---

## 功能截图

### 主工作区：导航、常用瓷砖与结构化对话流

左侧为「主页 / 拓展 / 用量」主导航、「常用」会话瓷砖区以及「此电脑 / WSL / 远程主机」分节项目树；中间为结构化对话流（思考过程折叠、Markdown 与表格渲染、大纲轨道、会话滚动定位）；底部输入栏集合权限模式、模型选择、运行态与宿主 / 分支状态。

![ArcPi 主工作区：左侧导航与常用瓷砖、中间结构化对话流与大纲轨道、底部权限与模型状态栏](./assets/screenshots/01-hero-workspace.png)

### 多会话并排分屏与广播

支持左右 **2~4 栏**并排显示多个会话，每栏拥有独立的标题栏、滚动位置与输入草稿，可拖动分隔条调整比例，使用 `Ctrl+1~4` 快速聚焦，或通过 `Ctrl+Enter` / 广播按钮把同一条指令同时发给全部会话。顶部会话标签支持拖拽或右键固定到左侧「常用」瓷砖区。

![ArcPi 双栏并排分屏：两个独立会话、各自标题栏与独立输入草稿](./assets/screenshots/02-split-panes.png)

### 可控的权限模式与人工审批

底部输入栏内置权限模式切换器（`Shift+Tab` 快捷切换），支持 **编辑前询问 / 接受编辑 / 仅计划 / 自动 / 完全访问**，默认固定为人工确认模式；Claude Code、Codex、本机 Pi 与 ACP Agent 的工具审批卡片均已打通，配合标题栏「待审批 N」角标与桌面悬浮球提醒，帮助你在并行任务中及时响应。

![ArcPi 权限模式切换弹窗：编辑前询问、接受编辑、仅计划、自动（由 Pi 决定是否授权）、完全访问](./assets/screenshots/03-permission-modes.png)

### 右侧拓展栏：高速 Git 工作台、Diff 预览与 ConPTY 终端

右侧拓展栏按会话标签独立隔离，集成完整 **Git 工作台**（虚拟滚动变更树、暂存/提交/Amend/撤销/拉取/推送/同步、分支管理、按需懒加载提交历史、Worktree）、基于 `gpui-component` 的 **Diff 预览**（行内/并排切换、词级高亮、后台批量预取 0 ms 秒开缓存与加载骨架屏）、**文件浏览**（搜索、预览轻编辑、复制路径、终端打开）、完整 **ConPTY 交互式终端**（支持独享当前面板最大化运行）与**网页外链**入口。

![ArcPi 右侧 Git 面板：分支选择、工作区变更、提交历史、提交信息与「提交全部 / 提交并推送」](./assets/screenshots/04-git-panel.png)

### 用量分析看板

左侧栏独立「用量」入口，自动扫描本机与 WSL 多 Agent 日志，按时间范围与 Agent 筛选展示 **总 Token / 估算费用 / 缓存节省 / 请求数** 概览卡、每日 Token 趋势图（`BarChart`）与可排序明细表。图中为演示数据，不代表真实用量。

![ArcPi 用量看板：总 Token、估算费用、缓存占比、请求数概览卡与每日 Token 趋势柱状图](./assets/screenshots/05-usage-dashboard.png)

### 拓展：MCP 连接器、官方 Registry 搜索与 Skills

独立「拓展」页支持在本机 / WSL 主机间切换范围，包含 **MCP 服务 / 连接器 / Skills** 三个子标签。连接器内置 40 个高频官方 MCP 连接器（6 大分类），标注发布者与真实认证方式（如「远程 HTTP · OAuth」「本地 stdio」「远程 HTTP · 免密」），一键「连接 / 安装」后自动同步到 Claude Code / Codex / Pi；也可搜索官方 MCP Registry 或手动新增 MCP。

![ArcPi 拓展页：连接器卡片目录，展示 GitHub、Chrome DevTools、Sentry、Stripe 等连接器与传输/认证标签](./assets/screenshots/06-extensions-connectors.png)

### 设置 → 智能体：原生 + ACP Agent 目录

「设置 → 智能体」展示全部内置 Agent 目录，标注协议（`stream-json` / `app-server` / `rpc` / `ACP`）、默认命令与探测到的版本，支持一键「启用」、安装引导与自定义 ACP Agent。

![ArcPi 设置 → 智能体：Claude Code、Codex、Pi、Gemini CLI、OpenCode、GitHub Copilot、Qwen Code、Kimi Code 目录](./assets/screenshots/07-settings-agents.png)

<!--
推荐后续补充的截图（放入 assets/screenshots/ 后取消注释即可）：
- 08-extensions-mcp.png        「拓展 → MCP 服务」列表（已托管服务、同步状态、探活结果）
- 09-extension-oauth.png       连接器 OAuth 连接向导 / 已连接状态（不显示任何令牌）
- 10-extensions-skills.png     「拓展 → Skills」列表与同步目标
- 11-onboarding-welcome.png    首次启动 3 步欢迎向导（检查 Agent）
- 12-home-checklist.png        主页 5 步快速上手进度清单
- 13-model-switcher.png        模型/Agent 切换弹窗（左侧 Agent 图标轨 + 模型/Effort）
- 14-hosts-remote.png          「设置 → 远程控制」已连接远程主机 + 配对二维码/短码
- 15-host-switcher.png         侧栏主机切换下拉菜单与远程项目树
- 16-terminal-solo.png         右侧 ConPTY 终端独享最大化
- 17-floating-ball.png         桌面悬浮球（运行中/待审批/完成角标）
- 18-quick-preview.png         文件快速预览与轻编辑弹窗
- 19-welcome-dark.png          深色 / 浅色 / 灰色主题主工作区
-->

---

## 核心特性

| 领域 | 能力概览 |
| --- | --- |
| **多 Agent 适配** | 内置 12 种 `AgentKind`：原生协议接入 **Claude Code**（`stream-json`）、**Codex**（`app-server --stdio`）、**Pi**（`--mode rpc`）；统一零依赖 **ACP 适配器** 接入 **Gemini、OpenCode、Copilot、Qwen、Kimi、Cursor、Codebuddy、Trae** 及用户自定义 ACP CLI；复用 CLI 自身登录态，模型/Effort 实时切换，审批卡片统一打通 |
| **新用户引导** | 首次启动 3 步轻量欢迎向导（检查本机 Agent → 添加项目 → 开始对话）＋主页 5 步实时进度清单；自动探测已安装 Agent 并提供引导安装 |
| **MCP 与 Skill 托管** | 独立「拓展」页含 **MCP 服务 / 连接器 / Skills** 三个子标签：托管库 CRUD、多源发现与一键导入、按 Agent 账本防覆盖同步（写前备份、冲突跳过）、Codex `config.toml` 无损编辑、连接探活、项目 `.mcp.json` 审批、密钥脱敏（保留 `${ENV_VAR}` 引用） |
| **连接器与 OAuth 代理** | 内置 40 个高频官方 MCP 连接器（6 大分类、真实认证/传输标注）、官方 MCP Registry 在线搜索（24h 本地缓存、离线降级）；支持标准 **OAuth 2.1**（DCR + PKCE + 回环回调）、**DPAPI 加密令牌库**与本地 HTTP/SSE 代理，统一服务各 Agent CLI |
| **本机 WSL2 项目** | 自动探测本机 WSL2 发行版、应用内 POSIX 目录浏览器、WSL 项目直连 Agent/终端/Git、`/mnt/<盘符>` 保持 WSL 内执行，项目与重启恢复持久化 |
| **富文本对话与渲染** | 接入 `gpui-component` `TextView`（跨段落/列表/表格原生拖选复制、流式逐词平滑淡入）；块级与行内 LaTeX 公式；代码块与执行过程卡片统一复制按钮与 Toast；长回复折叠与历史分页加载；会话内查找与导出 |
| **高速 Git 工作台** | Winc 风格极简高速侧栏：`uniform_list` 虚拟滚动、平铺/目录树视图、完整暂存/取消暂存/回滚/提交/Amend/撤销/Fetch/Pull/Push/Sync、分支切换与新建、提交历史按需懒加载、Worktree；Diff 预览接入 `gpui-component` `Diff`（行内/并排、虚拟滚动、词级高亮）与后台预取缓存 |
| **ConPTY 终端与轻编辑** | `arcpi-pty` 完整交互式终端（`cmd` / PowerShell / WSL，支持独享终端面板、查找、Kitty 内联图片）；文件快速预览接入 `gpui-component` `Editor`（预览上限 256KB、行号显示、只读/编辑切换与保存回写） |
| **用量分析看板** | 左侧栏独立「用量」入口与设置页双入口，自动扫描本机与 WSL 多 Agent 日志，估算费用与缓存节省；趋势图采用 `BarChart`，明细表采用 `DataTable`（6 列可排序、可拖拽调宽、虚拟滚动） |
| **远程控制与 Android 伴生端** | `arcpi-remote` 单端口 HTTP/WS + `Noise_IKpsk1` 端到端加密、内嵌 Web 工作台与桌面双向同步；局域网网卡选择、配对倒计时、设备在线态与主机身份重置；内置无账号零知识加密中继与原生 Android Jetpack Compose 伴生端（`android/`） |
| **多主机互连与无头宿主** | 桌面端可作为主控端连接并代理另一台 ArcPi（Windows / macOS / Linux）的会话：短码/链接/二维码配对、局域网直连 + 中继兜底、心跳与断线 `after_seq` 补帧、远端审批幂等、悬浮球联动；无头宿主 `arcpi-hostd` 可在 WSL2 / Linux 服务器原生运行 |
| **分屏与导航** | 2~4 栏并排分屏、顶部会话标签拖拽/右键固定到左侧「常用」瓷砖区、分屏广播、会话级右侧面板状态隔离、`Ctrl+K` / `Ctrl+Shift+P` 命令面板、`@` 路径补全、附件与斜杠命令 |
| **桌面集成与运维** | Windows 系统托盘、后台常驻、系统通知（点击直达会话）、最小化桌面悬浮球（运行中/待审批/完成/错误状态动画与右键快捷菜单）、开机启动项、Dark / Gray / Light 主题；SQLite 定时/手动备份、完整性检查、WAL checkpoint、5MB 日志轮转与崩溃脱敏记录 |

---

## 快速开始

### 环境要求

- **操作系统**：Windows x64
- **Rust 工具链**：`1.100.1`（`x86_64-pc-windows-msvc`）
- **Agent CLI**（至少安装并登录一个）：
  - Claude Code：`claude --version`
  - Codex：`codex --version`
  - Pi：`pi --version`
  - ACP Agent（可选）：如 `gemini --acp`、`opencode acp`、`copilot --acp` 等，可在「设置 → 智能体」中探测并启用

### 安装包

下载或构建安装包 `dist\ArcPi-Setup-0.1.0-x64.exe` 按向导安装（已打包 `vcruntime140.dll`，无需额外安装运行库）。

### 从源码运行与检查

```powershell
cargo fmt --all -- --check
.\checks\check-layering.ps1
.\checks\check-test-integrity.ps1
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p arcpi-app
```

### 无头宿主（可选，WSL2 / Linux）

```bash
cargo run -p arcpi-hostd -- --bind 127.0.0.1:4567 --name WSL-Ubuntu --space ~/code/app --auto-approve-pairing
```

在桌面端「设置 → 远程控制 → 已连接的远程主机」粘贴 `arcpi-hostd` 输出的 `arcpi://pair#...` 配对链接即可接入。

---

## 常用快捷键

| 快捷键 | 功能 |
| --- | --- |
| `Ctrl+K` / `Ctrl+T` | 打开命令面板 / 快速跳转 |
| `Ctrl+Shift+P` | 直接进入命令模式 |
| `Ctrl+1~4` | 聚焦第 1~4 栏分屏会话 |
| `Ctrl+Enter` | 将当前输入广播到全部并排会话 |
| `Shift+Tab` | 切换权限模式 |
| `Ctrl+B` | 折叠 / 展开左侧边栏 |
| `Ctrl+F` | 聚焦搜索 / 会话内查找 |
| `Space` / `F5` | 文件工作区快速预览（轻编辑）/ 刷新 |
| `Esc` | 关闭浮层 / 取消输入 |

---

## 架构与分层

项目保持严格的单向依赖（由 `checks/check-layering.ps1` 自动校验）：

```text
arcpi-app
├── arcpi-ui ──── arcpi-kit / arcpi-pty
│   ├── arcpi-host ──── arcpi-core ──── arcpi-contract
│   └── arcpi-core ──────────────────── arcpi-contract
├── arcpi-remote ────────────────────── arcpi-contract
└── arcpi-adapters ──────────────────── arcpi-contract

arcpi-hostd  # 无头宿主二进制：contract / core / adapters / host / remote

android/     # 原生 Android Jetpack Compose 伴生端（:arcpi-kit + :arcpi-app）
```

- **`arcpi-contract`**：纯契约类型、枚举、错误码、连接器目录与 MCP Registry 解析，零文件 / 网络 / 数据库 / 子进程 IO。
- **`arcpi-core`**：状态机、业务编排、SQLite 仓储（单文件 + WAL）、Git 与用量日志服务、MCP / Skill 托管与账本同步服务。
- **`arcpi-adapters`**：管理子进程并解析 Claude Code / Codex / Pi 原生协议与通用 ACP 协议，内置 WinHTTP 客户端、MCP OAuth 与本地代理；原始 CLI JSON 字段不泄漏出适配器 crate。
- **`arcpi-pty`**：ConPTY 伪终端封装与 VT 解析，支撑右侧完整交互式终端。
- **`arcpi-remote`**：单端口 HTTP/WS、`Noise_IKpsk1` 加密协议、配对载荷、无账号中继与内嵌 Web 工作台。
- **`arcpi-host`**：宿主 RPC 与多主机会话代理抽象，供桌面端与 `arcpi-hostd` 共用。
- **`arcpi-hostd`**：无 GPUI 依赖的无头宿主，适合 WSL2 / Linux 服务器。
- **`arcpi-kit`**：主题令牌、图标资源与通用无业务 UI 组件。
- **`arcpi-ui`**：GPUI + `gpui-component` 原生视图与交互，禁止直接依赖 `arcpi-adapters` 或 `rusqlite`。

---

## 数据与安全

- **本地数据**：会话/项目/布局数据库 `%LOCALAPPDATA%\ArcPi\data\arcpi.db`；拓展托管库、同步账本、备份与 OAuth 令牌库位于 `%LOCALAPPDATA%\ArcPi\extensions\`。
- **凭证边界**：不读取、不持久化、不打印 API Key / Token 明文；MCP 托管库中敏感值在 UI 预览时脱敏；OAuth 令牌经 Windows DPAPI 加密。
- **审批边界**：默认固定人工确认，不默认启用跳过审批参数；远程会话强制 Space 沙箱且默认 Manual 审批。
- **同步防覆盖**：对 Agent 配置文件的同步以账本摘要校验，用户手工改过的条目只会被跳过并报告冲突，不会被覆盖或删除。

---

## 文档入口

- [用户手册](./docs/05-用户手册/用户手册.md)
- [发布与签名说明](./docs/05-用户手册/发布与签名说明.md)
- [需求文档 PRD](./docs/01-需求/PRD.md)
- [架构设计](./docs/02-架构/架构设计.md)
- [详细设计](./docs/03-详细设计/)
- [手工验收清单](./docs/03-详细设计/手工验收清单.md)
- [决策记录（ADR）](./docs/decisions/)
- [AI 协作规范与自动检查](./specs/) · [checks/](./checks/)

---

## 已知限制

- WSL 项目依赖本机 `wsl.exe` 与发行版内已安装并登录的 Agent CLI；WSL 项目的 Git 面板与终端通过 `wsl.exe` 在发行版内执行。
- Pi 权限模式已通过内置权限门控扩展支持本机桌面会话，WSL 会话暂不支持切换。
- MCP 连接器目录为内置静态预设，不伪造云端市场安装量；官方 MCP Registry 搜索依赖系统 `curl.exe`，离线时仅展示本地缓存。
- 跨网远程访问需自行部署随仓库提供的无账号加密中继；默认仅开启本机/局域网访问。
- 远程互连当前以 Windows ↔ Windows / Linux `arcpi-hostd` 联调为主，macOS 端凭据存储与远端 PTY 终端尚在规划中。
- 当前 release 安装包未做代码签名，Windows SmartScreen 可能提示未知发布者。

---

## 致谢

ArcPi 的诞生离不开众多开源项目与社区的无私分享：

- **Arke**：其桌面端界面组织、视觉语言与分栏/设置交互，为 ArcPi 的 UI 设计与工程结构提供了重要参考。
- **Kettu**：其多 Agent 会话模型、用量统计、远程控制与多主机方案、MCP/Skill 托管、连接器目录与子 Agent 工作可视化，为 ArcPi 的核心功能提供了极具价值的实践范本。
- **GPUI**：Zed 团队打造的 Rust 原生 GPU 界面框架，使 ArcPi 能够以纯原生方式实现流畅的 Windows 桌面体验。
- **gpui-component**：其高质量原生组件（`BarChart`、`Diff`、`Editor`、`TextView`、`DataTable`、`Skeleton`、`Spinner`）显著提升了 ArcPi 的交互与视觉完成度。
- **Winc**：其在 Windows 平台交互、高速 Git 侧栏与终端体验上的探索（`winc-pty` 终端内核），为 ArcPi 的 Windows 原生细节打磨带来了启发。
- **theSVG / Lucide / Simple Icons**：界面图标与品牌图标来源，详见下方许可证说明。
- 同时感谢 **linux.do** 社区的交流、反馈与支持，让 ArcPi 在持续的讨论与实践中不断完善。

我们尊重各开源项目的许可证与署名要求；项目内引用或改编的代码、图标与素材均保留相应许可说明。若以上描述存在不准确或需要补充的署名，欢迎指出，我们会及时修正。

---

## 许可证

本项目采用 **GNU Affero General Public License v3.0（`AGPL-3.0-only`）**，完整条款见 [LICENSE](./LICENSE)。

内嵌界面图标来自 **theSVG UI icons by GLINR Studios**（[CC BY 4.0](https://thesvg.org/ui)）与少量 **Lucide 1.89.0** 回退图标（ISC），连接器品牌图标来自 **Simple Icons**（CC0-1.0），详细署名与映射见 [assets/icons/NOTICE.md](./assets/icons/NOTICE.md)。
