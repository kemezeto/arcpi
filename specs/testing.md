# testing（测试与验证规范）

> 注入方式：写代码、验收与 PR review 时注入

## 硬性规则

| 编号 | 规则 | 自动检查手段 |
| --- | --- | --- |
| T1 | 每个 P0 功能任务提交必须包含对应单元测试或集成测试，用例命名注明对应 AC（如 `ac_06_03_approval_double_click_idempotent`） | review + `cargo test` |
| T2 | 禁止删除已有测试函数、新增 `#[ignore]` 或减少断言以换取测试变绿 | `checks/check-test-integrity.ps1` |
| T3 | 写操作与状态机测试必须包含"重新查询数据库/状态"的数据断言，不得只断言返回值 | review |
| T4 | 协议适配器测试使用本地 JSONL fixture 文件回放，不依赖外网或真实付费 API 调用 | `cargo test` |
| T5 | 数据库测试使用 `Connection::open_in_memory()` 或临时目录 SQLite 文件，禁止污染 `%LOCALAPPDATA%` | review |
| T6 | 合并前必须本地跑通：`cargo fmt --check`、`cargo clippy -- -D warnings`、`cargo test --workspace`、`checks/*.ps1` | CI 门禁 |

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-21 | 初版建立 | 阶段 3 初始化 |
