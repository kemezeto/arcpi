<p align="center"><img src="./assets/arcpi-logo.svg" alt="ArcPi" width="96" height="96"></p>

<h1 align="center">ArcPi</h1>

<p align="center"><strong>Windows 原生多 Agent 一站式专注工作台</strong></p>

<p align="center">用 Rust + GPUI 原生 GUI 把 <strong>Claude Code</strong>、<strong>Codex</strong>、<strong>Pi</strong> 等编码 Agent 放进同一个窗口并排运行，通过结构化 JSON/RPC 协议直连，并集成高速 Git 工作台、ConPTY 交互终端、用量看板、端到端加密远程控制与 Android 伴生端。</p>

<p align="center"><img src="https://img.shields.io/badge/platform-Windows%20x64-0078D6?style=flat-square" alt="Platform"> <img src="https://img.shields.io/badge/Rust-1.100.1-DEA584?style=flat-square" alt="Rust"> <img src="https://img.shields.io/badge/UI-GPUI%200.3.0%20%2B%20gpui--component%201.1.0-2F80ED?style=flat-square" alt="UI"> <img src="https://img.shields.io/badge/license-AGPL--3.0-blue?style=flat-square" alt="License"></p>

![ArcPi 主工作区：左侧项目与会话管理、中间结构化对话流与右侧文件面板](./assets/screenshots/01-hero-workspace.png)

---

## 为什么做 ArcPi

在 Windows 上同时跑多个编码 Agent 时，命令行窗口很难一眼看清「谁在跑、谁卡在审批、谁已完成」。ArcPi 追求克制、流畅、专注的原生桌面体验：

- **纯原生 GPU 桌面界面**：基于 Rust + GPUI `0.3.0` 与 `gpui-component 1.1.0` 构建，内置轻量 ConPTY 交互终端与文件快速预览/轻编辑，兼具原生性能与完整工作流。
- **结构化协议直连**：直接对接各 CLI 的 JSONL / JSON-RPC 协议，流式输出、思考过程、工具调用、审批决策与文件变更一目了然。
- **本地单文件持久化**：所有会话、项目、布局与设置存储在 `%LOCALAPPDATA%\ArcPi\data\arcpi.db`（SQLite WAL），重启自动恢复，支持 `--resume` 续聊。
- **默认安全边界**：不读取、不保存、不打印 API Key / Token，复用各 CLI 自身登录态；默认权限模式为手动确认，不默认跳过审批。

---

## 功能截图

### 多会话并排分屏与广播

支持左右 **2~4 栏**并排显示多个会话。每栏拥有独立的滚动位置与输入草稿，可拖动分隔条调整比例，使用 `Ctrl+1~4` 快速聚焦，或通过 `Ctrl+Enter` / 标题栏广播按钮把同一条指令同时发给全部会话。顶部会话标签还支持拖拽或右键固定到左侧「常用」瓷砖区。

![ArcPi 双栏并排分屏：独立会话、思考/读取/命令执行过程与独立草稿](./assets/screenshots/02-split-panes.png)

### 可控的权限模式与人工审批

底部输入栏内置权限模式切换器（`Shift+Tab` 快捷切换），支持 **编辑前询问 / 接受编辑 / 仅计划 / 自动 / 完全访问**，默认固定为人工确认模式；Claude Code、Codex 与本机 Pi 的工具审批卡片均已打通，配合标题栏「待审批 N」角标帮助你在并行任务中及时响应。

![ArcPi 权限模式切换弹窗：编辑前询问、接受编辑、仅计划、自动、完全访问](./assets/screenshots/03-permission-modes.png)

### 右侧拓展栏：高速 Git 工作台、Diff 预览与 ConPTY 终端

右侧拓展栏按会话标签独立隔离，集成完整 **Git 工作台**（虚拟滚动变更树、暂存/提交/Amend/撤销/拉取/推送/同步、分支管理、按需懒加载提交历史、Worktree）、基于 `gpui-component` 的 **Diff 预览**（行内/并排切换、词级高亮、后台批量预取 0 ms 秒开缓存与加载骨架屏）、**文件浏览**（搜索、预览轻编辑、复制路径、终端打开）、完整 **ConPTY 交互式终端**（支持独享当前面板最大化运行）与**网页外链**入口。

