# 06 — 终端重构与单 Canvas 网格渲染方案（方案 B）

> **状态**：设计草案（待确认后按阶段 1 → 4 实施）
> **目标**：将右侧内置终端从「需要手动点击启动 + 默认 `cmd` + 逐行 `StyledText` 渲染」升级为「**即开即用 + 现代默认 Shell + Winc 级单 Canvas GPU 网格渲染**」的原生终端体验。
> **参考实现**：`Winc-dev/crates/winc-app/src/view/terminal/grid.rs`（仅借鉴渲染分层与宽字符/对比度策略，不直接修改参考目录）。

---

## 1. 背景与现状痛点

当前终端已具备可靠的底层仿真与双后端桥接能力（`ConPTY` + `arcpi-pty` `vte` 内核 + `Pipe` 兜底），并在前期补齐了划词复制、画布内搜索高亮、光标形状、IME 预编辑、`Ctrl+点击` 链接跳转、SGR 1006 鼠标透传与历史滚动条。但实机体验仍存在以下核心短板：

| 维度 | 现状问题 | 对应代码位置 |
| --- | --- | --- |
| 启动体验 | 新建或切换到终端标签时不会自动启动 Shell，停留在空白页与「启动终端」按钮，且未启动时底部多出多余的 `rp-term-input` 输入框 | [right_panel/terminal.rs](../../crates/arcpi-ui/src/right_panel/terminal.rs) |
| Shell 默认与切换 | 全局默认 `terminal_shell` 为 `"cmd"`；切换 Shell 后提示“下一次命令生效”，不会立即重启；不支持直接选择 `pwsh.exe` 或具体 WSL 发行版 | [fm_state.rs](../../crates/arcpi-ui/src/fm_state.rs) · [conpty.rs](../../crates/arcpi-adapters/src/pty/conpty.rs) · [terminal.rs](../../crates/arcpi-adapters/src/terminal.rs) |
| 渲染方式 | 逐行构建 `div` + `StyledText` DOM 树；中英文/符号/Powerline 混排时易产生整行偏移和光标错位；高频刷屏（如 `cargo build`）重排开销高 | [terminal_pty.rs](../../crates/arcpi-ui/src/right_panel/terminal_pty.rs) |
| 配色与质感 | 直接复用普通面板底色 `palette.surface()`，缺乏终端专用的高对比度配色与低对比前景保护 | [terminal_pty.rs](../../crates/arcpi-ui/src/right_panel/terminal_pty.rs) |
| 高频便利能力 | 不支持 `Ctrl+=` / `Ctrl+-` / `Ctrl+0` 字号缩放；不支持一键在系统 Windows Terminal（`wt.exe`）中弹出当前目录 | [shell/terminal_ops.rs](../../crates/arcpi-ui/src/shell/terminal_ops.rs) · [platform.rs](../../crates/arcpi-app/src/platform.rs) |

---

## 2. 架构与分层约束

严格遵循 [specs/project.md](../../specs/project.md) 与 [checks/check-layering.ps1](../../checks/check-layering.ps1) 的单向依赖规则：

```mermaid
flowchart LR
    Contract["arcpi-contract<br/>(TerminalScreenSnapshot / TerminalCursorShape)"]
    Pty["arcpi-pty<br/>(纯内存 VT 内核 · 零 IO)"]
    Adapters["arcpi-adapters<br/>(ConPTY / pwsh / powershell / cmd / WSL)"]
    App["arcpi-app<br/>(RuntimeBridge / 外部 wt.exe 启动)"]
    Ui["arcpi-ui<br/>(单 Canvas 网格渲染 + 行缓存 + 交互)"]

    Contract --> Pty
    Contract --> Adapters
    Pty --> Adapters
    Contract --> Ui
    Pty --> Ui
    Adapters --> App
    Ui --> App
```

