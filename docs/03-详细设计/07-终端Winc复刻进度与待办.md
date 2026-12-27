# 终端 Winc 复刻进度与待办

> 范围：只复刻 Winc 的**终端本体**（网格渲染、输入、选择、命令块、查找、内联图片、标签交互等），不包含 Winc 的 IDE 级集成（`.winc/run.json`、problems 诊断、编辑器 dock、远端上传、Python 集成等）。
>
> 状态截至最近一次提交；以下“已完成”均已通过 `cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`。未启动 ArcPi 实机（遵循用户“不要你启动软件”的要求）。

## 已完成

### 渲染与终端事件
- 单 Canvas 网格渲染 `crates/arcpi-ui/src/right_panel/terminal_canvas.rs`：行级 `ShapedLine` 缓存、宽字符按列锚定、背景/选区/查找高亮/下划线（单/双/点/虚/波浪+颜色）/删除线/隐藏/淡色/反色 DECSCNM、粗体、对比度保护。
- Winc 对齐的方块元素 U+2580–259F 矩形自绘（`block_parts` / `paint_block_element`），解决 Nerd Font / WSL 图标与方块字符缝隙、变形。
- Powerline U+E0B0–E0BF 几何自绘（`paint_powerline`）。
- 光标：Block/Underline/Bar 形状、530ms 闪烁；实心块光标改为强调色实心块 + 对比色重绘当前字形（支持宽字符、方块/Powerline 反色重绘）。
- IME：组字越界左移、组字浮层与下划线、`bounds_for_range` 跟随折叠/光标。
- OSC 7 Cwd、OSC 8 链接、OSC 52 剪贴板、OSC 9/777 通知、Bell、OSC 133 命令块、OSC 7501 程序状态链路（`arcpi-contract` → `arcpi-adapters` → runtime → UI）。
- Shell 启动/切换：`cmd`、`powershell`（优先 `pwsh.exe`，回退 `powershell.exe`）、`pwsh`、`wsl:<distro>`（动态检测发行版、菜单切换即重启）；外部终端打开、工作目录跟随、字号缩放。

### 交互、查找与命令块
- 鼠标：点击/拖动/双击选词/三击选行/Shift 扩展、Ctrl+点击 OSC 8 与本地路径链接、SGR 1006 鼠标透传、滚轮回滚、回滚条与“回到底部”。
- **Alt+点击**：在 shell 提示符输入行上发送对应次数左右方向键移动 shell 光标（对齐 Winc `move_shell_cursor`）。
- 全量查找：回滚缓冲 + 当前屏幕，支持大小写 `Aa`、全字 `W`、**正则 `.*`**；上/下匹配跳转滚动；当前可见屏幕高亮与全量搜索使用同一组选项。
- 命令块：OSC 133 色带、结果 `✓/✗` 与耗时、`Ctrl+Shift+↑/↓` 在提示符间跳转、折叠/展开输出、折叠行提示、sticky command、F8/Shift+F8 失败块跳转。
- **F8 报错位置导航**（升级为 Winc 语义）：取最后一条失败命令输出（最多 20000 行），识别 `路径:行[:列]`、`路径(行,列)`、`D:\...:行`、Python `File "路径", line N`，校验文件存在并去重；F8/Shift+F8 循环选中并滚动到可见；Enter 打开对应文件到右侧预览。没有 shell 集成或处于备用屏时把 F8 交还程序。识别逻辑见 `crates/arcpi-ui/src/right_panel/terminal_locate.rs`。
- 最近输出恢复：退出/重启/关闭标签时捕获最近输出，下次启动回放。
- 右侧终端标签：退出/运行状态点、自定义重命名（写入持久化 `title_override`）。

### Kitty 内联图片
- 复用 `arcpi-pty` 既有 Kitty APC 解析（分块上传、`f=24/32/100`、文件/临时文件、`o=z` 压缩、`a=t/T/p/d`、全部删除语义）。
- 新增契约事件 `TerminalGraphicsEvent` / 图片放置与删除结构，由适配器转发给 runtime/UI。
- `crates/arcpi-ui/src/right_panel/terminal_images.rs`：RGB/RGBA/PNG 解码、zlib 解压、1600 最大边长缩放、16 MiB 位图 LRU 淘汰、放置列表排序、删除操作；`terminal_canvas.rs` 用 GPUI `paint_image` 绘制 `z<0`（文字下）与 `z>=0`（文字上）图片，支持源裁剪与占格缩放。
- 停止/重启终端时清理图片缓存与 F8 导航状态；程序状态为 `Blocked/Error` 时标签状态点显示危险色（优先于运行态信号色）。

## 涉及文件