![ArcPi 右侧 Git 面板：分支状态、工作区变更列表与内联 Diff 预览](./assets/screenshots/04-git-panel.png)

---

## 核心特性

| 领域 | 能力概览 |
| --- | --- |
| **多 Agent 适配** | 支持 Claude Code、Codex、Pi 会话分发（按 `AgentKind` 与 `AgentProfile` 启动），复用 CLI 自身登录态；三者均通过协议握手获取实时模型目录，支持模型/Effort 实时切换；Claude、Codex 与本机 Pi 的权限审批卡片均已打通 |
| **本机 WSL2 项目** | 自动探测本机 WSL2 发行版（未检测到且无 WSL 项目时自动隐藏左侧栏 WSL 分区）、应用内 POSIX 目录浏览器、WSL 项目直连 Agent/终端/Git、`/mnt/<盘符>` 保持 WSL 内执行、项目与重启恢复持久化 |
| **富文本对话与渲染** | 接入 `gpui-component` `TextView`（跨段落/列表/表格原生拖选复制、流式逐词平滑淡入）；块级与行内 LaTeX 公式；代码块与执行过程卡片统一透明底复制图标按钮（`Copy` / `SquareCheck` 状态反馈 + Toast）；主工作区按钮补齐原生悬浮提示；长回复折叠与历史分页加载 |
| **高速 Git 工作台** | Winc 风格极简高速侧栏：`uniform_list` 虚拟滚动、平铺/目录树视图、完整暂存/取消暂存/回滚/提交/Amend/撤销/Fetch/Pull/Push/Sync、分支切换与新建、提交历史按需懒加载、Worktree；Diff 预览接入 `gpui-component` `Diff`（行内/并排切换、虚拟滚动、词级高亮），并配有后台批量预取缓存、请求防乱序、即时加载态与 `Spinner` + `Skeleton` 探测骨架屏 |
| **ConPTY 终端与轻编辑** | `arcpi-pty` 完整交互式终端（`cmd` / PowerShell / WSL，支持整个会话独享终端面板）；文件快速预览接入 `gpui-component` `Editor`（预览上限 256KB、行号显示、只读/编辑一键切换与保存回写磁盘） |
| **用量分析看板** | 左侧栏独立「用量」入口与设置页双入口，自动扫描本机与 WSL 多 Agent 日志，估算费用与缓存节省；趋势图采用 `gpui-component` `BarChart`，明细表采用 `DataTable`（6 列可排序、可拖拽调宽、虚拟滚动） |
| **远程控制与 Android 伴生端** | `arcpi-remote` 单端口 HTTP/WS + `Noise_IKpsk1` 端到端加密、内嵌 Web 工作台与桌面双向同步；支持局域网网卡选择、配对倒计时、设备在线态与主机身份重置；内置自托管无账号加密中继 `arcpi-relay` 与原生 Android Jetpack Compose 伴生端（`android/`） |
| **分屏与导航** | 2~4 栏并排分屏（右上角精简按钮带悬停提示）、顶部会话标签拖拽/右键固定到左侧「常用」瓷砖区、分屏广播、会话级右侧面板状态隔离、会话内查找、`Ctrl+K` / `Ctrl+Shift+P` 命令面板、`@` 路径补全 |
| **桌面集成与运维** | Windows 系统托盘、后台常驻、系统通知（点击直达会话）、开机启动项、Dark / Gray / Light 主题实时同步（含 `gpui-component` 主题联动）；SQLite 定时/手动备份、完整性检查、WAL checkpoint、5MB 日志轮转与崩溃脱敏记录 |

---

## 快速开始

### 环境要求

- **操作系统**：Windows x64
- **Rust 工具链**：`1.100.1`（`x86_64-pc-windows-msvc`）
- **Agent CLI**（至少安装并登录一个）：
  - Claude Code：`claude --version`
  - Codex：`codex --version`
  - Pi：`pi --version`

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
| `Ctrl+F` | 聚焦搜索 |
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

