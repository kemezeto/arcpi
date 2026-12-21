# rust-core（Rust 核心、数据库与适配器规范）

> 注入方式：修改 `arcpi-contract`、`arcpi-core`、`arcpi-adapters` 时注入

## 硬性规则

| 编号 | 规则 | 自动检查手段 |
| --- | --- | --- |
| C1 | 生产代码禁止无依据的 `.unwrap()` / `.expect()`；统一返回 `Result<T, AppError>` 并携带 `AppErrorCode` | clippy + review |
| C2 | 状态字段（`sessions.status`、`tool_calls.status`、`approvals.decision`）只能通过 `state_machine` 单一入口变更，禁止散落 `UPDATE status = ...` | review + 单测 |
| C3 | 审批响应必须使用原子条件更新 `WHERE id = ? AND resolved_at IS NULL`，仅当 `changes == 1` 才向子进程发送决策 | 单测（幂等测试） |
| C4 | 任何超时、取消、进程退出或重启恢复只能把未决审批置为 `cancelled`，严禁自动放行 | 单测 |
| C5 | 子进程必须使用 `Command::new(exec).args(&args)` 数组传参，严禁拼 shell 字符串 | review |
| C6 | 所有 SQL 查询必须使用参数绑定，禁止字符串拼接 SQL；列表查询必须显式带 `LIMIT` | review |
| C7 | 禁止修改已执行的迁移脚本（如 `V001__init.sql`）；结构变更必须新增 `V00N__*.sql` | `checks/check-diff-scope.ps1` + review |
| C8 | stdout 单行 JSONL 解析失败时只发 `AgentEvent::ProtocolWarning`（截断 ≤ 256 字符）并继续读循环 | 单测（脏帧回放） |
| C9 | 禁用 `println!` / `eprintln!` 充当业务日志；统一使用 `tracing` 宏 | clippy / review |
| C10 | 流式 delta 禁止逐条 fsync 写 SQLite；统一走 16ms UI 批刷新 + 500ms/回合结束刷盘 | review + 压测 |

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-21 | 初版建立（对齐门禁 2 冻结设计） | 阶段 3 初始化 |
