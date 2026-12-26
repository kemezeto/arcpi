use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

use arcpi_contract::{
    AgentCommand, AgentCommandInfo, AgentEvent, AgentKind, AgentModelInfo, AppError, AppErrorCode,
    AppResult, ApprovalDecision, ApprovalKind, ApprovalOption, PermissionMode, StreamingBehavior,
    TurnUsage,
};
use serde_json::{json, Value};

use crate::common::parse_json_line;
use crate::ProtocolCodec;

const PI_PERMISSION_EXTENSION: &str = r#"// Written by ArcPi: gates Pi tool calls according to the active permission mode.
import { readFileSync } from 'node:fs'

const TITLE = 'ArcPi 工具审批'

const READ_TOOLS = new Set([
  'read', 'read_file', 'grep', 'glob', 'find', 'ls', 'list_dir', 'search',
  'web_search', 'web_fetch', 'fetch', 'tool_search',
])
const EDIT_TOOLS = new Set([
  'edit', 'write', 'multi_edit', 'create_file', 'apply_patch', 'notebook_edit',
])

function toolKind(name) {
  const lower = name.trim().toLowerCase()
  if (EDIT_TOOLS.has(lower)) return 'edit'
  if (READ_TOOLS.has(lower)) return 'read'
  return 'exec'
}

export default function arcpiPermissionGate(pi) {
  const modeFile = process.env.ARCPI_PI_PERMISSION_FILE || ''
  const readMode = () => {
    try {
      return readFileSync(modeFile, 'utf8').trim() || 'manual'
    } catch {
      return 'manual'
    }
  }

  pi.on('tool_call', async (event, ctx) => {
    const toolName = typeof event?.toolName === 'string' ? event.toolName : ''
    if (!toolName) return undefined
    const mode = readMode()
    if (mode === 'bypassPermissions' || mode === 'full_access') return undefined
    const kind = toolKind(toolName)
    if (kind === 'read') return undefined
    if (mode === 'plan' || mode === 'read_only') {
      return {
        block: true,
        reason: '当前处于只读/计划模式，禁止修改文件或执行命令。请仅使用只读工具。',
      }
    }
    if (kind === 'edit' && (mode === 'acceptEdits' || mode === 'accept_edits' || mode === 'auto')) {
      return undefined
    }
    if (!ctx?.hasUI || typeof ctx?.ui?.confirm !== 'function') {
      return { block: true, reason: '权限门控不可用，已阻止工具调用。' }
    }
    const payload = JSON.stringify({
      toolCallId: typeof event?.toolCallId === 'string' ? event.toolCallId : '',
      toolName,
      input: event?.input ?? {},
    })
    let allowed = false
    try {
      allowed = (await ctx.ui.confirm(TITLE, payload)) === true
    } catch {
      allowed = false
    }
    if (!allowed) return { block: true, reason: '用户拒绝了该工具调用。' }
    return undefined
  })
}
"#;

fn pi_permission_mode_value(mode: PermissionMode) -> &'static str {
    match mode {
        PermissionMode::Manual => "manual",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::ReadOnly => "plan",
        PermissionMode::Auto => "auto",
        PermissionMode::FullAccess => "bypassPermissions",
    }
}

fn pi_extension_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("ArcPi")
        .join("pi-extensions")
}

fn sanitize_session_file_part(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn install_pi_permission_gate(
    base_dir: &std::path::Path,
    session_id: &str,
    mode: PermissionMode,
) -> AppResult<(PathBuf, PathBuf)> {
    std::fs::create_dir_all(base_dir).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("创建 Pi 权限门控目录失败：{err}"),
        )
    })?;
    let mode_file = base_dir.join(format!(
        "mode-{}.txt",
        sanitize_session_file_part(session_id)
    ));
    std::fs::write(&mode_file, pi_permission_mode_value(mode)).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("写入 Pi 权限模式文件失败：{err}"),
        )
    })?;
    let extension = base_dir.join("arcpi-permission-gate.mjs");
    let needs_write = std::fs::read_to_string(&extension)
        .map(|current| current != PI_PERMISSION_EXTENSION)
        .unwrap_or(true);
    if needs_write {
        std::fs::write(&extension, PI_PERMISSION_EXTENSION).map_err(|err| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                format!("写入 Pi 权限门控扩展失败：{err}"),
            )
        })?;
    }
    Ok((mode_file, extension))
}

/// 当前等待用户回答的 Pi 扩展 UI 请求类型。
#[derive(Debug, Clone)]
enum PiPendingDialog {
    Select { choices: Vec<String> },
    Confirm,
    Input,
}

#[derive(Debug, Clone)]
enum PiPendingRequest {
    GetState,
    GetModels,
    GetLevels,
    GetCommands,
    GetStats,
    SetModel,
    SetThinkingLevel(Option<String>),
}

/// Pi 编码 Agent `--mode rpc` JSONL 协议编解码器。
#[derive(Default)]
pub struct PiAdapter {
    next_id: u64,
    pending_dialogs: HashMap<String, PiPendingDialog>,
    pending_requests: HashMap<String, PiPendingRequest>,
    models: Vec<AgentModelInfo>,
    commands: Vec<AgentCommandInfo>,
    available_levels: Vec<String>,
    current_model: Option<String>,
    thinking_level: Option<String>,
    session_emitted: bool,
    outgoing_frames: Vec<String>,
    /// 上一轮 `get_session_stats` 的累计计数（输入/输出/缓存读/缓存写），用于计算单轮增量。
    cumulative_tokens: (u64, u64, u64, u64),
    context_window: Option<u64>,
    permission_mode: PermissionMode,
    /// 当前本机会话的权限模式文件（由 Pi 扩展在每次 tool_call 时读取）。
    permission_mode_file: RefCell<Option<PathBuf>>,
    /// 启动子进程时需要注入的环境变量（含 WSL 场景的 Linux 路径与 WSLENV）。
    spawn_env_pairs: RefCell<Vec<(String, String)>>,
    /// 最近一次 assistant `message_end` 的失败原因（`stopReason == "error"`）。
    turn_error: Option<String>,
    /// 最近一次 `agent_settled` 是否为主动中止。
    turn_aborted: bool,
    /// 启动握手（get_state 响应）是否完成。
    handshake_done: bool,
}

impl PiAdapter {
    pub fn new() -> Self {
        let mut adapter = Self::default();
        adapter.next_id = 1;
        adapter
    }

    fn alloc_id(&mut self) -> String {
        let id = format!("arcpi-{}", self.next_id);
        self.next_id += 1;
        id
    }

    fn request_frame(&mut self, pending: PiPendingRequest, mut frame: Value) -> AppResult<String> {
        let id = self.alloc_id();
        frame["id"] = Value::String(id.clone());
        self.pending_requests.insert(id, pending);
        serde_json::to_string(&frame)
            .map_err(|e| AppError::new(AppErrorCode::AdapterProtocolError, e.to_string()))
    }

    fn model_thinking_levels(model: &Value) -> Vec<String> {
        if model.get("reasoning").and_then(Value::as_bool) != Some(true) {
            return Vec::new();
        }
        const LEVELS: [&str; 7] = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
        let map = model.get("thinkingLevelMap").and_then(Value::as_object);
        LEVELS
            .iter()
            .filter(|level| match map.and_then(|map| map.get(**level)) {
                Some(Value::Null) => false,
                Some(Value::String(text)) => {
                    if **level == "xhigh" || **level == "max" {
                        !text.trim().is_empty()
                    } else {
                        true
                    }
                }
                Some(_) => false,
                None => !(**level == "xhigh" || **level == "max"),
            })
            .map(|level| (*level).to_owned())
            .collect()
    }

