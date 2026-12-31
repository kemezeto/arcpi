# ADR-029：MCP 自托管 OAuth 2.1、DPAPI 令牌库与本地 HTTP/SSE 代理

- 日期：2026-12-31
- 状态：已接受

## 背景
ADR-027 Phase 1/2 已打通本机 MCP 托管库、多 Agent 防覆盖同步、精选连接器目录与官方 MCP Registry 在线搜索。但对于远程 OAuth 型 MCP（Notion、Linear、Supabase、Vercel、Sentry、Canva、Atlassian、PostHog 等），若直接写入原始 URL 到各个 Agent CLI 配置，不同 CLI 对 OAuth 的支持不一致（Claude Code / Codex 原生支持，Pi 缺少统一 OAuth 托管），且令牌分散。

## 决策
1. **标准 OAuth 2.1 浏览器登录（零新增第三方 crate，P7）**
   - 自动探测 RFC 9728（`/.well-known/oauth-protected-resource` 与 `WWW-Authenticate: ... resource_metadata="..."`）与 RFC 8414（`/.well-known/oauth-authorization-server`，回退 `/.well-known/openid-configuration`）。
   - 执行 RFC 7591 动态客户端注册（DCR，公共客户端 `token_endpoint_auth_method: "none"`）+ PKCE（`S256`）+ `state` 防 CSRF 校验。
   - 绑定一次性 Loopback 回调（`http://127.0.0.1:<随机端口>/callback`，5 分钟超时），通过现有后台 `ShellExecuteW` 拉起系统默认浏览器，完成后渲染本地落地页。
   - **GitHub 策略**：不复用第三方项目硬编码的 GitHub OAuth App Client ID；默认支持用户填 PAT / `${GITHUB_TOKEN}`，后续可在高级设置自填 GitHub Client ID 启用 Device Flow。
2. **Windows DPAPI 加密令牌库（严守 P9）**
   - 复用 `arcpi-app/src/platform.rs` 已验证的 `dpapi_protect` / `dpapi_unprotect`，将 `access_token` / `refresh_token` / `client_secret` 序列化后加密为 `dpapi:<base64>` 原子落盘至 `%LOCALAPPDATA%\ArcPi\extensions\oauth-store.json`。
   - 禁止明文令牌落盘、禁止进入 UI 契约（`arcpi-contract::oauth::McpOAuthState` 不含任何令牌字段）、禁止打印到日志。
   - 令牌过期前 5 分钟自动续期；上游返回 `401` 时尝试刷新并重试一次；续期失败时将状态置为 `NeedsReconnect`。
3. **WinHTTP 原生 FFI 客户端与本地 MCP HTTP/SSE 代理**
   - 新增 `arcpi-adapters::winhttp_client` 调用 Windows 系统 `winhttp.dll`（自动继承系统代理与系统根证书，支持 Streamable HTTP / SSE 分块流式转发，RAII `Drop` 自动释放句柄）。
   - ArcPi 启动时在 `127.0.0.1:0` 启动本地代理并生成进程级随机 `proxy_token`。
   - 对已通过 OAuth 连接的非免密远程 MCP（`Connected { is_open: false, .. }`），同步到 Claude Code / Codex / Pi 配置文件时仅写入 `http://127.0.0.1:<port>/mcp/<server_id>` 与 `Authorization: Bearer <proxy_token>`；断开连接时自动撤回代理覆盖并恢复直连配置。
4. **分层边界（P2/P3/P4/P5）**
   - `arcpi-contract::oauth`：纯零 IO 状态与更新事件契约（无密钥字段）。
   - `arcpi-adapters::{winhttp_client, mcp_oauth, mcp_proxy}`：底层 WinHTTP、SHA-256 / PKCE / CSPRNG、加密令牌存储抽象与本地 HTTP/SSE 代理。
   - `arcpi-core::services::mcp_service`：扩展 `*_with_overrides` 同步入口，账本摘要按实际写入的传输定义计算。
   - `arcpi-app::runtime`：注入 DPAPI 加解密与 `ShellExecuteW` 打开浏览器回调，桥接至 `arcpi-ui::SessionRuntime`。

## 影响
- 不新增任何第三方 crate，不修改 `Cargo.toml` / `Cargo.lock`。
- 不修改冻结迁移脚本 `V001__init.sql` / `V002__remote.sql`。
- 非 Windows 平台保留清晰错误 stub，确保跨平台语义明确。