### 硬性约束
- **零新增外部 crate**：100% 离线可编译，复用 GPUI `0.3.0` 原生 `canvas`、`window.paint_quad`、`window.text_system()` 与 `arcpi-pty`。
- **单文件行数上限**：所有新增或修改的 `.rs` 文件保持 `< 2,000` 行；Canvas 渲染独立拆分为 `crates/arcpi-ui/src/right_panel/terminal_canvas.rs`。
- **代码质量**：零新增 `#[allow]`，不削弱现有测试，修改前先跑 `cargo fmt`、`check-layering.ps1`、`check-test-integrity.ps1`、`clippy -D warnings`。
- **版本控制纪律**：不自动修改冻结真相源（PRD/架构/既有设计文档），按团队规则提交。

---

## 3. 阶段 1：即开即用 + Shell 体验升级

### 3.1 自动启动与自动聚焦
- **触发时机**：
  - 打开右侧面板且当前激活标签为 `RightPanelMode::Terminal`；
  - 新建终端标签；
  - 在右侧面板标签栏切换到尚未启动的终端标签。
- **行为**：
  - 自动调用 `ensure_right_terminal_started(tab_id, cx)` 并置 `right_terminal_focused = true`。
  - 打开即见真实 Shell 提示符与光标，可直接键入命令，无需额外点击「启动终端」。
- **界面精简**：
  - 移除常规模式下的「启动终端」占位页与底部多余的 `rp-term-input` 输入框。
  - 仅在 ConPTY 启动失败的极端降级态保留简洁错误卡片与「重试」按钮（以及可复制的失败原因）。

### 3.2 默认 Shell 升级与即时切换
- **默认 Shell**：`SettingsState::default().terminal_shell` 与 `ui_store.rs` 默认值由 `"cmd"` 改为 `"powershell"`。
- **自动探测与回退**：
  - `"powershell"`：优先探测 `PATH` 中的 `pwsh.exe`（PowerShell 7+），不存在时自动回退系统 `powershell.exe`（Windows PowerShell 5.1）。
  - `"pwsh"`：显式指定 PowerShell 7（不可用时报错提示并给出回退选项）。
  - `"cmd"`：`cmd.exe /K chcp 65001 >nul`。
  - `"wsl:<distro>"`：`wsl.exe -d <distro> --cd <posix_cwd>`（配合 `is_safe_wsl_distro_name` 白名单校验，防止参数注入）。
- **编码一致性**：PowerShell 启动命令统一设置 UTF-8 输入/输出编码，避免中文输出或子进程报错乱码。
- **切换即重启**：
  - 终端 Shell 菜单动态列出：`跟随全局设置（PowerShell）`、`PowerShell（自动优先 pwsh）`、`cmd` 以及本机已探测到的 WSL 发行版。
  - 选择任意项后，**立即停止旧进程并在当前目录重启新 Shell**，清空旧选区/IME 预编辑并重置快照，无需再提示“下一次命令生效”。

### 3.3 一键在外部 Windows Terminal 打开
- 在终端菜单及状态条中提供「在外部终端打开」：
  - 本机目录：优先 `wt.exe -d <cwd>`，若系统未安装 `wt.exe` 则回退启动 `powershell.exe -NoExit -WorkingDirectory <cwd>`。
  - WSL 目录：优先 `wt.exe wsl.exe -d <distro> --cd <posix_cwd>`，无 `wt.exe` 时回退 `wsl.exe -d <distro> --cd <posix_cwd>`。
- 严格采用参数数组传递给 `std::process::Command`，禁止字符串拼接进 `cmd /c` 以杜绝命令注入。

---

## 4. 阶段 2：Winc 级单 Canvas GPU 网格渲染引擎

新建模块 `crates/arcpi-ui/src/right_panel/terminal_canvas.rs`，替换现有逐行 `div` + `StyledText` 的 DOM 拼装方式。