    fn parse_model_info(model: &Value) -> Option<AgentModelInfo> {
        let provider = model.get("provider").and_then(Value::as_str)?.trim();
        let id = model.get("id").and_then(Value::as_str)?.trim();
        if provider.is_empty() || id.is_empty() || provider.starts_with("kettu_") {
            return None;
        }
        let name = model
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let levels = Self::model_thinking_levels(model);
        Some(AgentModelInfo {
            value: format!("{provider}/{id}"),
            resolved_model: Some(id.to_owned()),
            display_name: format!("{provider}/{name}"),
            description: model
                .get("api")
                .and_then(Value::as_str)
                .map(str::to_owned)
                .unwrap_or_default(),
            supports_effort: !levels.is_empty()
                || model.get("reasoning").and_then(Value::as_bool) == Some(true),
            supported_effort_levels: levels,
            supports_fast_mode: false,
            supports_auto_mode: false,
        })
    }

    fn apply_levels_to_models(&mut self) {
        if self.available_levels.is_empty() {
            return;
        }
        if let Some(current) = self.current_model.as_deref() {
            if let Some(info) = self
                .models
                .iter_mut()
                .find(|info| info.value.eq_ignore_ascii_case(current))
            {
                info.supported_effort_levels = self.available_levels.clone();
                info.supports_effort = true;
            }
        }
    }

    fn session_config_event(&self) -> AgentEvent {
        AgentEvent::SessionConfig {
            models: self.models.clone(),
            current_model: self.current_model.clone(),
            permission_mode: None,
            fast_mode_state: None,
            claude_code_version: None,
            commands: self.commands.clone(),
        }
    }

    fn queue_refresh(&mut self) {
        if let Ok(frame) =
            self.request_frame(PiPendingRequest::GetState, json!({ "type": "get_state" }))
        {
            self.outgoing_frames.push(frame);
        }
        if let Ok(frame) = self.request_frame(
            PiPendingRequest::GetLevels,
            json!({ "type": "get_available_thinking_levels" }),
        ) {
            self.outgoing_frames.push(frame);
        }
    }

    fn write_permission_mode_file(&self, mode: PermissionMode) -> std::io::Result<()> {
        if let Some(path) = self.permission_mode_file.borrow().as_ref() {
            std::fs::write(path, pi_permission_mode_value(mode))?;
        }
        Ok(())
    }

    /// 结束当前 Pi 回合：未中止且存在回合错误时产出 `TurnFailed`，否则产出 `TurnCompleted`。
    fn finish_turn_event(&mut self, usage: Option<TurnUsage>) -> AgentEvent {
        let error = self.turn_error.take();
        let aborted = std::mem::take(&mut self.turn_aborted);
        if !aborted {
            if let Some(reason) = error {
                return AgentEvent::TurnFailed { reason };
            }
        }
        AgentEvent::TurnCompleted { usage }
    }

