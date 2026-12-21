# 03 统一 Agent 协议契约（v1.0 冻结草案）

> 目标：UI 与核心状态机只认本文件定义的 `AgentCommand`、`AgentEvent`、`AppErrorCode`；Claude Code / Codex / Pi 的原始 JSONL / JSON-RPC 字段**严禁泄漏**出 `arcpi-adapters`。

---

## 1. 统一指令契约（`arcpi-contract::command::AgentCommand`）

```rust
pub enum AgentCommand {
    StartSession {
        session_id: SessionId,
        cwd: PathBuf,
        executable: String,
        model: Option<String>,
        permission_mode: PermissionMode, // 默认 Manual
        extra_args: Vec<String>,
        resume_external_id: Option<String>,
    },
    SendUserMessage {
        session_id: SessionId,
        client_msg_id: String, // 幂等键
        text: String,
        streaming_behavior: Option<StreamingBehavior>, // Steer | FollowUp（可选）
    },
    RespondApproval {
        session_id: SessionId,
        external_request_id: String, // 幂等键
        decision: ApprovalDecision,  // AllowOnce | AllowAlways | Deny
        feedback: Option<String>,
    },
    InterruptTurn {
        session_id: SessionId,
    },
    StopSession {
        session_id: SessionId,
    },
}
```

---

## 2. 统一事件契约（`arcpi-contract::event::AgentEvent`）

所有事件携带信封 `AgentEventEnvelope { session_id, received_at_ms, event }`：

```rust
pub enum AgentEvent {
    SessionStarted {
        external_session_id: String,
        model: Option<String>,
    },
    MessageDelta {
        text: String,
    },
    ThinkingDelta {
        text: String,
    },
    ToolCallStarted {
        call_id: String,
        name: String,
        input_json: String,
    },
    ToolCallFinished {
        call_id: String,
        output_text: String,
        is_error: bool,
        inline_diff: Option<String>, // 仅当工具事件自身携带变更内容
    },
    ApprovalRequested {
        external_request_id: String,
        kind: ApprovalKind,          // CommandExec | FileChange | Permission | UserInput
        summary: String,
        details_json: String,
        options: Vec<ApprovalOption>,
    },
    TurnCompleted {
        usage: Option<TurnUsage>,    // 可选原始 tokens
    },
    ProtocolWarning {
        raw_snippet: String,         // 截断至 ≤ 256 字符
        reason: String,
    },
    ProcessExited {
        exit_code: Option<i32>,
        stderr_summary: Option<String>,
    },
}
```

---

## 3. 三家 Agent 协议映射矩阵

> 依据本机实测：`claude 2.1.337 --help`、`codex 0.177.4 app-server generate-json-schema` 导出 Schema（`ClientRequest.json` / `ServerNotification.json` / `ServerRequest.json`）及 Pi `--mode rpc` 官方文档。

| 统一契约 | Claude Code (`stream-json`) | Codex (`app-server --stdio` JSON-RPC 2.0) | Pi (`--mode rpc` JSONL) |
| --- | --- | --- | --- |
| 启动命令 | `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages`（按配置附 `--model`/`--permission-mode`/`--resume`） | `codex app-server --stdio`，初始化发 `initialize` → `thread/start` 或 `thread/resume` | `pi --mode rpc`（按配置附 `--model`/`--provider`） |
| 发送用户消息 | stdin JSONL user 消息 | `turn/start`（运行中可用 `turn/steer`） | `{"id": ..., "type": "prompt", "message": ..., "streamingBehavior"?: ...}` |
| 流式正文 / 思考 | `stream_event` / assistant text & thinking delta | `item/agentMessage/delta` / `item/reasoning/textDelta` / `item/reasoning/summaryTextDelta` | `message_update` 增量事件 |
| 工具开始 / 结束 | assistant `tool_use` / user `tool_result` | `item/started` / `item/commandExecution/outputDelta` / `item/fileChange/patchUpdated` / `item/completed` | 工具执行开始/更新/结束事件（安装 `pi` 后联调校准） |
| 权限审批请求 | `control_request`（`subtype: "can_use_tool"`） | ServerRequest：`item/commandExecution/requestApproval`、`item/fileChange/requestApproval`、`item/permissions/requestApproval`、`applyPatchApproval`、`execCommandApproval` | 按 RPC 实际返回映射到 `ApprovalRequested` |
| 权限审批回传 | `control_response`（`request_id`, `response.behavior`: `allow`/`deny`） | JSON-RPC response（匹配 request `id`） | 对应 RPC response |
| 中断本轮 | 发送 interrupt 控制帧或 terminate 子进程 | `turn/interrupt` | abort 控制指令或终止子进程 |
| 回合完成 | `result` 事件 | `turn/completed` | `agent_settled` |

> **实施安全备注**：
> 1. 所有子进程调用必须以 `Command::new(executable).args(&args)` 数组形式传参，严禁拼 shell 字符串。
> 2. `codex app-server` 当前标记为 `[experimental]`，反序列化必须使用 `#[serde(default)]` 宽容未知字段，并对未知 notification 只记 debug 日志不中断。
> 3. Claude Code 的 `stream-json` 与权限请求细节，将在阶段 3 骨架完成后用本机 `claude` 做一次真实 fixture 捕获并固化进单元测试。

---

## 4. 统一错误码（`arcpi-contract::error::AppErrorCode`）

严禁使用无语义数字序号，统一大写蛇形字符串：

| 错误码 | 含义 | 处理动作 |
| --- | --- | --- |
| `SPACE_NAME_INVALID` | Space 名称为空或超过 32 字符 | 表单内提示 |
| `SPACE_DIR_NOT_FOUND` | 绑定目录不存在 | 表单内提示 |
| `PROFILE_EXEC_NOT_FOUND` | Agent 可执行文件未找到 | 模板校验提示 / 会话置 `error` |
| `SESSION_CWD_NOT_FOUND` | 会话启动时工作目录已不存在 | 不起进程，会话置 `error` |
| `SESSION_STATUS_INVALID` | 非法状态机转移 | 拒绝修改并记 warn 日志 |
| `SESSION_ARCHIVED_READONLY` | 向已归档会话发消息 | 阻止发送并提示先恢复 |
| `APPROVAL_ALREADY_RESOLVED` | 审批已被处理（幂等重入） | 静默忽略二次写回 |
| `SPLIT_LIMIT_EXCEEDED` | 分屏数超过上限 4 | 提示"最多支持 4 栏并排" |
| `INPUT_EMPTY` | 发送文本为空或仅空白 | 禁用发送，不落盘 |
| `DB_WRITE_FAILED` | SQLite 写入失败 | 弹错误横幅并写 error 日志 |
| `ADAPTER_PROTOCOL_ERROR` | JSONL/JSON-RPC 致命协议错误 | 记录摘要并将会话置 `error` |
| `ADAPTER_SPAWN_FAILED` | 子进程启动失败 | 保留错误详情并将会话置 `error` |
