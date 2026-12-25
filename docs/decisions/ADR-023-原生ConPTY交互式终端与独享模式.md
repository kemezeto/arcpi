# ADR-023 原生 ConPTY 交互式终端与独享模式

| 项 | 内容 |
| --- | --- |
| 状态 | 已接受（用户显式确认） |
| 日期 | 2026-12-25 |
| 关联规范 | `specs/project.md` P2 / P3 / P4 / P6 / P7 / P10 |

## 背景
右侧拓展栏内置终端当前采用管道模式（`stdin`/`stdout`/`stderr`）与底部单行输入框，无法运行 `vim`、`htop`、`claude`、`codex` 等交互式 TUI 程序，也无法在当前会话中隐藏主对话区、仅保留侧边栏与全宽终端界面。

## 决策
参考 `Winc-dev`（`winc-pty`）的终端架构，在**零新增第三方 Cargo 依赖**的前提下分 3 个阶段升级：

1. **Phase 1：独享终端模式（`RightPanelState.solo_mode`）**
   - 在任意会话内支持一键隐藏主对话区与分隔线，仅保留左侧边栏、标题栏与全宽右侧面板（终端/文件/Git），再点「显示对话」一键恢复，状态持久化到 `PersistedUiState`。
   - 关闭右侧面板或关闭最后一个标签时自动复位 `solo_mode = false`，防止同时隐藏主对话与右侧面板导致空白。
2. **Phase 2：Windows ConPTY + 纯 Rust VT500 仿真内核（`arcpi-adapters`）**
   - 在 `arcpi-adapters` 内以纯 Win32 FFI 接入 `CreatePseudoConsole` / `ResizePseudoConsole` / `ClosePseudoConsole` 与现有 `ProcessJob`（Job Object 子进程树回收），支持本地 `PowerShell`、`cmd` 与 `WSL` 会话。
   - 在 `arcpi-adapters` 内实现纯 Rust VT500 状态机与二维字符网格（主屏 + 备用屏、256/TrueColor SGR、CJK 双宽字符、滚动缓冲、标题与光标模式、窗口尺寸自适应重排），不引入 `vte` / `portable-pty` / `alacritty_terminal` 等外部依赖。
3. **Phase 3：GPUI 交互式终端画布（`arcpi-ui`）**
   - 移除仅适用于管道模式的底部单行输入框，改为画布内直接键入（方向键、`Tab`、`Home/End`、`Ctrl+C/D/Z/L`、IME 中文提交、粘贴）、等宽网格按颜色 Run 高效渲染、光标显示与滚轮回滚/备用屏事件转发。

## 分层与约束
- `arcpi-ui` 仍严禁直接调用 ConPTY 或 spawn 子进程（P3），所有 PTY 与 VT 仿真严格收敛在 `arcpi-adapters`，经 `arcpi-ui::SessionRuntime` 桥接。
- 不引入内置代码编辑器，仍禁止新增未经审批的第三方终端引擎 crate（P6/P7）。
- `arcpi-adapters` 与现有 `ProcessJob` 共用内核进程树清理能力，保证关闭标签或应用退出时无残留 shell/TUI 子进程。