    fn parse_extension_ui_request(&mut self, val: &Value) -> Vec<AgentEvent> {
        let method = val.get("method").and_then(Value::as_str).unwrap_or("");
        if !matches!(method, "select" | "confirm" | "input" | "editor") {
            return Vec::new();
        }
        let req_id = val
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        if req_id.is_empty() {
            return Vec::new();
        }
        let title = val
            .get("title")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let message = val
            .get("message")
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("");
        let mut summary = if !title.is_empty() {
            title.to_owned()
        } else if !message.is_empty() {
            message.to_owned()
        } else {
            "Pi 请求确认".to_owned()
        };
        let (kind, details_json, pending) = match method {
            "select" => {
                let choices: Vec<String> = val
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|opts| {
                        opts.iter()
                            .map(|opt| match opt {
                                Value::String(s) => s.clone(),
                                other => other.to_string(),
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let question = if !title.is_empty() {
                    title.to_owned()
                } else if !message.is_empty() {
                    message.to_owned()
                } else {
                    "请选择".to_owned()
                };
                let mut detail = val.clone();
                detail["questions"] = json!([{
                    "header": if title.is_empty() { "Pi 选择" } else { title },
                    "question": question,
                    "options": choices.iter().map(|choice| json!({ "label": choice })).collect::<Vec<_>>(),
                }]);
                (
                    ApprovalKind::UserInput,
                    detail.to_string(),
                    PiPendingDialog::Select { choices },
                )
            }
            "confirm" => {
                let parsed = val
                    .get("message")
                    .and_then(Value::as_str)
                    .and_then(|message| serde_json::from_str::<Value>(message).ok());
                let unwrapped = parsed.as_ref().and_then(|payload| {
                    let name = payload
                        .get("toolName")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())?;
                    let input = payload.get("input")?;
                    Some((name.to_owned(), input.clone()))
                });
                if let Some((tool_name, input)) = unwrapped {
                    let kind = match tool_name.to_ascii_lowercase().as_str() {
                        "write" | "edit" | "multi_edit" | "create_file" | "apply_patch"
                        | "notebook_edit" => ApprovalKind::FileChange,
                        "bash" | "shell" | "exec" | "command" | "run_command" | "powershell" => {
                            ApprovalKind::CommandExec
                        }
                        _ => ApprovalKind::Permission,
                    };
                    summary = format!("请求调用工具 {tool_name}");
                    let details = serde_json::to_string(&input).unwrap_or_else(|_| "{}".to_owned());
                    (kind, details, PiPendingDialog::Confirm)
                } else {
                    let tool_name = parsed.as_ref().and_then(|payload| {
                        payload
                            .get("toolName")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                    });
                    if let Some(name) = tool_name.filter(|name| !name.is_empty()) {
                        summary = format!("{summary} · {name}");
                    }
                    (
                        ApprovalKind::Permission,
                        val.to_string(),
                        PiPendingDialog::Confirm,
                    )
                }
            }
            "input" | "editor" => {
                let question = if !title.is_empty() {
                    title.to_owned()
                } else if !message.is_empty() {
                    message.to_owned()
                } else {
                    "请输入".to_owned()
                };
                let mut detail = val.clone();
                detail["questions"] = json!([{
                    "header": if title.is_empty() { "Pi 输入" } else { title },
                    "question": question,
                    "options": [],
                    "isOther": true,
                    "isSecret": val.get("isSecret").and_then(Value::as_bool).unwrap_or(false),
                }]);
                (
                    ApprovalKind::UserInput,
                    detail.to_string(),
                    PiPendingDialog::Input,
                )
            }
            _ => (
                ApprovalKind::UserInput,
                val.to_string(),
                PiPendingDialog::Input,
            ),
        };
        self.pending_dialogs.insert(req_id.clone(), pending);
        vec![AgentEvent::ApprovalRequested {
            external_request_id: req_id,
            kind,
            summary,
            details_json,
            options: vec![
                ApprovalOption {
                    decision: ApprovalDecision::AllowOnce,
                    label: "允许".to_owned(),
                },
                ApprovalOption {
                    decision: ApprovalDecision::Deny,
                    label: "拒绝".to_owned(),
                },
            ],
        }]
    }

    fn parse_response(&mut self, val: &Value, raw: &str) -> Vec<AgentEvent> {
        let id = val
            .get("id")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .unwrap_or_default();
        let command = val
            .get("command")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let success = val.get("success").and_then(Value::as_bool).unwrap_or(false);
        let pending = self.pending_requests.remove(&id);
        if !success {
            let error = val
                .get("error")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("Pi 请求失败");
            if matches!(&pending, Some(PiPendingRequest::GetState)) {
                self.handshake_done = true;
                return vec![AgentEvent::ProcessExited {
                    exit_code: None,
                    stderr_summary: Some(format!("启动 Pi 会话失败：{error}")),
                }];
            }
            let mut events = vec![AgentEvent::ProtocolWarning {
                reason: format!("Pi {command} 失败：{error}"),
                raw_snippet: raw.chars().take(256).collect(),
            }];
            if matches!(pending, Some(PiPendingRequest::GetStats)) {
                let event = self.finish_turn_event(None);
                events.push(event);
            }
            return events;
        }
        let data = val.get("data").cloned().unwrap_or(Value::Null);
        match pending {
            Some(PiPendingRequest::GetState) => {
                self.handshake_done = true;
                let mut events = Vec::new();
                if let Some(model) = data.get("model").filter(|m| m.is_object()) {
                    if let Some(window) = model
                        .get("contextWindow")
                        .and_then(Value::as_u64)
                        .filter(|window| *window > 0)
                    {
                        self.context_window = Some(window);
                    }
                    if let Some(info) = Self::parse_model_info(model) {
                        self.current_model = Some(info.value.clone());
                        if !self
                            .models
                            .iter()
                            .any(|existing| existing.value.eq_ignore_ascii_case(&info.value))
                        {
                            self.models.push(info);
                        }
                    }
                }
                if let Some(level) = data
                    .get("thinkingLevel")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.thinking_level = Some(level.to_owned());
                }
                let session_id = data
                    .get("sessionId")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("");
                if !self.session_emitted && !session_id.is_empty() {
                    self.session_emitted = true;
                    events.push(AgentEvent::SessionStarted {
                        external_session_id: session_id.to_owned(),
                        model: self.current_model.clone(),
                    });
                }
                self.apply_levels_to_models();
                events.push(self.session_config_event());
                events
            }
            Some(PiPendingRequest::GetModels) => {
                let mut models = Vec::new();
                if let Some(list) = data.get("models").and_then(Value::as_array) {
                    for model in list {
                        if let Some(info) = Self::parse_model_info(model) {
                            if !models.iter().any(|existing: &AgentModelInfo| {
                                existing.value.eq_ignore_ascii_case(&info.value)
                            }) {
                                models.push(info);
                            }
                        }
                    }
                }
                if !models.is_empty() {
                    self.models = models;
                }
                self.apply_levels_to_models();
                vec![self.session_config_event()]
            }
            Some(PiPendingRequest::GetLevels) => {
                let levels: Vec<String> = data
                    .get("levels")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                if !levels.is_empty() {
                    self.available_levels = levels;
                }
                self.apply_levels_to_models();
                vec![self.session_config_event()]
            }
            Some(PiPendingRequest::GetCommands) => {
                let commands = data
                    .get("commands")
                    .and_then(Value::as_array)
                    .map(|items| {
                        items
                            .iter()
                            .filter_map(|entry| {
                                let name = entry
                                    .get("name")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .filter(|name| !name.is_empty())?
                                    .trim_start_matches('/')
                                    .to_owned();
                                let description = entry
                                    .get("description")
                                    .and_then(Value::as_str)
                                    .map(str::trim)
                                    .unwrap_or("")
                                    .to_owned();
                                let source = entry
                                    .get("source")
                                    .and_then(Value::as_str)
                                    .map(str::to_owned);
                                Some(AgentCommandInfo {
                                    name,
                                    description,
                                    source,
                                    argument_hint: None,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                self.commands = commands;
                vec![self.session_config_event()]
            }
            Some(PiPendingRequest::SetModel) => {
                if data.is_object() {
                    if let Some(window) = data
                        .get("contextWindow")
                        .and_then(Value::as_u64)
                        .filter(|window| *window > 0)
                    {
                        self.context_window = Some(window);
                    }
                    if let Some(info) = Self::parse_model_info(&data) {
                        self.current_model = Some(info.value.clone());
                        if !self
                            .models
                            .iter()
                            .any(|existing| existing.value.eq_ignore_ascii_case(&info.value))
                        {
                            self.models.push(info);
                        }
                    }
                }
                self.queue_refresh();
                vec![self.session_config_event()]
            }
            Some(PiPendingRequest::GetStats) => {
                let token = |key: &str| {
                    data.pointer(&format!("/tokens/{key}"))
                        .and_then(Value::as_u64)
                        .unwrap_or(0)
                };
                let input = token("input");
                let output = token("output");
                let cache_read = token("cacheRead");
                let cache_write = token("cacheWrite");
                let delta = |current: u64, previous: u64| current.saturating_sub(previous);
                let (prev_in, prev_out, prev_read, prev_write) = self.cumulative_tokens;
                self.cumulative_tokens = (input, output, cache_read, cache_write);
                let cost_usd = data
                    .get("cost")
                    .and_then(Value::as_f64)
                    .filter(|cost| cost.is_finite() && *cost >= 0.0)
                    .unwrap_or(0.0);
                let context_window = data
                    .pointer("/contextUsage/contextWindow")
                    .and_then(Value::as_u64)
                    .filter(|window| *window > 0)
                    .or(self.context_window);
                let usage = TurnUsage {
                    input_tokens: Some(delta(input, prev_in)),
                    output_tokens: Some(delta(output, prev_out)),
                    cache_read_tokens: Some(delta(cache_read, prev_read)),
                    cache_creation_tokens: Some(delta(cache_write, prev_write)),
                    context_window,
                    total_cost_microusd: Some((cost_usd * 1_000_000.0).round() as u64),
                    model_usage: None,
                };
                let event = self.finish_turn_event(Some(usage));
                vec![event]
            }
            Some(PiPendingRequest::SetThinkingLevel(level)) => {
                if let Some(level) = level {
                    self.thinking_level = Some(level);
                }
                self.queue_refresh();
                vec![self.session_config_event()]
            }
            None => Vec::new(),
        }
    }
}

impl ProtocolCodec for PiAdapter {
    fn kind(&self) -> AgentKind {
        AgentKind::Pi
    }

    fn handshake_complete(&self) -> bool {
        self.handshake_done
    }

    fn build_spawn_args(&self, cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        let AgentCommand::StartSession {
            session_id,
            cwd,
            executable,
            model,
            permission_mode,
            effort,
            resume_external_id,
            fork_session,
            extra_args,
            ..
        } = cmd
        else {
            return Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "PiAdapter 仅接受 StartSession 构建启动参数",
            ));
        };
        let mut args = vec!["--mode".to_owned(), "rpc".to_owned()];
        let wsl_distro =
            arcpi_contract::wsl_target_for_path(&cwd.to_string_lossy()).map(|(distro, _)| distro);
        let (mode_file, extension) =
            install_pi_permission_gate(&pi_extension_dir(), session_id.as_str(), *permission_mode)?;
        *self.permission_mode_file.borrow_mut() = Some(mode_file.clone());
        let mut env_pairs = Vec::new();
        if let Some(distro) = wsl_distro {
            let map_wsl_path = |path: &std::path::Path| -> AppResult<String> {
                arcpi_contract::map_windows_path_to_wsl(&path.to_string_lossy(), &distro)
                    .ok_or_else(|| {
                        AppError::new(
                            AppErrorCode::AdapterProtocolError,
                            "无法将 Pi 权限门控路径映射到 WSL 发行版，请检查 Windows 与发行版挂载配置",
                        )
                    })
            };
            args.push("-e".to_owned());
            args.push(map_wsl_path(&extension)?);
            env_pairs.push((
                "ARCPI_PI_PERMISSION_FILE".to_owned(),
                map_wsl_path(&mode_file)?,
            ));
            let mut wsl_env = std::env::var("WSLENV").unwrap_or_default();
            let has_var = wsl_env
                .split(':')
                .any(|part| part.split('/').next() == Some("ARCPI_PI_PERMISSION_FILE"));
            if !has_var {
                if !wsl_env.is_empty() {
                    wsl_env.push(':');
                }
                wsl_env.push_str("ARCPI_PI_PERMISSION_FILE");
            }
            env_pairs.push(("WSLENV".to_owned(), wsl_env));
        } else {
            args.push("-e".to_owned());
            args.push(extension.to_string_lossy().into_owned());
            env_pairs.push((
                "ARCPI_PI_PERMISSION_FILE".to_owned(),
                mode_file.to_string_lossy().into_owned(),
            ));
        }
        *self.spawn_env_pairs.borrow_mut() = env_pairs;
        if let Some(session) = resume_external_id
            .as_deref()
            .map(str::trim)
            .filter(|session| !session.is_empty())
        {
            args.push(if *fork_session { "--fork" } else { "--session" }.to_owned());
            args.push(session.to_owned());
        }
        if let Some(m) = model
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            args.push("--model".to_owned());
            args.push(m.to_owned());
        }
        if let Some(level) = effort
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        {
            args.push("--thinking".to_owned());
            args.push(level.to_owned());
        }
        for arg in extra_args {
            let trimmed = arg.trim();
            let lower = trimmed.to_ascii_lowercase();
            if lower.contains("dangerously-skip")
                || lower.contains("skip-permissions")
                || lower.contains("bypass-approvals")
                || lower.contains("bypass-approval")
            {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "禁止传入跳过审批参数",
                ));
            }
            if !trimmed.is_empty() {
                args.push(trimmed.to_owned());
            }
        }
        Ok((executable.clone(), args))
    }

    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>> {
        match cmd {
            AgentCommand::StartSession {
                permission_mode, ..
            } => {
                self.pending_requests.clear();
                self.models.clear();
                self.commands.clear();
                self.available_levels.clear();
                self.current_model = None;
                self.thinking_level = None;
                self.session_emitted = false;
                self.outgoing_frames.clear();
                self.cumulative_tokens = (0, 0, 0, 0);
                self.context_window = None;
                self.permission_mode = *permission_mode;
                self.turn_error = None;
                self.turn_aborted = false;
                self.handshake_done = false;
                self.write_permission_mode_file(*permission_mode)
                    .map_err(|err| {
                        AppError::new(
                            AppErrorCode::AdapterProtocolError,
                            format!("更新 Pi 权限模式失败：{err}"),
                        )
                    })?;
                let state =
                    self.request_frame(PiPendingRequest::GetState, json!({ "type": "get_state" }))?;
                let models = self.request_frame(
                    PiPendingRequest::GetModels,
                    json!({ "type": "get_available_models" }),
                )?;
                let levels = self.request_frame(
                    PiPendingRequest::GetLevels,
                    json!({ "type": "get_available_thinking_levels" }),
                )?;
                let commands = self.request_frame(
                    PiPendingRequest::GetCommands,
                    json!({ "type": "get_commands" }),
                )?;
                Ok(vec![state, models, levels, commands])
            }
            AgentCommand::SendUserMessage {
                text,
                streaming_behavior,
                attachments,
                ..
            } => {
                let images: Vec<Value> = attachments
                    .iter()
                    .filter_map(|attachment| {
                        crate::attachments::read_image_attachment(attachment).map(
                            |(mime_type, data)| {
                                json!({
                                    "type": "image",
                                    "data": data,
                                    "mimeType": mime_type,
                                })
                            },
                        )
                    })
                    .collect();
                let mut frame = if *streaming_behavior == Some(StreamingBehavior::Steer) {
                    json!({
                        "id": self.alloc_id(),
                        "type": "steer",
                        "message": text,
                    })
                } else {
                    let mut frame = json!({
                        "id": self.alloc_id(),
                        "type": "prompt",
                        "message": text,
                    });
                    if let Some(behavior) = streaming_behavior {
                        frame["streamingBehavior"] = Value::String(
                            match behavior {
                                StreamingBehavior::Steer => "steer",
                                StreamingBehavior::FollowUp => "followUp",
                            }
                            .to_owned(),
                        );
                    }
                    frame
                };
                if !images.is_empty() {
                    frame["images"] = Value::Array(images);
                }
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::InterruptTurn { .. } => {
                let clear = json!({ "id": self.alloc_id(), "type": "clear_queue" });
                let abort = json!({ "id": self.alloc_id(), "type": "abort" });
                Ok(vec![
                    serde_json::to_string(&clear).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                    serde_json::to_string(&abort).map_err(|e| {
                        AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                    })?,
                ])
            }
            AgentCommand::RespondApproval {
                external_request_id,
                decision,
                feedback,
                ..
            } => {
                let allow = matches!(
                    decision,
                    ApprovalDecision::AllowOnce | ApprovalDecision::AllowAlways
                );
                let pending = self.pending_dialogs.remove(external_request_id);
                let mut frame = json!({
                    "type": "extension_ui_response",
                    "id": external_request_id,
                });
                match pending {
                    Some(PiPendingDialog::Select { choices }) => {
                        if !allow {
                            frame["cancelled"] = Value::Bool(true);
                        } else if let Some(value) =
                            feedback.as_deref().map(str::trim).filter(|s| !s.is_empty())
                        {
                            frame["value"] = Value::String(value.to_owned());
                        } else if let Some(first) = choices.first() {
                            frame["value"] = Value::String(first.clone());
                        } else {
                            frame["cancelled"] = Value::Bool(true);
                        }
                    }
                    Some(PiPendingDialog::Confirm) | None => {
                        frame["confirmed"] = Value::Bool(allow);
                    }
                    Some(PiPendingDialog::Input) => {
                        if allow {
                            if let Some(value) =
                                feedback.as_deref().map(str::trim).filter(|s| !s.is_empty())
                            {
                                frame["value"] = Value::String(value.to_owned());
                            } else {
                                frame["cancelled"] = Value::Bool(true);
                            }
                        } else {
                            frame["cancelled"] = Value::Bool(true);
                        }
                    }
                }
                Ok(vec![serde_json::to_string(&frame).map_err(|e| {
                    AppError::new(AppErrorCode::AdapterProtocolError, e.to_string())
                })?])
            }
            AgentCommand::SetModel { model, .. } => {
                let Some(raw) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
                    return Ok(Vec::new());
                };
                let Some((provider, model_id)) = raw
                    .split_once('/')
                    .filter(|(provider, id)| !provider.is_empty() && !id.is_empty())
                else {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("Pi 模型切换需要 provider/modelId 格式，收到：{raw}"),
                    ));
                };
                let frame = self.request_frame(
                    PiPendingRequest::SetModel,
                    json!({
                        "type": "set_model",
                        "provider": provider,
                        "modelId": model_id,
                    }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::SetEffort { effort, .. } => {
                let level = match effort
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
                {
                    Some(level) => level.to_owned(),
                    None => {
                        if self.available_levels.iter().any(|l| l == "medium") {
                            "medium".to_owned()
                        } else if let Some(first) = self.available_levels.first() {
                            first.clone()
                        } else {
                            return Ok(Vec::new());
                        }
                    }
                };
                let frame = self.request_frame(
                    PiPendingRequest::SetThinkingLevel(Some(level.clone())),
                    json!({ "type": "set_thinking_level", "level": level }),
                )?;
                Ok(vec![frame])
            }
            AgentCommand::StopSubagent { .. } => Err(AppError::new(
                AppErrorCode::AdapterProtocolError,
                "Pi 暂不支持停止单个子任务",
            )),
            AgentCommand::SetPermissionMode { mode, .. } => {
                if self.permission_mode_file.borrow().is_none() {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        "Pi 权限门控仅支持本机 Windows/桌面会话",
                    ));
                }
                self.permission_mode = *mode;
                let result = self.write_permission_mode_file(*mode);
                if let Err(err) = result {
                    return Err(AppError::new(
                        AppErrorCode::AdapterProtocolError,
                        format!("更新 Pi 权限模式失败：{err}"),
                    ));
                }
                Ok(Vec::new())
            }
            AgentCommand::SetFastMode { .. } | AgentCommand::SetUltracode { .. } => {
                Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "Pi 暂不支持该会话配置项",
                ))
            }
            AgentCommand::StopSession { .. } => Ok(Vec::new()),
        }
    }

    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Vec::new();
        }
        let val = match parse_json_line(trimmed) {
            Ok(v) => v,
            Err(warn) => return vec![*warn],
        };
        let event_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        match event_type {
            "response" => self.parse_response(&val, trimmed),
            "session" | "session_started" => {
                let session_id = val
                    .get("sessionId")
                    .or_else(|| val.get("session_id"))
                    .or_else(|| val.pointer("/session/id"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                if session_id.is_empty() {
                    Vec::new()
                } else {
                    self.session_emitted = true;
                    vec![AgentEvent::SessionStarted {
                        external_session_id: session_id,
                        model: self.current_model.clone().or_else(|| {
                            val.get("model").and_then(Value::as_str).map(str::to_owned)
                        }),
                    }]
                }
            }
            "message_update" => {
                let delta_type = val
                    .pointer("/assistantMessageEvent/type")
                    .or_else(|| val.get("deltaType"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let delta = val
                    .pointer("/assistantMessageEvent/delta")
                    .or_else(|| val.get("delta"))
                    .and_then(Value::as_str);
                if delta_type == "thinking_delta" {
                    delta
                        .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                        .unwrap_or_default()
                } else if delta_type == "toolcall_end" {
                    let call = val.pointer("/assistantMessageEvent/toolCall");
                    if let Some(call) = call {
                        let call_id = call
                            .get("id")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned();
                        let name = call
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("Tool")
                            .to_owned();
                        let input = call.get("arguments").cloned().unwrap_or(Value::Null);
                        if call_id.is_empty() {
                            Vec::new()
                        } else {
                            vec![AgentEvent::ToolCallStarted {
                                call_id,
                                name,
                                input_json: input.to_string(),
                            }]
                        }
                    } else {
                        Vec::new()
                    }
                } else {
                    delta
                        .map(|t| vec![AgentEvent::MessageDelta { text: t.to_owned() }])
                        .unwrap_or_default()
                }
            }
            "thinking_delta" | "thinking" => val
                .get("delta")
                .or_else(|| val.get("text"))
                .and_then(Value::as_str)
                .map(|t| vec![AgentEvent::ThinkingDelta { text: t.to_owned() }])
                .unwrap_or_default(),
            "thinking_level_changed" => {
                if let Some(level) = val
                    .get("level")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    self.thinking_level = Some(level.to_owned());
                }
                Vec::new()
            }
            "tool_execution_start" | "tool_call" | "tool_call_start" => {
                let call_id = val
                    .get("toolCallId")
                    .or_else(|| val.get("tool_call_id"))
                    .or_else(|| val.get("callId"))
                    .or_else(|| val.get("id"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let name = val
                    .get("toolName")
                    .or_else(|| val.get("tool_name"))
                    .or_else(|| val.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or("Tool")
                    .to_owned();
                let input_json = val
                    .get("args")
                    .or_else(|| val.get("input"))
                    .or_else(|| val.get("arguments"))
                    .cloned()
                    .unwrap_or(Value::Null)
                    .to_string();
                vec![AgentEvent::ToolCallStarted {
                    call_id,
                    name,
                    input_json,
                }]
            }
            "tool_execution_end" | "tool_call_end" | "tool_result" => {
                let call_id = val
                    .get("toolCallId")
                    .or_else(|| val.get("tool_call_id"))
                    .or_else(|| val.get("callId"))
                    .or_else(|| val.get("id"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let output_text = val
                    .get("result")
                    .or_else(|| val.get("output"))
                    .or_else(|| val.get("partialResult"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let is_error = val
                    .get("isError")
                    .or_else(|| val.get("is_error"))
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| val.get("error").is_some_and(|e| !e.is_null()));
                let inline_diff = val
                    .get("diff")
                    .or_else(|| val.pointer("/result/diff"))
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                vec![AgentEvent::ToolCallFinished {
                    call_id,
                    output_text,
                    is_error,
                    inline_diff,
                }]
            }
            "compaction_start" => vec![AgentEvent::ContextCompaction {
                phase: "started".to_owned(),
                detail: val.get("reason").and_then(Value::as_str).map(str::to_owned),
            }],
            "compaction_end" => {
                let aborted = val.get("aborted").and_then(Value::as_bool).unwrap_or(false);
                let detail = val
                    .get("errorMessage")
                    .or_else(|| val.pointer("/result/summary"))
                    .and_then(Value::as_str)
                    .map(|text| text.chars().take(160).collect::<String>());
                vec![AgentEvent::ContextCompaction {
                    phase: if aborted { "aborted" } else { "completed" }.to_owned(),
                    detail,
                }]
            }
            "extension_ui_request" => self.parse_extension_ui_request(&val),
            "approval_request" | "tool_approval_request" | "permission_request" => {
                let req_id = val
                    .get("id")
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_default();
                let summary = val
                    .get("summary")
                    .or_else(|| val.get("message"))
                    .or_else(|| val.get("toolName"))
                    .and_then(Value::as_str)
                    .unwrap_or("Pi 请求确认")
                    .to_owned();
                vec![AgentEvent::ApprovalRequested {
                    external_request_id: req_id,
                    kind: ApprovalKind::Permission,
                    summary,
                    details_json: val.to_string(),
                    options: Vec::new(),
                }]
            }
            "message_end" => {
                let message = val.get("message").unwrap_or(&val);
                let is_assistant = message
                    .get("role")
                    .and_then(Value::as_str)
                    .is_some_and(|role| role.eq_ignore_ascii_case("assistant"));
                if is_assistant
                    && message
                        .get("stopReason")
                        .and_then(Value::as_str)
                        .is_some_and(|reason| reason.eq_ignore_ascii_case("error"))
                {
                    let reason = message
                        .get("errorMessage")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .unwrap_or("Pi 回合失败")
                        .to_owned();
                    self.turn_error = Some(reason);
                }
                Vec::new()
            }
            "error" | "extension_error" => {
                let reason = val
                    .get("error")
                    .or_else(|| val.get("message"))
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .unwrap_or_else(|| trimmed.chars().take(256).collect());
                vec![AgentEvent::ProtocolWarning {
                    raw_snippet: trimmed.chars().take(256).collect(),
                    reason,
                }]
            }
            "agent_settled" => {
                self.turn_aborted = val.get("aborted").and_then(Value::as_bool).unwrap_or(false);
                // 以 agent_settled 作为整轮真正结束：再请求一次会话统计以换算单轮 usage。
                match self.request_frame(
                    PiPendingRequest::GetStats,
                    json!({ "type": "get_session_stats" }),
                ) {
                    Ok(frame) => {
                        self.outgoing_frames.push(frame);
                        Vec::new()
                    }
                    Err(_) => {
                        let event = self.finish_turn_event(None);
                        vec![event]
                    }
                }
            }
            "agent_end" | "turn_end" => Vec::new(),
            _ => Vec::new(),
        }
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        std::mem::take(&mut self.outgoing_frames)
    }

    fn spawn_env(&self) -> Vec<(String, String)> {
        self.spawn_env_pairs.borrow().clone()
    }
}

impl Drop for PiAdapter {
    fn drop(&mut self) {
        if let Some(path) = self.permission_mode_file.borrow().as_ref() {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arcpi_contract::SessionId;

    fn start_cmd() -> AgentCommand {
        static NEXT_SESSION: std::sync::atomic::AtomicUsize =
            std::sync::atomic::AtomicUsize::new(1);
        let session = NEXT_SESSION.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        AgentCommand::StartSession {
            session_id: SessionId::from_raw(format!("pi-test-{session}")),
            cwd: std::path::PathBuf::from("."),
            executable: "pi".to_owned(),
            model: None,
            permission_mode: Default::default(),
            extra_args: Vec::new(),
            resume_external_id: None,
            fork_session: false,
            effort: None,
            fast_mode: None,
            ultracode: None,
            prompt_suggestions: false,
        }
    }

    #[test]
    fn pi_rejects_dangerous_skip_permission_args() {
        let adapter = PiAdapter::new();
        let mut cmd = start_cmd();
        if let AgentCommand::StartSession { extra_args, .. } = &mut cmd {
            extra_args.push("--dangerously-skip-permissions".to_owned());
        }
        let err = adapter
            .build_spawn_args(&cmd)
            .expect_err("dangerous args must be rejected");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }

    #[test]
    fn pi_builds_model_and_thinking_args() {
        let mut adapter = PiAdapter::new();
        let mut cmd = start_cmd();
        if let AgentCommand::StartSession {
            model,
            effort,
            resume_external_id,
            ..
        } = &mut cmd
        {
            *model = Some("anthropic/claude-sonnet".to_owned());
            *effort = Some("high".to_owned());
            *resume_external_id = Some("pi-sess-1".to_owned());
        }
        let (exec, args) = adapter.build_spawn_args(&cmd).expect("args");
        assert_eq!(exec, "pi");
        assert!(args.starts_with(&["--mode".to_owned(), "rpc".to_owned()]));
        let ext_pos = args
            .iter()
            .position(|arg| arg == "-e")
            .expect("permission gate extension arg");
        assert!(args[ext_pos + 1].ends_with("arcpi-permission-gate.mjs"));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--session", "pi-sess-1"]));
        assert!(args
            .windows(2)
            .any(|pair| pair == ["--model", "anthropic/claude-sonnet"]));
        assert!(args.windows(2).any(|pair| pair == ["--thinking", "high"]));

        let env = adapter.spawn_env();
        let mode_file = env
            .iter()
            .find(|(key, _)| key == "ARCPI_PI_PERMISSION_FILE")
            .map(|(_, value)| value.clone())
            .expect("permission mode file env");
        assert_eq!(
            std::fs::read_to_string(&mode_file).unwrap_or_default(),
            "manual"
        );
        adapter
            .encode_command(&AgentCommand::SetPermissionMode {
                session_id: SessionId::from_raw("s1"),
                mode: PermissionMode::ReadOnly,
            })
            .expect("switch pi permission mode");
        assert_eq!(
            std::fs::read_to_string(&mode_file).unwrap_or_default(),
            "plan"
        );
    }

    #[test]
    fn pi_wsl_installs_gate_with_linux_paths_and_wslenv() {
        let mut adapter = PiAdapter::new();
        let mut cmd = start_cmd();
        if let AgentCommand::StartSession {
            cwd,
            permission_mode,
            ..
        } = &mut cmd
        {
            *cwd = std::path::PathBuf::from(r"\\wsl.localhost\Ubuntu\home\me\repo");
            *permission_mode = PermissionMode::Manual;
        }
        let (_, args) = adapter.build_spawn_args(&cmd).expect("WSL gate args");
        let ext_pos = args
            .iter()
            .position(|arg| arg == "-e")
            .expect("permission gate extension arg");
        let extension = &args[ext_pos + 1];
        assert!(extension.starts_with("/mnt/"));
        assert!(extension.ends_with("arcpi-permission-gate.mjs"));

        let env = adapter.spawn_env();
        let mode_path = env
            .iter()
            .find(|(key, _)| key == "ARCPI_PI_PERMISSION_FILE")
            .map(|(_, value)| value.clone())
            .expect("WSL permission mode file env");
        assert!(mode_path.starts_with("/mnt/"));
        assert!(mode_path.ends_with(".txt"));
        let wsl_env = env
            .iter()
            .find(|(key, _)| key == "WSLENV")
            .map(|(_, value)| value.clone())
            .expect("WSLENV forwarding");
        assert!(wsl_env
            .split(':')
            .any(|part| part.split('/').next() == Some("ARCPI_PI_PERMISSION_FILE")));

        adapter
            .encode_command(&AgentCommand::SetPermissionMode {
                session_id: SessionId::from_raw("s"),
                mode: PermissionMode::ReadOnly,
            })
            .expect("switch pi permission mode in WSL");
        let windows_mode_file = adapter
            .permission_mode_file
            .borrow()
            .clone()
            .expect("local mode file");
        assert_eq!(
            std::fs::read_to_string(&windows_mode_file).unwrap_or_default(),
            "plan"
        );
    }

    #[test]
    fn pi_gate_mode_file_is_removed_when_adapter_drops() {
        let mode_file = {
            let adapter = PiAdapter::new();
            let cmd = start_cmd();
            adapter.build_spawn_args(&cmd).expect("args");
            adapter
                .spawn_env()
                .into_iter()
                .find(|(key, _)| key == "ARCPI_PI_PERMISSION_FILE")
                .map(|(_, value)| value)
                .expect("local permission mode file env")
        };
        assert!(!std::path::Path::new(&mode_file).exists());
    }

    #[test]
    fn pi_gate_install_failure_returns_adapter_error() {
        let base =
            std::env::temp_dir().join(format!("arcpi-pi-gate-failure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::write(&base, b"not a directory").expect("create blocker file");
        let err = install_pi_permission_gate(&base, "s1", PermissionMode::Manual)
            .expect_err("gate install must fail closed");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
        let _ = std::fs::remove_file(&base);
    }

    #[test]
    fn pi_gate_installs_exact_tool_whitelist() {
        let dir =
            std::env::temp_dir().join(format!("arcpi-pi-gate-whitelist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mode_file, extension) =
            install_pi_permission_gate(&dir, "sess-1", PermissionMode::ReadOnly)
                .expect("install gate");
        assert_eq!(std::fs::read_to_string(&mode_file).expect("mode"), "plan");
        let script = std::fs::read_to_string(&extension).expect("script");
        assert!(script.contains("EDIT_TOOLS.has(lower)"));
        assert!(script.contains("READ_TOOLS.has(lower)"));
        assert!(!script.contains(".includes('search')"));
        assert!(!script.contains(".includes('write')"));
        assert!(!script.contains(".includes('read')"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pi_handshake_complete_after_get_state_response() {
        let mut adapter = PiAdapter::new();
        let frames = adapter.encode_command(&start_cmd()).expect("handshake");
        assert!(!adapter.handshake_complete());
        let state_req: Value = serde_json::from_str(&frames[0]).expect("state req");
        let state_id = state_req["id"].as_str().expect("state id");
        let _ = adapter.parse_line(&format!(
            r#"{{"id":"{state_id}","type":"response","command":"get_state","success":true,"data":{{"sessionId":"pi-hand"}}}}"#
        ));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn pi_get_state_error_reports_startup_failure() {
        let mut adapter = PiAdapter::new();
        let frames = adapter.encode_command(&start_cmd()).expect("handshake");
        let state_req: Value = serde_json::from_str(&frames[0]).expect("state req");
        let state_id = state_req["id"].as_str().expect("state id");
        let events = adapter.parse_line(&format!(
            r#"{{"id":"{state_id}","type":"response","command":"get_state","success":false,"error":"state unavailable"}}"#
        ));
        assert!(matches!(
            events.as_slice(),
            [AgentEvent::ProcessExited { stderr_summary: Some(reason), .. }]
                if reason.contains("启动 Pi 会话失败") && reason.contains("state unavailable")
        ));
        assert!(adapter.handshake_complete());
    }

    #[test]
    fn pi_parses_tool_events_and_errors() {
        let mut adapter = PiAdapter::new();
        let started = adapter.parse_line(
            r#"{"type":"tool_execution_start","toolCallId":"t1","toolName":"bash","args":{"command":"ls"}}"#,
        );
        assert!(matches!(
            &started[0],
            AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "t1" && name == "bash"
        ));
        let ended = adapter.parse_line(
            r#"{"type":"tool_execution_end","toolCallId":"t1","result":"ok","isError":false}"#,
        );
        assert!(matches!(
            &ended[0],
            AgentEvent::ToolCallFinished { call_id, output_text, is_error, .. }
                if call_id == "t1" && output_text == "ok" && !is_error
        ));
        let warning = adapter.parse_line(r#"{"type":"error","message":"boom"}"#);
        assert!(matches!(
            &warning[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason == "boom"
        ));
    }

    #[test]
    fn pi_start_session_sends_state_models_and_levels_requests() {
        let mut adapter = PiAdapter::new();
        let frames = adapter.encode_command(&start_cmd()).expect("handshake");
        assert_eq!(frames.len(), 4);
        let parsed: Vec<Value> = frames
            .iter()
            .map(|frame| serde_json::from_str(frame).expect("json"))
            .collect();
        assert_eq!(parsed[0]["type"], json!("get_state"));
        assert_eq!(parsed[1]["type"], json!("get_available_models"));
        assert_eq!(parsed[2]["type"], json!("get_available_thinking_levels"));
        assert_eq!(parsed[3]["type"], json!("get_commands"));
    }

    #[test]
    fn pi_handshake_responses_emit_session_config_and_started() {
        let mut adapter = PiAdapter::new();
        let frames = adapter.encode_command(&start_cmd()).expect("handshake");
        let ids: Vec<String> = frames
            .iter()
            .map(|frame| {
                serde_json::from_str::<Value>(frame).expect("json")["id"]
                    .as_str()
                    .expect("id")
                    .to_owned()
            })
            .collect();
        let events = adapter.parse_line(&format!(
            r#"{{"id":"{}","type":"response","command":"get_state","success":true,"data":{{"sessionId":"pi-session-1","model":{{"provider":"magpie","id":"deepseek","name":"DeepSeek","reasoning":true,"thinkingLevelMap":{{"low":"low","high":"high","max":"max","medium":null,"minimal":null,"off":null}}}},"thinkingLevel":"low"}}}}"#,
            ids[0]
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionStarted { external_session_id, model: Some(model) }
                if external_session_id == "pi-session-1" && model == "magpie/deepseek"
        ));
        assert!(matches!(
            &events[1],
            AgentEvent::SessionConfig { current_model: Some(model), .. } if model == "magpie/deepseek"
        ));

        let events = adapter.parse_line(&format!(
            r#"{{"id":"{}","type":"response","command":"get_available_models","success":true,"data":{{"models":[{{"provider":"magpie","id":"deepseek","name":"DeepSeek","reasoning":true,"thinkingLevelMap":{{"low":"low","high":"high","max":"max","medium":null,"minimal":null,"off":null}}}},{{"provider":"anthropic","id":"claude-fable-5","name":"Claude Fable 5","reasoning":true}}]}}}}"#,
            ids[1]
        ));
        match &events[0] {
            AgentEvent::SessionConfig {
                models,
                current_model,
                ..
            } => {
                assert_eq!(models.len(), 2);
                assert_eq!(models[0].value, "magpie/deepseek");
                assert_eq!(
                    models[0].supported_effort_levels,
                    vec!["low", "high", "max"]
                );
                assert_eq!(current_model.as_deref(), Some("magpie/deepseek"));
            }
            other => panic!("expected SessionConfig, got {other:?}"),
        }

        let events = adapter.parse_line(&format!(
            r#"{{"id":"{}","type":"response","command":"get_available_thinking_levels","success":true,"data":{{"levels":["low","high","max"]}}}}"#,
            ids[2]
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig { models, .. }
                if models.iter().any(|m| m.value == "magpie/deepseek" && m.supported_effort_levels == vec!["low", "high", "max"])
        ));

        let events = adapter.parse_line(&format!(
            r#"{{"id":"{}","type":"response","command":"get_commands","success":true,"data":{{"commands":[{{"name":"fix-tests","description":"Fix failing tests","source":"prompt"}},{{"name":"skill:review","description":"Review code","source":"skill"}}]}}}}"#,
            ids[3]
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::SessionConfig { commands, .. }
                if commands.len() == 2
                    && commands[0].name == "fix-tests"
                    && commands[0].source.as_deref() == Some("prompt")
                    && commands[1].name == "skill:review"
        ));
    }

    #[test]
    fn pi_set_model_and_thinking_level_are_tracked_and_error_surfaces() {
        let mut adapter = PiAdapter::new();
        let frames = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("openai/gpt-5".to_owned()),
            })
            .expect("set_model");
        let parsed: Value = serde_json::from_str(&frames[0]).expect("json");
        assert_eq!(parsed["type"], json!("set_model"));
        assert_eq!(parsed["provider"], json!("openai"));
        assert_eq!(parsed["modelId"], json!("gpt-5"));
        let id = parsed["id"].as_str().expect("id");
        let events = adapter.parse_line(&format!(
            r#"{{"id":"{id}","type":"response","command":"set_model","success":false,"error":"Model not found"}}"#
        ));
        assert!(matches!(
            &events[0],
            AgentEvent::ProtocolWarning { reason, .. } if reason.contains("Model not found")
        ));

        let err = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("pi-coder".to_owned()),
            })
            .expect_err("bare model must be rejected");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);

        let frames = adapter
            .encode_command(&AgentCommand::SetEffort {
                session_id: SessionId::from_raw("s1"),
                effort: Some("high".to_owned()),
            })
            .expect("set thinking level");
        let parsed: Value = serde_json::from_str(&frames[0]).expect("json");
        assert_eq!(parsed["type"], json!("set_thinking_level"));
        assert_eq!(parsed["level"], json!("high"));
    }

    #[test]
    fn pi_rpc_fixture_parses_prompt_update_and_settled() {
        let mut adapter = PiAdapter::new();
        let encoded = adapter
            .encode_command(&AgentCommand::SendUserMessage {
                session_id: SessionId::from_raw("s1"),
                client_msg_id: "c1".to_owned(),
                text: "refactor".to_owned(),
                streaming_behavior: Some(StreamingBehavior::Steer),
                attachments: Vec::new(),
            })
            .expect("encode prompt");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("steer"));
        assert_eq!(parsed["message"], json!("refactor"));

        let delta = adapter.parse_line(
            r#"{"type":"message_update","assistantMessageEvent":{"type":"text_delta","delta":"ok"}}"#,
        );
        assert!(matches!(&delta[0], AgentEvent::MessageDelta { text } if text == "ok"));
        let think = adapter.parse_line(
            r#"{"type":"message_update","assistantMessageEvent":{"type":"thinking_delta","delta":"hmm"}}"#,
        );
        assert!(matches!(&think[0], AgentEvent::ThinkingDelta { text } if text == "hmm"));

        assert!(adapter
            .parse_line(r#"{"type":"agent_end","messages":[]}"#)
            .is_empty());
        let settled = adapter.parse_line(r#"{"type":"agent_settled"}"#);
        assert!(settled.is_empty());
        let frames = adapter.take_pending_frames();
        let stats_req: Value = serde_json::from_str(&frames[0]).expect("stats request json");
        assert_eq!(stats_req["type"], json!("get_session_stats"));
        let stats_id = stats_req["id"].as_str().expect("stats id");
        let completed = adapter.parse_line(&format!(
            r#"{{"id":"{stats_id}","type":"response","command":"get_session_stats","success":true,"data":{{"tokens":{{"input":100,"output":20,"cacheRead":30,"cacheWrite":5}},"cost":0.25,"contextUsage":{{"tokens":120,"contextWindow":200000,"percent":1}}}}}}"#
        ));
        assert!(matches!(
            &completed[0],
            AgentEvent::TurnCompleted { usage: Some(usage) }
                if usage.input_tokens == Some(100)
                    && usage.output_tokens == Some(20)
                    && usage.cache_read_tokens == Some(30)
                    && usage.cache_creation_tokens == Some(5)
                    && usage.context_window == Some(200000)
                    && usage.total_cost_microusd == Some(250_000)
        ));
    }

    #[test]
    fn pi_message_end_error_reports_turn_failed_after_settled() {
        let mut adapter = PiAdapter::new();
        let _ = adapter.encode_command(&start_cmd()).expect("handshake");
        let _ = adapter.take_pending_frames();
        let evs = adapter.parse_line(
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"quota exceeded"}}"#,
        );
        assert!(evs.is_empty());
        let settled = adapter.parse_line(r#"{"type":"agent_settled"}"#);
        assert!(settled.is_empty());
        let frames = adapter.take_pending_frames();
        let stats_req: Value = serde_json::from_str(&frames[0]).expect("stats req");
        let stats_id = stats_req["id"].as_str().expect("stats id");
        let finished = adapter.parse_line(&format!(
            r#"{{"id":"{stats_id}","type":"response","command":"get_session_stats","success":true,"data":{{"tokens":{{"input":5,"output":2}},"cost":0.01,"contextUsage":{{"tokens":7,"contextWindow":1000,"percent":1}}}}}}"#
        ));
        assert!(matches!(
            finished.as_slice(),
            [AgentEvent::TurnFailed { reason }] if reason == "quota exceeded"
        ));
    }

    #[test]
    fn pi_aborted_settled_is_not_reported_as_turn_failed() {
        let mut adapter = PiAdapter::new();
        let _ = adapter.encode_command(&start_cmd()).expect("handshake");
        let _ = adapter.take_pending_frames();
        let _ = adapter.parse_line(
            r#"{"type":"message_end","message":{"role":"assistant","stopReason":"error","errorMessage":"aborted"}}"#,
        );
        let _ = adapter.parse_line(r#"{"type":"agent_settled","aborted":true}"#);
        let frames = adapter.take_pending_frames();
        let stats_req: Value = serde_json::from_str(&frames[0]).expect("stats req");
        let stats_id = stats_req["id"].as_str().expect("stats id");
        let finished = adapter.parse_line(&format!(
            r#"{{"id":"{stats_id}","type":"response","command":"get_session_stats","success":true,"data":{{"tokens":{{"input":1,"output":1}}}}}}"#
        ));
        assert!(matches!(
            finished.as_slice(),
            [AgentEvent::TurnCompleted { .. }]
        ));
    }

    #[test]
    fn pi_extension_input_and_editor_emit_text_questions() {
        let mut adapter = PiAdapter::new();
        let input = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-in","method":"input","title":"分支名？","message":"输入分支"}"#,
        );
        assert!(matches!(
            &input[0],
            AgentEvent::ApprovalRequested { external_request_id, details_json, .. }
                if external_request_id == "ui-in"
                    && details_json.contains("\"questions\"")
                    && details_json.contains("\"isOther\":true")
        ));
        let editor = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-ed","method":"editor","title":"提交说明"}"#,
        );
        assert!(matches!(
            &editor[0],
            AgentEvent::ApprovalRequested { details_json, .. }
                if details_json.contains("提交说明") && details_json.contains("\"options\":[]")
        ));
    }

    #[test]
    fn pi_extension_select_answers_with_chosen_option_value() {
        let mut adapter = PiAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-1","method":"select","title":"部署到哪？","options":["预发","生产"]}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, kind, summary, details_json, .. }
                if external_request_id == "ui-1"
                    && *kind == ApprovalKind::UserInput
                    && summary == "部署到哪？"
                    && details_json.contains("\"questions\"")
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-1".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: Some("生产".to_owned()),
            })
            .expect("encode select response");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("extension_ui_response"));
        assert_eq!(parsed["id"], json!("ui-1"));
        assert_eq!(parsed["value"], json!("生产"));
    }

    #[test]
    fn pi_extension_confirm_and_cancel_map_to_confirmed_or_cancelled() {
        let mut adapter = PiAdapter::new();
        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-2","method":"confirm","title":"清空会话？","message":"All messages will be lost."}"#,
        );
        assert!(matches!(
            &events[0],
            AgentEvent::ApprovalRequested { external_request_id, kind, .. }
                if external_request_id == "ui-2" && *kind == ApprovalKind::Permission
        ));
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-2".to_owned(),
                decision: ApprovalDecision::AllowOnce,
                feedback: None,
            })
            .expect("encode confirm allow");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["confirmed"], json!(true));

        let events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-3","method":"confirm","title":"继续？"}"#,
        );
        assert_eq!(events.len(), 1);
        let encoded = adapter
            .encode_command(&AgentCommand::RespondApproval {
                session_id: SessionId::from_raw("s1"),
                external_request_id: "ui-3".to_owned(),
                decision: ApprovalDecision::Deny,
                feedback: None,
            })
            .expect("encode confirm deny");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["confirmed"], json!(false));
    }

    #[test]
    fn pi_permission_gate_confirm_unwraps_tool_kind_and_input() {
        let mut adapter = PiAdapter::new();
        let write_events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-w","method":"confirm","title":"ArcPi 工具审批","message":"{\"toolCallId\":\"c1\",\"toolName\":\"write\",\"input\":{\"file_path\":\"hello.txt\",\"content\":\"hi\"}}"}"#,
        );
        assert!(matches!(
            write_events.as_slice(),
            [AgentEvent::ApprovalRequested {
                external_request_id,
                kind: ApprovalKind::FileChange,
                summary,
                details_json,
                ..
            }] if external_request_id == "ui-w"
                && summary == "请求调用工具 write"
                && details_json.contains("\"file_path\":\"hello.txt\"")
                && !details_json.contains("extension_ui_request")
        ));

        let bash_events = adapter.parse_line(
            r#"{"type":"extension_ui_request","id":"ui-b","method":"confirm","title":"ArcPi 工具审批","message":"{\"toolCallId\":\"c2\",\"toolName\":\"bash\",\"input\":{\"command\":\"ls -la\"}}"}"#,
        );
        assert!(matches!(
            bash_events.as_slice(),
            [AgentEvent::ApprovalRequested {
                external_request_id,
                kind: ApprovalKind::CommandExec,
                summary,
                details_json,
                ..
            }] if external_request_id == "ui-b"
                && summary == "请求调用工具 bash"
                && details_json == r#"{"command":"ls -la"}"#
        ));
    }

    #[test]
    fn pi_set_model_requires_provider_and_model_id() {
        let mut adapter = PiAdapter::new();
        let encoded = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("openai/gpt-5".to_owned()),
            })
            .expect("encode set_model");
        let parsed: Value = serde_json::from_str(&encoded[0]).expect("valid json");
        assert_eq!(parsed["type"], json!("set_model"));
        assert_eq!(parsed["provider"], json!("openai"));
        assert_eq!(parsed["modelId"], json!("gpt-5"));

        let err = adapter
            .encode_command(&AgentCommand::SetModel {
                session_id: SessionId::from_raw("s1"),
                model: Some("pi-coder".to_owned()),
            })
            .expect_err("bare model must be rejected");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }
}
