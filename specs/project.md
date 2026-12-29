# project（AI 必读总规范）

> 注入方式：每次会话开始必注入

## 适用范围
ArcPi 全局技术栈、目录分层、冻结边界与禁止清单。

## 硬性规则

| 编号 | 规则 | 自动检查手段 |
| --- | --- | --- |
| P1 | 桌面宿主仅 Windows x64，使用 Rust (`stable-x86_64-pc-windows-msvc`) + GPUI + SQLite (`rusqlite` bundled)；Android 端为远程伴生客户端（Kotlin + Jetpack Compose），不在手机本地运行 Agent（ADR-019） | CI 构建目标 |
| P2 | 严格保持单向依赖：`arcpi-app → (arcpi-ui → arcpi-host → arcpi-core, arcpi-adapters) → arcpi-contract`；`arcpi-remote` 仅依赖 `arcpi-contract`（ADR-019） | `checks/check-layering.ps1` |
| P3 | `arcpi-ui` 禁止直接依赖 `arcpi-adapters` 或 `rusqlite`；禁止直接 spawn 子进程 | `checks/check-layering.ps1` |
| P4 | `arcpi-adapters` 禁止直接依赖 `arcpi-core` 或 `rusqlite`；原始 CLI JSON 字段不得泄漏出适配器 crate | `checks/check-layering.ps1` + review |
| P5 | `arcpi-contract` 禁止任何文件/网络/数据库/子进程 IO | `checks/check-layering.ps1` + review |
| P6 | 禁止引入多标签完整内置代码编辑器（按 ADR-026 仅允许 `quick_preview_editor.rs` 模态弹窗提供单文件快速预览与轻量编辑保存）；按 ADR-003 允许在 `arcpi-core` 调用系统 `git` CLI（禁止 `git2` 与 UI 层 spawn）；按 ADR-023（方案 A）允许移植 `Winc-dev` 的 `winc-pty` 为内部 crate `arcpi-pty`（GPL-3.0-or-later，锁定 `vte = "=0.15.0"`、`unicode-width = "0.2"`），并在 `arcpi-adapters` 以纯 Win32 ConPTY FFI 驱动交互式终端 | PR diff + review |
| P7 | 禁止新增第三方 crate 依赖，除非任务明确允许并说明理由（依赖须锁定版本，禁止 `*`） | PR diff 检查 |
| P8 | 严禁默认启用跳过审批参数（如 `--dangerously-skip-permissions`） | 单测 + review |
| P9 | 严禁读取、持久化或打印 API Key / Token 明文 | review + 日志脱敏单测 |
| P10 | 换技术栈、改表结构或改冻结契约前必读对应 ADR 与门禁 2 冻结清单 | 人工 review |

## 锁定依赖版本（随 `Cargo.lock` 维护）

