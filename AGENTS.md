# AGENTS.md — ArcPi AI 协作入口

每次会话开始先读本文件，再按任务注入对应规范：

## 必读规范（每次都在场）
- [specs/project.md](./specs/project.md) — 项目目标、技术栈、分层边界与全局禁止事项
- [specs/ai-collab.md](./specs/ai-collab.md) — 先方案后代码、范围限定、证据汇报与收尾三行

## 按任务加载
- 改 `arcpi-core` / `arcpi-contract` / `arcpi-adapters` / SQLite → [specs/rust-core.md](./specs/rust-core.md)
- 写测试或验收 → [specs/testing.md](./specs/testing.md)

## 已冻结真相源（不可静默修改）
- 门禁 1（PRD v1.0）：[docs/01-需求/PRD.md](./docs/01-需求/PRD.md) · [门禁1检查.md](./docs/01-需求/门禁1检查.md)
- 门禁 2（架构 v1.0）：[docs/02-架构/架构设计.md](./docs/02-架构/架构设计.md) · [门禁2检查.md](./docs/02-架构/门禁2检查.md)
- 状态机 / 数据库 / 协议 / UI：[docs/03-详细设计/](./docs/03-详细设计/)
- 决策记录：[docs/decisions/](./docs/decisions/)

## 自动检查入口（合并前必跑）
- `checks/check-layering.ps1`
- `checks/check-test-integrity.ps1`
- `checks/check-diff-scope.ps1`
