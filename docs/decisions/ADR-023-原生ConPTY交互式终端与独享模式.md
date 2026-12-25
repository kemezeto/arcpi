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
2. **Phase 2：Windows ConPTY + `arcpi-pty`（移植自 `Winc-dev/crates/winc-pty`，方案 A）**
   - 将 `Winc-dev` 的 `winc-pty` 与 `winc-emoji` 核心库（GPL-3.0-or-later，保留版权说明）移植为独立工作区 crate `arcpi-pty`，锁定引入 `vte = "=0.15.0"` 与 `unicode-width = "0.2"`。
   - 获得完整 VT 解析、屏幕网格、回滚缓冲、窗口缩放行重排（reflow）、`DECCKM`/`APP_CURSOR`、Kitty 键盘协议与 `modifyOtherKeys`。
   - 在 `arcpi-adapters` 内以纯 Win32 FFI 接入 `CreatePseudoConsole` / `ResizePseudoConsole` / `ClosePseudoConsole`（注入 `TERM=xterm-256color` 与 `COLORTERM=truecolor`）及 `ProcessJob`（Job Object 子进程树回收）。
3. **Phase 3：GPUI 交互式终端画布（`arcpi-ui`）**
   - 键位编码委托给 `arcpi_pty::input::encode`；普通可打印字符与空格统一由 `EntityInputHandler::replace_text_in_range` 投递（兼容中文 IME 且杜绝双重输入）。
   - 移除仅适用于管道模式的底部单行输入框，等宽网格按颜色 Run 高效渲染、光标显示与滚轮回滚/备用屏事件转发。

## 分层与约束
- `arcpi-ui` 仍严禁直接调用 ConPTY 或 spawn 子进程（P3），所有 PTY 与 VT 仿真严格收敛在 `arcpi-adapters`，经 `arcpi-ui::SessionRuntime` 桥接。
- 不引入内置代码编辑器，仍禁止新增未经审批的第三方终端引擎 crate（P6/P7）。
- `arcpi-adapters` 与现有 `ProcessJob` 共用内核进程树清理能力，保证关闭标签或应用退出时无残留 shell/TUI 子进程。