| 项 | 锁定版本 | 说明 |
| --- | --- | --- |
| Rust 工具链 | `1.100.1` (`x86_64-pc-windows-msvc`) | `rustfmt 1.11.0`, `clippy 0.1.100` |
| `serde` / `serde_json` | `1.0.230` / `1.0.157` | 契约序列化 |
| `uuid` | `1.29.3` (`v7`, `serde`) | 文本主键 UUIDv7（ADR-002） |
| `thiserror` | `2.0.21` | 统一 `AppError` |
| `rusqlite` | `0.32.1` (`bundled`) | SQLite 单文件存储（ADR-002） |
| `tracing` / `tracing-subscriber` | `0.1.45` / `0.3.24` | 结构化 JSON 日志 |
| `gpui` / `gpui_platform` | `0.3.0` / `0.3.0` | Windows GPU 原生 UI 与平台后端（ADR-001）；SemVer 约束由 `Cargo.lock` 锁定 |
| `snow` | `0.10.3` | Noise_IK / IKpsk1 端到端加密通道（ADR-019） |
| `base64` | `0.22.1` | 配对载荷与公钥 URL-safe Base64 编码（ADR-019） |
| `getrandom` | `0.3.4` | 配对密钥、短码与设备 ID 的 CSPRNG（ADR-019） |
| `qrcode` | `0.14.1` | 配对链接二维码矩阵生成（ADR-019；关闭 image/svg 默认特性） |
| `vte` | `=0.15.0` | `arcpi-pty` VT 序列切分状态机（ADR-023 方案 A，移植自 Winc `winc-pty`） |
| `unicode-width` | `0.2.3` | `arcpi-pty` 字符显示宽度计算（ADR-023 方案 A） |
| `gpui-component` | `=1.1.0` | 桌面通用组件（开关/弹窗/单文件快速预览框，ADR-026） |
| `regex` | `=1.13.2` | 终端查找正则模式（已随 `gpui` 入锁，显式锁定，ADR-026） |
| `image` | `=0.25.10` | 终端 Kitty 内联图片解码（关闭默认特性，ADR-026） |
| `flate2` | `=1.1.11` | 终端 Kitty zlib 解压（`rust_backend`，ADR-026） |
| `toml_edit` | `=0.22.27` | Codex `config.toml` 无损编辑（`parse`、`display`，ADR-027） |

> 图标：Lucide 1.89.0 按需 SVG 已内嵌于 `assets/icons`（`arcpi-ui::icons`），未引入 `gpui-icons` crate。

## 变更记录

| 日期 | 变更 | 原因 |
| --- | --- | --- |
| 2026-12-21 | 初版建立（门禁 2 冻结后） | 阶段 3 初始化 |
| 2026-12-21 | 补充 T-001 锁定依赖版本表 | `Cargo.lock` 首次生成 |
| 2026-12-22 | 依据 ADR-003 修订 P6 允许轻量本地 Git 分支集成 | 用户显式确认增加 Git 集成 |
| 2026-12-22 | 对齐依赖表与 `Cargo.toml`/`Cargo.lock`，移除未使用的 `gpui-icons` 行 | 文档漂移修复（P2） |
| 2026-12-24 | 依据 ADR-019 扩展 P1：增加 Android 远程伴生端边界与远程协议依赖（snow/base64/getrandom） | 用户确认安卓端对齐 Kettu 远程模式并授权 D6 |
| 2026-12-24 | 依据 ADR-019 P1 增加 `arcpi-host` 分层：`arcpi-ui → arcpi-host → arcpi-core`；`arcpi-remote` 禁止依赖 host/core | 宿主编排下沉、远程 RPC 分发落地 |
| 2026-12-24 | 依据 ADR-019 P1c 增加 `qrcode 0.14.1` 依赖（关闭 image/svg 特性） | 设置页展示配对链接二维码 |
| 2026-12-25 | 依据 ADR-023 修订 P6 允许 `arcpi-adapters` 内嵌纯 Win32 ConPTY + 自写 VT500 交互式终端与独享模式 | 用户显式确认升级右侧终端并支持隐藏主会话只看侧边栏+终端 |
| 2026-12-25 | 依据 ADR-023 方案 A 移植 `Winc-dev/crates/winc-pty` 为 `arcpi-pty` 并锁定 `vte = "=0.15.0"`、`unicode-width = "0.2"` | 用户拍板直接复用 Winc 成熟终端内核（Kitty 键盘/reflow/APP_CURSOR/ConPTY） |
| 2026-12-29 | 依据 ADR-026 闭环 P0：远程 `sessions.create` 强制 Space 沙箱、Noise 主机私钥改用 Windows DPAPI 加密，并登记快速预览单文件编辑与锁定依赖 | 全仓 P0 审计修复 |
| 2026-12-29 | 依据 ADR-027 登记 `toml_edit = "=0.22.27"` | 新增 MCP & Skill 托管管理，支持 Codex `config.toml` 无损编辑 |
