# ArcPi

Windows 原生多 Agent 一站式专注工作台（Rust + GPUI + 结构化 JSON/RPC 协议）。

## 目标状态
- 并排运行 Claude Code、Codex、Pi 等编码 Agent，纯原生 GUI 对话流与审批卡片。
- 单侧栏 `Space` + `Pinned` / `Today` 组织，支持 2~4 栏并排分屏与 `Ctrl+K` 命令面板。
- 不嵌入 ConPTY 终端模拟器，不含内置代码编辑器；轻量本地 Git 分支集成与右侧本地文件浏览辅助面板分别见 ADR-003 / ADR-004。

## 当前进度（按 `ai-dev-playbook` 流程）
- ✅ 阶段 1：需求文档 v1.0（门禁 1 已冻结）
- ✅ 阶段 2：架构与详细设计 v1.0（门禁 2 已冻结）
- 🟡 阶段 3/4：工程基础与任务驱动实现并行推进
  - ✅ Claude Code 主链路：新建对话 → 发送 → 流式/工具调用/审批 → SQLite 落库 → 重启恢复与 `--resume` 续聊
  - ✅ Codex / Pi 真实会话分发：按 AgentKind 与 AgentProfile 启动对应适配器（协议能力随各自 CLI 版本演进）
  - ✅ Space / Profile 增删改检测 / 设置 / 布局 / 侧栏会话操作持久化
  - ✅ 左右 2~4 栏并排分屏、拖动比例、最大化/还原、布局恢复与分屏广播（Ctrl+Enter）
  - ✅ 主工作区真实本地目录浏览与新建文件夹；右侧拓展栏真实文件面板与逐行命令终端
  - ✅ 文本输入框完整交互、零依赖 Markdown 代码高亮、大输出工具卡片、审批详情、@路径补全与会话转发
  - ✅ 二轮稳定性增强：Codex 握手队列、Pi 事件映射、异步 Profile 检测与超时、目录缓存/递归搜索、终端历史/重启、文本预览、会话草稿、侧栏待审批提示、文件日志轮转
  - ✅ UI 打磨：语义色令牌收口、减少动画模式、分屏窄宽度保护、每栏独立滚动与草稿、快捷键帮助弹窗、命令面板动作、待审批角标、终端运行标识与纯文本降级
  - ✅ 工程整理：本地文件辅助抽取到 fm_files 模块，滚动/日志/检测等运行状态统一收口
  - ✅ 平台集成：Windows 托盘图标与菜单、后台常驻、系统通知（点击定位会话）、开机启动项、外部链接安全打开；设置页明确标注未接入开关
  - ✅ 多 Agent 协议回归：Codex / Pi JSONL fixture、伪 CLI 进程级握手/工具/审批测试与多 Agent 文案统一（本机仅安装 Claude Code 2.1.332，Codex/Pi 实机待 CLI 可用）
  - ✅ 右侧栏与文件工作区：只读 Git 状态面板、网页外链面板、终端 Shell/cwd/搜索/复制增强、可编辑地址栏/历史/右键菜单、图片预览、真实项目主页与右侧文件搜索
  - ✅ 分屏与长会话：分屏广播/Ctrl+1~4/拖拽会话到分屏、最近 80 条消息窗口与长回复折叠、Markdown/高亮缓存、Profile 模板选择与模型优先级启动快照
  - ✅ 运维能力：SQLite 备份/完整性检查/WAL checkpoint、日志敏感信息脱敏、panic 崩溃记录、性能基线脚本与旧 Mock 数据清理
  - ✅ 工程与无障碍：shell.rs 拆分为 11 个职责子模块（约 2.6K 行）、控件/弹窗/导航 ARIA 语义与 Esc 行为、快捷键同步、手工验收清单
  - ✅ 发布与文档：版本一致性校验脚本、安装包构建与冒烟、用户手册、发布/签名说明；release 安装包 `dist/ArcPi-Setup-0.1.0-x64.exe`
  - ✅ 阶段 5：发布打包与用户手册（代码签名证书与 Codex/Pi 实机 CLI 验收为外部前置条件）


## 快速开始
```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p arcpi-app
```

## 文档入口
- 需求与验收：[docs/01-需求/PRD.md](./docs/01-需求/PRD.md)
- 架构与模块：[docs/02-架构/架构设计.md](./docs/02-架构/架构设计.md)
- 详细设计：[docs/03-详细设计/](./docs/03-详细设计/)
- 后续项目规划：[docs/04-规划/ArcPi后续项目规划.md](./docs/04-规划/ArcPi后续项目规划.md)
- 用户手册：[docs/05-用户手册/用户手册.md](./docs/05-用户手册/用户手册.md)
- 发布与签名：[docs/05-用户手册/发布与签名说明.md](./docs/05-用户手册/发布与签名说明.md)
- 手工验收：[docs/03-详细设计/手工验收清单.md](./docs/03-详细设计/手工验收清单.md)
- AI 规范与检查：[specs/](./specs/) · [checks/](./checks/)

## 许可证
本项目采用 **GNU Affero General Public License v3.0（`AGPL-3.0-only`）**，完整条款见 [LICENSE](./LICENSE)。

内嵌界面图标来自 **theSVG UI icons by GLINR Studios**（[CC BY 4.0](https://thesvg.org/ui)）与少量 **Lucide 1.89.0** 回退图标（ISC），详细署名与映射见 [assets/icons/NOTICE.md](./assets/icons/NOTICE.md)。
