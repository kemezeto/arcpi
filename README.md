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
  - ✅ Space / Profile / 设置 / 布局 / 侧栏会话操作持久化
  - 🟡 Codex / Pi 仍为演示模式（真实适配器已具备，UI 接入待后续）
- ⬜ 阶段 5：发布打包与用户手册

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
- AI 规范与检查：[specs/](./specs/) · [checks/](./checks/)
