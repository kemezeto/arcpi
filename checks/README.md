# checks/ 自动检查

将 `specs/` 中可机械判定的规则落为 Windows PowerShell 可执行脚本，在本地提交前与 CI 中统一运行。

## 当前检查清单

| 脚本 | 拦截问题 | 对应规范 | 命中处理 |
| --- | --- | --- | --- |
| `check-layering.ps1` | crate 间违规/反向依赖（如 `arcpi-ui` 依赖 `arcpi-adapters` 或 `rusqlite`、`arcpi-contract` 含 IO 依赖） | `specs/project.md` P2~P5 | exit 1 阻断 |
| `check-test-integrity.ps1` | git diff 中删除 `#[test]` 函数或新增 `#[ignore]` | `specs/testing.md` T2、`specs/ai-collab.md` R7 | exit 1 阻断 |
| `check-diff-scope.ps1` | 改动文件超出任务声明的通配范围 | `specs/ai-collab.md` R2 | exit 1 阻断 |

## 调用示例

```powershell
powershell -ExecutionPolicy Bypass -File checks/check-layering.ps1
powershell -ExecutionPolicy Bypass -File checks/check-test-integrity.ps1 -BaseRef main
powershell -ExecutionPolicy Bypass -File checks/check-diff-scope.ps1 -Allowed @('crates/arcpi-core/**') -BaseRef main
```

## 维护原则
1. 每条检查脚本必须经一次故意违规样例验证确认会返回非 0 退出码。
2. 禁止在 CI 中给检查步骤加 `continue-on-error`。