### 4.1 唯一单元度量基准
- 根据当前终端字号 `font_size`（默认 `13.0px`，支持缩放 `10.0..=22.0px`），通过 `window.text_system().shape_text(...)` 实测等宽字符 `'M'` 的真实像素宽度 `cell_w` 与行高 `cell_h`（`line_height ≈ font_size * 1.46`）。
- 以下全部计算严格共用同一对 `(cell_w, cell_h)` 与 `(origin_x, origin_y)`：
  - PTY 行列数 `compute_terminal_grid_size_with_cell(w, h, cell_w, cell_h)`
  - 像素到网格命中 `pixel_to_cell`
  - 文本与宽字符绘制位置
  - 光标绘制位置
  - IME 预编辑浮层与系统候选框 `bounds_for_range`

### 4.2 单 Canvas 四层绘制管线

在单个 `gpui::canvas` 的 `paint` 回调中按以下顺序完成整屏渲染：

1. **层 1 — 背景与高亮层（`window.paint_quad`）**：
   - 使用终端专用底色填充整块画布。
   - 遍历可见行，**合并同行相邻且颜色相同的非默认背景格**，一次 `paint_quad` 绘制连续色块。
   - 依次叠加搜索命中背景（普通命中浅琥珀色，当前命中高亮主色）与划词选区背景（`palette.selection()`）。
2. **层 2 — 文本与装饰层**：
   - 按 `runs` 与 `arcpi_pty::width::cells` 遍历字符及其格宽 `w ∈ {0, 1, 2}`：
     - **连续窄字符（ASCII / `w == 1` 且非图形字符）**：按同样式批量整形，一次绘制整段以最大化吞吐。
     - **宽字符（CJK / Emoji / `w == 2`）与零宽组合字符**：严格锚定在 `x = origin_x + PAD_X + col * cell_w` 独立落位，并推进 `col += w`，杜绝宽字符缩放误差累积导致的整行错位。
     - **拼接图形字符（`U+2500..=U+259F` 盒绘与方块、`U+E0B0..=U+E0D7` Powerline 分隔符）**：保持程序原始字色，**不做最低对比度偏移**，保证与相邻背景色块无缝衔接（参考 Winc `grid.rs::is_shape`）。
     - **私有区图标（Nerd Font）**：当 `w == 1` 且右侧为空格且背景/选区一致时，允许向右侧借用 1 格宽度防止裁切（参考 Winc `grid.rs::spare_cell`）。
   - 绘制粗体、斜体、淡色（`dim`）、反色（`inverse`）与下划线（`paint_quad` `1px` 细线）。
3. **层 3 — 光标层**：
   - 精确锚定在 `(origin_x + PAD_X + cursor_col * cell_w, origin_y + PAD_Y + cursor_row * cell_h)`。
   - 聚焦时按 `TerminalCursorShape` 绘制 `Block`（半透明实心块）、`Underline`（底部 `2.5px` 横线）或 `Bar`（左侧 `2px` 竖线）。
   - 失焦时统一绘制 `1px` 描边空心矩形框，清晰反馈焦点状态。
4. **层 4 — IME 预编辑层**：
   - 当 `focused && !term_ime_preedit.is_empty()` 时，在光标格位置叠加带底色与主色下划线的组字串绘制，同时通过 `EntityInputHandler::bounds_for_range` 返回精确光标框供系统输入法候选窗口贴合。

### 4.3 行级整形缓存
- 为每个终端标签维护轻量缓存：`HashMap<usize, CachedTerminalRow>`（记录 `row_hash`、`font_size_bits`、`is_dark` 与已整形片段 `Vec<ShapedSegment>`）。
- 仅当某行的文本/样式哈希、字号或主题发生变化时才重新调用 `shape_text`；在 `cargo build` / 日志刷屏等大量行静止的场景下，避免重复整形开销。
- 当 `font_size`、主题或窗口宽度变更导致 `cols` 改变时清空缓存。

