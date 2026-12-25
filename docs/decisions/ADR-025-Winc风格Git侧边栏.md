# ADR-025：Winc 风格极简高速 Git 侧边栏

- 状态：已采纳（2026-12-25 修订：精简展示并改为极速并行探测与按需懒加载）
- 日期：2026-12-25
- 相关：`specs/project.md` P6、ADR-003、`Winc-dev/crates/winc-app/src/view/git/commit.rs`

## 背景
右侧 Git 面板此前仅为只读状态视图。参考 `Winc-dev` 的 Git 侧栏升级后，首版在打开与刷新时串行启动 12 个 `git.exe` 进程（含 `for-each-ref`、`log`、`stash`、`worktree`、重复 `rev-parse`/`rev-list`），且界面包含较多低频入口。用户确认收敛为极简高速版：**只保留必要高频功能，提交历史默认折叠、点开才懒加载**。

## 决策
1. **保持分层与安全边界（遵循 P6）**
   - 全部 Git 命令封装在 `arcpi-core::services::git_service`，通过系统 `git` CLI（本机与 WSL）执行，不引入 `git2`，UI 层零 `Command::new("git")`。
   - 严禁 `git push --force` 与 `git reset --hard`。
   - 回滚文件与整组回滚均经 `FmOverlay::ConfirmGitAction` 二次确认；撤销上次提交仅使用安全 `git reset --soft HEAD~1`。

2. **性能与按需加载策略**
   - 引入 `detect_git_repo_fast`：以单次 `git status --porcelain=v2 --branch --untracked-files=normal` 获取分支、上游、`ahead`/`behind` 与变更条目；仅在需要时用 `std::thread::scope` 并行补齐 `git diff --numstat`、`git diff --cached --numstat` 与 `git remote`（工作区干净且有上游时仅 **1 个子进程**）。
   - 分支列表（`list_branches`）改为点击分支选择器时按需拉取。
   - 提交历史（`list_recent_commits`）默认折叠，点击展开抽屉时才懒加载，展开单条提交时再按需读取文件列表与 Diff。

3. **极简界面**
   - 合并顶部为单行上下文栏：分支切换 + 智能同步按钮（`↑N 推送`/`↓N 拉取`/`↓M ↑N 同步`/`发布分支`/`获取`）+ 平铺/树形切换 + 刷新。
   - 主区：四组可折叠变更列表（`冲突`、`暂存的更改`、`更改`、`未跟踪`）、增删行数与悬停快捷操作、内联 Diff 预览、干净空态/非仓库初始化、默认折叠的提交历史抽屉。
   - 底部：撤销上次提交轻条（提交未推送时）+ 提交卡片（`Ctrl+Enter` 提交、`修改上次提交`、首行提示、动态提交按钮与 `提交并推送`）。
   - 移除低频 UI 入口（搜索框、储藏抽屉、工作树抽屉）以降低视觉密度和刷新开销。
