# ArcPi

Windows 原生多 Agent 一站式专注工作台（Rust + GPUI + 结构化 JSON/RPC 协议）。

## 目标状态
- 并排运行 Claude Code、Codex、Pi 等编码 Agent，纯原生 GUI 对话流与审批卡片。
- 单侧栏 `Space` + `Pinned` / `Today` 组织，支持 2~4 栏并排分屏与 `Ctrl+K` 命令面板。
- 不嵌入 ConPTY 终端模拟器，不集成 Git / 独立 Diff 面板。

## 当前进度（按 `ai-dev-playbook` 流程）
- ✅ 阶段 1：需求文档 v1.0（门禁 1 已冻结）
- ✅ 阶段 2：架构与详细设计 v1.0（门禁 2 已冻结）
- 🟡 阶段 3：工程基础、`specs/`、`checks/`、Rust 工具链与 Cargo Workspace 骨架
- ⬜ 阶段 4：任务驱动实现与测试
- ⬜ 阶段 5：发布打包与用户手册

## 快速开始（待安装 Rust 工具链后启用）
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