### 4.4 保留并延续的全部交互能力
- 左键拖拽划词选区、双击选词、`Esc` 清空选区。
- `Ctrl+C`：有非空选区时复制并清空选区；无选区时发送 `\x03`。
- 右键：有非空选区时复制并清空选区；无选区时粘贴剪贴板（支持 `bracketed_paste`）。
- `Ctrl+F`：展开终端搜索栏，**不降级纯文本**，在 Canvas 上直接高亮命中项并支持 `Enter` / `Shift+Enter` / 上下按钮跳转。
- `Ctrl+点击`：识别 `http(s)://` URL 与本地 `path:line` 文件路径，分别调用外部浏览器打开或右侧文件快速预览。
- SGR 1006 鼠标模式与备用屏滚轮透传（按住 `Shift` 可强制本地划词/回滚）。
- 右侧 `6px` 可交互历史回滚条（支持点击定位与「回到底部」悬浮胶囊）。

---

## 5. 阶段 3：终端视觉质感、字号缩放与极简状态条

### 5.1 终端专用配色与对比度保护
- **暗色主题**：深邃终端底色 `#111318`（与侧栏/聊天区形成清晰层级）+ 高辨识度 ANSI 16 色调色板。
- **亮色主题**：干净低眩光浅底 `#f7f8fa` + 高对比度 ANSI 16 色调色板。
- **对比度保护**：普通文字前景色与背景色对比度不足时自动向高对比方向微调（可参照 Winc WCAG 简化亮度比算法）；盒绘/Powerline 拼接字符豁免调整。

### 5.2 字号缩放（持久化）
- 在 `SettingsState` 与 `PersistedSettings`（[ui_store.rs](../../crates/arcpi-ui/src/ui_store.rs)）中新增：
  - `terminal_font_size: f32`（默认 `13.0`，范围 `10.0..=22.0`，旧配置缺省回退 `13.0`，全部重置恢复 `13.0`）。
- 终端聚焦时支持快捷键：
  - `Ctrl + =`（或 `Ctrl + +`）：字号 `+1.0`（上限 `22.0`）
  - `Ctrl + -`：字号 `-1.0`（下限 `10.0`）
  - `Ctrl + 0`：重置为 `13.0`
- 每次缩放后立即重新测算 `(cell_w, cell_h)`、清空行整形缓存，并向 ConPTY 发送新的 `resize(cols, rows)`。

### 5.3 极简底部状态条（`22px`）
- **左侧**：可点击的 Shell 徽章（如 `pwsh` / `PowerShell` / `cmd` / `WSL · Ubuntu`，点击直接弹出切换菜单）+ 精简工作目录名。
- **右侧**：当前网格行列（如 `108×32`）、非默认字号提示（如 `14px`）、以及运行中/已退出状态圆点（退出时显示退出码）。

---

## 6. 阶段 4：测试计划、风险控制与实机验收清单

### 6.1 自动化测试清单
- **`arcpi-adapters`**：
  - `build_pty_command` 对 `powershell`（优先 `pwsh` 回退 `powershell.exe`）、`pwsh`、`cmd`、`wsl:<distro>` 的命令行与工作目录断言。
  - `wsl:<distro>` 非法发行版名被安全拒绝/回退。
- **`arcpi-ui`**：
  - `terminal_font_size` 边界钳制（`10.0..=22.0`）及 `ui_store` 持久化往返。
  - Canvas 纯逻辑：`merge_bg_spans` 背景色块合并、`is_shape_char` / `is_private_use_icon` 分类、`contrast_adjust_fg` 对比度保护（盒绘豁免）、行缓存命中/失效逻辑。
  - 既有 `pixel_to_cell` / `word_bounds_at` / `find_link_at_col` / `find_search_matches` / `encode_sgr_mouse` / `encode_terminal_key` 全部保持通过。

### 6.2 门禁命令
```powershell
cargo fmt --all; cargo fmt --all -- --check
.\checks\check-layering.ps1
.\checks\check-test-integrity.ps1
cmd /c "call ""C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat"" >nul && cargo clippy --workspace --all-targets --offline -- -D warnings && cargo test -p arcpi-contract -p arcpi-adapters -p arcpi-ui --offline && cargo build -p arcpi-app --offline"
```