- 契约：`crates/arcpi-contract/src/terminal.rs`、`crates/arcpi-contract/src/lib.rs`
- PTY / 适配器：`crates/arcpi-adapters/src/pty/mod.rs`、`conpty.rs`、`terminal.rs`；`crates/arcpi-pty/src/`（既有 Kitty/OSC 解析）
- UI 渲染与面板：`crates/arcpi-ui/src/right_panel/terminal_canvas.rs`、`terminal_pty.rs`、`terminal_locate.rs`、`terminal_images.rs`、`terminal.rs`、`tabs.rs`
- UI 状态与操作：`crates/arcpi-ui/src/fm_files.rs`、`fm_state.rs`、`ui_store.rs`、`shell/terminal_ops.rs`、`shell/commands.rs`、`shell/input_ops.rs`、`shell.rs`
- 运行时桥接：`crates/arcpi-ui/src/runtime.rs`、`crates/arcpi-app/src/runtime.rs`、`platform.rs`
- 设计/许可：`docs/03-详细设计/06-终端重构与Canvas渲染方案.md`、`NOTICE`、`LICENSES/GPL-3.0-or-later.txt`

## 依赖说明（P7）

为复刻 Winc 终端查找与内联图片，显式加入了以下**已随 `gpui`/`png` 锁定在 `Cargo.lock` 中的版本**（未引入新的第三方 crate，版本均用 `=` 固定）：

- `regex = "=1.13.2"`（`std`, `perf`, `unicode-case`, `unicode-perl`）：正则查找。
- `image = "=0.25.10"`（`png`, `gif`, `jpeg`）：Kitty 图片解码。
- `flate2 = "=1.1.11"`（`rust_backend`）：Kitty `o=z` 解压。

> 未修改 `specs/project.md` 的依赖表（遵循 R8 不改冻结规范）；后续如允许改规范，可补记这三项。

## 未改 / 待后续开发

### 终端本体
- [ ] **终端标签内拆分窗格**：Winc `split.rs` / `groups.rs` / `panes` 的多窗格布局、焦点切换、拖动分隔线、关闭/合并窗格；当前 ArcPi 只有独立终端标签，没有标签内分屏。
- [ ] **Shell 自动探测扩展**：当前仅 `cmd` / PowerShell（自动优先 pwsh）/ `pwsh` / 动态 WSL 发行版；未检测 Git Bash、MSYS2、Nushell、Unix `/etc/shells` 等 Winc 可选项（需扩展 `TerminalShell` 契约与启动/菜单/持久化）。
- [ ] **折叠视图补底部历史**：`build_terminal_view` 目前只在当前可见快照窗口内映射折叠行；折叠块跨出可见区时不会自动向回滚缓冲多取行补齐底部。
- [ ] **折叠/展开的键盘快捷键**：目前鼠标点击色带/折叠行可折叠，未实现 Winc 的 FoldOutput/UnfoldOutput 快捷键。
- [ ] **无效正则的界面反馈**：正则语法错误时当前按 0 命中处理，未在搜索栏显示错误提示/红色标记。
- [ ] **连字（ligatures）**：Winc 受编辑器字体连字开关控制；ArcPi 尚无该设置，且当前按样式分段整形。
- [ ] **ASCII 快速路径**：Winc `grid.rs::cell_ascii_run` 的等宽 ASCII 快路径未移植（当前依赖 `ShapedLine` 缓存）。
- [ ] **PUA 图标 spare cell**：当前通过按图标独立分段整形自然允许右侧伸出，未显式实现 Winc 的相邻空格借宽判定与选区保护。
- [ ] **长命令完成通知**：Winc 对运行超过 10 秒的命令结束且窗口不在前台时提醒；ArcPi 未做窗口焦点跟踪与完成通知。
- [ ] **拖选越界自动滚动**：拖动选区到网格外时未自动滚动回滚缓冲。
- [ ] **链接悬停反馈**：Ctrl+点击链接已实现，但未实现 Winc 式悬停高亮/下划线反馈。
- [ ] **本地粘贴增强**：未实现 Winc 的图片/文件路径本地粘贴逻辑。
- [ ] **Kitty 图片收尾**：未在回滚缓冲推进时淘汰滚出的历史放置（`prune_history`），未支持动画帧与缩略图缓存（当前仅保留单帧原图并做 LRU 总字节限制）。
- [ ] **F8/Enter 打开文件的行列定位**：当前 Enter 仅用 ArcPi 右侧文件预览打开文件，未跳转到文件的具体行/列（无编辑器 dock，按终端-only 范围可接受；如需可扩展预览定位）。
- [ ] **Kitty 光标/图片与折叠行交互细节**：折叠行跳过绘制已处理，但折叠后图片命中/删除的边界情况未专项测试。

### 明确不做（Winc IDE 集成）
- `.winc/run.json` / 运行任务
- problems 面板与诊断解析、编辑区 dock
- 远端上传、编辑器内终端、Python 集成、代码预览/编辑器查找替换等

## 验证记录

- `cargo fmt --all`
- `cargo clippy --workspace --all-targets --offline -- -D warnings`
- `cargo test --workspace --offline`
- 未启动 ArcPi 实机；实机体验待用户自测。

## 最近提交（本阶段）

```
d8044dc fix(terminal): clear graphics state on restart and mark urgent status
5642302 feat(terminal): render Kitty inline images
2871998 feat(terminal): add regex search option
d1ab7df fix(terminal): honor case and whole-word options on visible search matches
ed7be87 feat(terminal): navigate failed command error locations with F8
5f78dc2 feat(terminal): move shell cursor on Alt+click at prompt
5378a6d feat(terminal): invert solid block cursor with redrawn glyph
c1e8fb0 feat(terminal): allow renaming right-panel tabs
```