android/   # 原生 Android Jetpack Compose 伴生端（:arcpi-kit + :arcpi-app）
```

- **`arcpi-contract`**：纯契约类型、枚举与错误码，零文件 / 网络 / 数据库 / 子进程 IO。
- **`arcpi-core`**：状态机、业务编排、SQLite 仓储（单文件 + WAL）、Git 与用量日志服务。
- **`arcpi-adapters`**：管理子进程与解析 Claude Code / Codex / Pi 协议，屏蔽原始 CLI JSON 细节。
- **`arcpi-pty`**：跨平台 ConPTY 伪终端封装，支撑右侧完整交互式终端。
- **`arcpi-remote`**：单端口 HTTP/WS、`Noise_IKpsk1` 加密协议、内嵌 Web 工作台与自托管中继 `arcpi-relay`。
- **`arcpi-host`**：桌面端后台主机服务与远程会话桥接。
- **`arcpi-kit`**：主题令牌、图标资源与通用无业务 UI 组件。
- **`arcpi-ui`**：GPUI + `gpui-component` 原生视图与交互，禁止直接依赖 `arcpi-adapters` 或 `rusqlite`。

---

## 文档入口

- [用户手册](./docs/05-用户手册/用户手册.md)
- [发布与签名说明](./docs/05-用户手册/发布与签名说明.md)
- [需求文档 PRD](./docs/01-需求/PRD.md)
- [架构设计](./docs/02-架构/架构设计.md)
- [详细设计](./docs/03-详细设计/)
- [手工验收清单](./docs/03-详细设计/手工验收清单.md)
- [AI 协作规范与自动检查](./specs/) · [checks/](./checks/)

---

## 已知限制

- WSL 项目依赖本机 `wsl.exe` 与发行版内已安装并登录的 Agent CLI；WSL 项目的 Git 面板与终端通过 `wsl.exe` 在发行版内执行。
- Pi 权限模式已通过内置权限门控扩展支持本机桌面会话，WSL 会话暂不支持切换。
- 跨网远程访问需自行部署随仓库提供的无账号加密中继 `arcpi-relay`；默认仅开启本机/局域网访问。
- 当前 release 安装包未做代码签名，Windows SmartScreen 可能提示未知发布者。

---

## 致谢

ArcPi 的诞生离不开众多开源项目与社区的无私分享：

- **Arke**：其桌面端界面组织、视觉语言与分栏/设置交互，为 ArcPi 的 UI 设计与工程结构提供了重要参考。
- **Kettu**：其多 Agent 会话模型、用量统计、远程控制方案、模型选择器与子 Agent 工作可视化，为 ArcPi 的核心功能提供了极具价值的实践范本。
- **GPUI**：Zed 团队打造的 Rust 原生 GPU 界面框架，使 ArcPi 能够以纯原生方式实现流畅的 Windows 桌面体验。
- **gpui-component**：其高质量原生组件（`BarChart`、`Diff`、`Editor`、`TextView`、`DataTable`、`Skeleton`、`Spinner`）显著提升了 ArcPi 的交互与视觉完成度。
- **Winc**：其在 Windows 平台交互、高速 Git 侧栏与终端体验上的探索，为 ArcPi 的 Windows 原生细节打磨带来了启发。
- 同时感谢 **linux.do** 社区的交流、反馈与支持，让 ArcPi 在持续的讨论与实践中不断完善。

我们尊重各开源项目的许可证与署名要求；项目内引用或改编的代码、图标与素材均保留相应许可说明。若以上描述存在不准确或需要补充的署名，欢迎指出，我们会及时修正。

---

## 许可证

本项目采用 **GNU Affero General Public License v3.0（`AGPL-3.0-only`）**，完整条款见 [LICENSE](./LICENSE)。

内嵌界面图标来自 **theSVG UI icons by GLINR Studios**（[CC BY 4.0](https://thesvg.org/ui)）与少量 **Lucide 1.89.0** 回退图标（ISC），详细署名与映射见 [assets/icons/NOTICE.md](./assets/icons/NOTICE.md)。