### 6.3 实机验收清单
1. **即开即用**：点击打开右侧终端，无需点任何按钮即可直接看到 PowerShell（优先 `pwsh`）提示符并输入命令。
2. **Shell 即时切换**：菜单切换 `PowerShell` / `cmd` / `WSL 发行版` 后立即重启生效；点击「在外部 Windows Terminal 打开」准确落在当前目录。
3. **中英文与 IME 对齐**：连续输入中文 + 英文 + 符号，以及使用中文输入法选词，光标紧贴字符末尾、候选框紧贴光标、无重叠或偏移。
4. **高频刷屏性能**：运行 `cargo build` 或输出上万行日志时画面流畅、滚轮与滚动条拖动顺滑无明显卡顿。
5. **TUI 与图形字符**：运行 `vim` / `claude` / `codex` 等交互程序时方向键、鼠标滚轮、颜色、盒绘边框与 Powerline 分隔符对齐准确且无缝衔接。
6. **字号缩放与搜索**：`Ctrl+=/- /0` 实时缩放且 PTY 自动重新排版；`Ctrl+F` 在彩色 Canvas 上直接高亮命中项并上下跳转。

### 6.4 已知风险与缓解
- **风险 1**：Windows 上某些字体对 Box Drawing / Emoji 回退字形高度略大于 `cell_h`。
  - *缓解*：绘制时将每个字形锚定在当前格 `(x, y)`，避免跨格累积误差，并保留可调字号与等宽字体回退链。
- **风险 2**：切换 Shell 时旧进程尚未完全退出造成短暂输出串流。
  - *缓解*：复用现有 `term_id` 清理与 `cancelled` 原子标志，确保旧读取线程立即终止后再绑定新会话快照。
- **风险 3**：`terminal_pty.rs` / `shell/commands.rs` 等文件逼近 `2,000` 行上限。
  - *缓解*：Canvas 渲染与行缓存完全独立放入 `crates/arcpi-ui/src/right_panel/terminal_canvas.rs`，`terminal_pty.rs` 仅保留共享的网格/选区/链接/搜索/鼠标编码纯函数。

---

## 7. 涉及文件与模块边界

| 文件 | 变更类型 | 职责边界 |
| --- | --- | --- |
| `crates/arcpi-adapters/src/terminal.rs` | 修改 | 扩展 Shell 规范化，支持 `pwsh` / `powershell` / `cmd` / `wsl:<distro>` |
| `crates/arcpi-adapters/src/pty/conpty.rs` | 修改 | `build_pty_command` 自动探测 `pwsh.exe` 与支持显式 WSL 发行版 |
| `crates/arcpi-app/src/platform.rs` | 修改 | 外部终端启动（优先 `wt.exe`，回退 `powershell.exe` / `wsl.exe`） |
| `crates/arcpi-ui/src/fm_state.rs` / `ui_store.rs` / `settings_extras.rs` | 修改 | 默认 `terminal_shell = "powershell"`，新增持久化 `terminal_font_size` |
| `crates/arcpi-ui/src/right_panel.rs` / `right_panel/tabs.rs` | 修改 | 打开/切换终端标签时自动启动并自动聚焦 |
| `crates/arcpi-ui/src/right_panel/terminal.rs` | 修改 | 移除占位页与冗余输入框；即时 Shell 切换菜单；外部终端入口；`22px` 底部状态条 |
| `crates/arcpi-ui/src/right_panel/terminal_canvas.rs` | **新建** | Winc 级单 Canvas 四层绘制管线、专用配色/对比度保护、行级整形缓存 |
| `crates/arcpi-ui/src/right_panel/terminal_pty.rs` | 修改 | 保留并复用纯函数（字宽/命中/选区/链接/搜索/SGR/键位编码）与事件处理 |
| `crates/arcpi-ui/src/shell/terminal_ops.rs` | 修改 | 即时重启切换 Shell、打开外部终端、字号缩放并触发 `resize` |
| `crates/arcpi-ui/src/shell/input_ops.rs` | 修改 | 绑定 `Ctrl+=` / `Ctrl+-` / `Ctrl+0` 终端字号缩放 |
