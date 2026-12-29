//! 远程宿主 RPC：把 `arcpi-contract`/`AppCore` 能力暴露给桌面与 Android 客户端。

use std::path::PathBuf;

use arcpi_contract::{
    AgentAttachment, AgentCommand, AgentKind, AppError, AppErrorCode, AppResult, ApprovalDecision,
    MessageId, PermissionMode, PinState, ProfileId, SessionId, SpaceId, StreamingBehavior,
};
use arcpi_core::models::SessionRecord;
use arcpi_core::AppCore;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::files::{list_space_files, read_space_file};
use crate::runtime::AgentRuntime;
use crate::store::{agent_default_profile, ClaudeLiveStore};

/// 一次宿主 RPC 执行上下文：桌面线程独占 `AppCore`、运行时与编排器。
pub struct HostContext<'a> {
    pub core: &'a mut AppCore,
    pub runtime: &'a mut dyn AgentRuntime,
    pub store: &'a mut ClaudeLiveStore,
}

#[derive(Debug, Default, Deserialize)]
struct LimitParams {
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SessionsListParams {
    #[serde(default)]
    space_id: Option<SpaceId>,
    #[serde(default)]
    archived: bool,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SessionIdParams {
    session_id: SessionId,
}

#[derive(Debug, Deserialize)]
struct SessionRenameParams {
    session_id: SessionId,
    title: String,
}

#[derive(Debug, Deserialize)]
struct SessionPinParams {
    session_id: SessionId,
    pin_state: PinState,
}

#[derive(Debug, Deserialize)]
struct SessionsCreateParams {
    cwd: String,
    #[serde(default)]
    kind: Option<AgentKind>,
    #[serde(default)]
    profile_id: Option<ProfileId>,
    #[serde(default)]
    project_name: Option<String>,
    #[serde(default)]
    title: Option<String>,
}

#[derive(Debug, Deserialize)]
struct MessagesParams {
    session_id: SessionId,
    #[serde(default)]
    before_seq: Option<i64>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SendMessageParams {
    session_id: SessionId,
    #[serde(default)]
    text: String,
    #[serde(default)]
    client_msg_id: Option<String>,
    #[serde(default)]
    attachments: Vec<AgentAttachment>,
    #[serde(default)]
    streaming_behavior: Option<StreamingBehavior>,
}

#[derive(Debug, Deserialize)]
struct PendingApprovalsParams {
    session_id: SessionId,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct ApprovalResolveParams {
    session_id: SessionId,
    external_request_id: String,
    decision: ApprovalDecision,
    #[serde(default)]
    feedback: Option<String>,
}

#[derive(Debug, Deserialize)]
struct FilesListParams {
    space_id: SpaceId,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct FilesReadParams {
    space_id: SpaceId,
    path: String,
    #[serde(default)]
    max_bytes: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct SetModelParams {
    session_id: SessionId,
    #[serde(default)]
    model: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SetPermissionModeParams {
    session_id: SessionId,
    mode: PermissionMode,
}

#[derive(Debug, Deserialize)]
struct SetEffortParams {
    session_id: SessionId,
    #[serde(default)]
    effort: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SetFastModeParams {
    session_id: SessionId,
    fast: bool,
}

#[derive(Debug, Deserialize)]
struct SetUltracodeParams {
    session_id: SessionId,
    enabled: bool,
}

/// 分发一条宿主 RPC 请求。
///
/// 方法清单与参数约定见 `docs/03-详细设计/05-远程协议与安卓端.md`。
pub fn dispatch_rpc(ctx: &mut HostContext<'_>, method: &str, params: Value) -> AppResult<Value> {
    match method {
        "spaces.list" => {
            let params: LimitParams = parse_params(params)?;
            let spaces = ctx.core.list_spaces(clamp_limit(params.limit, 100, 500))?;
            to_json(json!({ "spaces": spaces }))
        }
        "profiles.list" => {
            let params: LimitParams = parse_params(params)?;
            let profiles = ctx
                .core
                .list_profiles(clamp_limit(params.limit, 100, 500))?;
            to_json(json!({ "profiles": profiles }))
        }
        "sessions.list" => {
            let params: SessionsListParams = parse_params(params)?;
            let limit = clamp_limit(params.limit, 100, 500);
            let mut sessions = Vec::new();
            if let Some(space_id) = params.space_id.as_ref() {
                sessions = list_sessions_for_space(ctx.core, space_id, params.archived, limit)?;
            } else {
                for space in ctx.core.list_spaces(500)? {
                    sessions.extend(list_sessions_for_space(
                        ctx.core,
                        &space.id,
                        params.archived,
                        limit,
                    )?);
                }
                sessions.sort_by(|left, right| {
                    let left_pin = matches!(left.pin_state, PinState::Pinned);
                    let right_pin = matches!(right.pin_state, PinState::Pinned);
                    right_pin
                        .cmp(&left_pin)
                        .then_with(|| right.updated_at.cmp(&left.updated_at))
                });
                sessions.truncate(limit);
            }
            to_json(json!({ "sessions": sessions }))
        }
        "sessions.get" => {
            let params: SessionIdParams = parse_params(params)?;
            let session = require_session(ctx.core, &params.session_id)?;
            to_json(session)
        }
        "sessions.snapshot" => {
            let params: SessionIdParams = parse_params(params)?;
            let session = require_session(ctx.core, &params.session_id)?;
            let messages = ctx.core.list_messages_page(&params.session_id, None, 50)?;
            let tool_calls = ctx.core.list_tool_calls(&params.session_id, 200)?;
            let pending_approvals = ctx.core.list_pending_approvals(&params.session_id, 50)?;
            to_json(json!({
                "session": session,
                "messages": messages,
                "tool_calls": tool_calls,
                "pending_approvals": pending_approvals,
            }))
        }
        "sessions.create" => {
            let params: SessionsCreateParams = parse_params(params)?;
            let safe_cwd = validate_remote_session_cwd(ctx.core, &params.cwd)?;
            let kind = params.kind.unwrap_or(AgentKind::Claude);
            let project_name = params.project_name.unwrap_or_else(|| "ArcPi".to_owned());
            let title = params
                .title
                .map(|title| title.trim().to_owned())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| "新会话".to_owned());
            let session = ctx.store.create_agent_session_with_profile(
                ctx.core,
                kind,
                params.profile_id.as_ref(),
                &safe_cwd,
                &project_name,
                &title,
            )?;
            to_json(session)
        }
        "sessions.rename" => {
            let params: SessionRenameParams = parse_params(params)?;
            let title = params.title.trim();
            if title.is_empty() {
                return Err(AppError::new(AppErrorCode::InputEmpty, "会话标题不能为空"));
            }
            require_session(ctx.core, &params.session_id)?;
            ctx.core.rename_session(&params.session_id, title)?;
            to_json(require_session(ctx.core, &params.session_id)?)
        }
        "sessions.archive" => {
            let params: SessionIdParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            ctx.core.archive_session(&params.session_id)?;
            to_json(require_session(ctx.core, &params.session_id)?)
        }
        "sessions.restore" => {
            let params: SessionIdParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            ctx.core.restore_session(&params.session_id)?;
            to_json(require_session(ctx.core, &params.session_id)?)
        }
        "sessions.pin" => {
            let params: SessionPinParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            ctx.core
                .set_session_pin_state(&params.session_id, params.pin_state)?;
            to_json(require_session(ctx.core, &params.session_id)?)
        }
        "sessions.messages" => {
            let params: MessagesParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            let limit = clamp_limit(params.limit, 50, 200);
            let messages =
                ctx.core
                    .list_messages_page(&params.session_id, params.before_seq, limit)?;
            let next_before_seq = if messages.len() == limit {
                messages.first().map(|message| message.seq)
            } else {
                None
            };
            to_json(json!({
                "messages": messages,
                "next_before_seq": next_before_seq,
            }))
        }
        "sessions.tool_calls" => {
            let params: MessagesParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            let limit = clamp_limit(params.limit, 200, 2000);
            let tool_calls = ctx.core.list_tool_calls(&params.session_id, limit)?;
            to_json(json!({ "tool_calls": tool_calls }))
        }
        "sessions.send" => {
            let params: SendMessageParams = parse_params(params)?;
            send_user_message(ctx, params)
        }
        "sessions.interrupt" => {
            let params: SessionIdParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            let was_running = ctx.runtime.session_is_running(&params.session_id);
            let mut forwarded = false;
            let mut forward_error = None;
            if was_running {
                let cmd = AgentCommand::InterruptTurn {
                    session_id: params.session_id.clone(),
                };
                match ctx.runtime.send_command(&params.session_id, cmd) {
                    Ok(()) => forwarded = true,
                    Err(err) => forward_error = Some(err.message),
                }
            }
            ctx.store.interrupt(ctx.core, &params.session_id)?;
            to_json(json!({
                "interrupted": true,
                "was_running": was_running,
                "forwarded": forwarded,
                "forward_error": forward_error,
            }))
        }
        "sessions.stop" => {
            let params: SessionIdParams = parse_params(params)?;
            let session = require_session(ctx.core, &params.session_id)?;
            let was_running = ctx.runtime.session_is_running(&params.session_id);
            if was_running {
                let _ = ctx.runtime.send_command(
                    &params.session_id,
                    AgentCommand::InterruptTurn {
                        session_id: params.session_id.clone(),
                    },
                );
                ctx.runtime.stop_session(&params.session_id);
            }
            ctx.store.interrupt(ctx.core, &params.session_id)?;
            to_json(json!({
                "stopped": true,
                "was_running": was_running,
                "previous_status": session.status,
            }))
        }
        "sessions.set_model" => {
            let params: SetModelParams = parse_params(params)?;
            require_running(ctx, &params.session_id)?;
            let model = params
                .model
                .map(|model| model.trim().to_owned())
                .filter(|model| !model.is_empty());
            ctx.runtime.send_command(
                &params.session_id,
                AgentCommand::SetModel {
                    session_id: params.session_id.clone(),
                    model,
                },
            )?;
            to_json(json!({ "sent": true }))
        }
        "sessions.set_permission_mode" => {
            let params: SetPermissionModeParams = parse_params(params)?;
            if params.mode == PermissionMode::FullAccess {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "远程端不允许切换到完全访问模式",
                ));
            }
            require_running(ctx, &params.session_id)?;
            ctx.runtime.send_command(
                &params.session_id,
                AgentCommand::SetPermissionMode {
                    session_id: params.session_id.clone(),
                    mode: params.mode,
                },
            )?;
            to_json(json!({ "sent": true }))
        }
        "sessions.set_effort" => {
            let params: SetEffortParams = parse_params(params)?;
            require_running(ctx, &params.session_id)?;
            let effort = params
                .effort
                .map(|effort| effort.trim().to_owned())
                .filter(|effort| !effort.is_empty());
            ctx.runtime.send_command(
                &params.session_id,
                AgentCommand::SetEffort {
                    session_id: params.session_id.clone(),
                    effort,
                },
            )?;
            to_json(json!({ "sent": true }))
        }
        "sessions.set_fast_mode" => {
            let params: SetFastModeParams = parse_params(params)?;
            require_running(ctx, &params.session_id)?;
            ctx.runtime.send_command(
                &params.session_id,
                AgentCommand::SetFastMode {
                    session_id: params.session_id.clone(),
                    fast: params.fast,
                },
            )?;
            to_json(json!({ "sent": true }))
        }
        "sessions.set_ultracode" => {
            let params: SetUltracodeParams = parse_params(params)?;
            require_running(ctx, &params.session_id)?;
            ctx.runtime.send_command(
                &params.session_id,
                AgentCommand::SetUltracode {
                    session_id: params.session_id.clone(),
                    enabled: params.enabled,
                },
            )?;
            to_json(json!({ "sent": true }))
        }
        "files.list" => {
            let params: FilesListParams = parse_params(params)?;
            let limit = clamp_limit(params.limit, 200, 500);
            let result =
                list_space_files(ctx.core, &params.space_id, params.path.as_deref(), limit)?;
            to_json(json!({
                "path": result.path,
                "entries": result.entries,
                "truncated": result.truncated,
            }))
        }
        "files.read" => {
            let params: FilesReadParams = parse_params(params)?;
            let max_bytes = clamp_limit(params.max_bytes, 64 * 1024, 256 * 1024);
            let result = read_space_file(ctx.core, &params.space_id, &params.path, max_bytes)?;
            to_json(json!({
                "path": result.path,
                "content": result.content,
                "size_bytes": result.size_bytes,
            }))
        }
        "extensions.mcp.list" => {
            let ext_root = arcpi_core::default_extensions_root();
            let home_dir = arcpi_core::default_home_dir();
            list_extensions_mcp_redacted(&ext_root, &home_dir)
        }
        "extensions.skills.list" => {
            let ext_root = arcpi_core::default_extensions_root();
            let home_dir = arcpi_core::default_home_dir();
            list_extensions_skills(&ext_root, &home_dir)
        }
        "approvals.pending" => {
            let params: PendingApprovalsParams = parse_params(params)?;
            require_session(ctx.core, &params.session_id)?;
            let limit = clamp_limit(params.limit, 50, 200);
            let approvals = ctx.core.list_pending_approvals(&params.session_id, limit)?;
            to_json(json!({ "approvals": approvals }))
        }
        "approvals.resolve" => {
            let params: ApprovalResolveParams = parse_params(params)?;
            if params.decision == ApprovalDecision::Cancelled {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "远程端不能写入取消决议",
                ));
            }
            require_session(ctx.core, &params.session_id)?;
            let changed = ctx.store.resolve_approval_with_feedback(
                ctx.core,
                &params.session_id,
                &params.external_request_id,
                params.decision,
                params.feedback.as_deref(),
            )?;
            let mut forwarded = false;
            let mut forward_error = None;
            if changed {
                let cmd = AgentCommand::RespondApproval {
                    session_id: params.session_id.clone(),
                    external_request_id: params.external_request_id.clone(),
                    decision: params.decision,
                    feedback: params.feedback.clone(),
                };
                match ctx.runtime.send_command(&params.session_id, cmd) {
                    Ok(()) => forwarded = true,
                    Err(err) => forward_error = Some(err.message),
                }
            }
            to_json(json!({
                "changed": changed,
                "forwarded": forwarded,
                "forward_error": forward_error,
            }))
        }
        other => Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("未知的宿主方法：{other}"),
        )),
    }
}

fn send_user_message(ctx: &mut HostContext<'_>, params: SendMessageParams) -> AppResult<Value> {
    let client_msg_id = params
        .client_msg_id
        .map(|id| id.trim().to_owned())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| MessageId::new_v7().to_string());
    ctx.store
        .prepare_turn(ctx.core, &params.session_id, &client_msg_id, &params.text)?;
    if let Err(err) = ensure_session_process(ctx, &params.session_id) {
        let message = format!("启动会话失败：{}", err.message);
        let _ = ctx
            .store
            .fail_session(ctx.core, &params.session_id, &message);
        return Err(AppError::new(err.code, message));
    }
    let cmd = AgentCommand::SendUserMessage {
        session_id: params.session_id.clone(),
        client_msg_id: client_msg_id.clone(),
        text: params.text,
        streaming_behavior: params.streaming_behavior,
        attachments: params.attachments,
    };
    if let Err(err) = ctx.runtime.send_command(&params.session_id, cmd) {
        let message = format!("发送消息失败：{}", err.message);
        ctx.runtime.stop_session(&params.session_id);
        let _ = ctx
            .store
            .fail_session(ctx.core, &params.session_id, &message);
        return Err(AppError::new(err.code, message));
    }
    to_json(json!({
        "session_id": params.session_id,
        "client_msg_id": client_msg_id,
    }))
}

fn ensure_session_process(ctx: &mut HostContext<'_>, session_id: &SessionId) -> AppResult<()> {
    if ctx.runtime.session_is_running(session_id) {
        return Ok(());
    }
    let session = require_session(ctx.core, session_id)?;
    let profile = ctx.core.get_profile(&session.profile_id)?;
    let executable = profile
        .as_ref()
        .map(|profile| profile.executable.trim().to_owned())
        .filter(|executable| !executable.is_empty())
        .unwrap_or_else(|| agent_default_profile(session.agent_kind).1.to_owned());
    let model = profile
        .as_ref()
        .and_then(|profile| profile.default_model.clone())
        .filter(|model| !model.trim().is_empty());
    let permission_mode = profile
        .as_ref()
        .map(|profile| profile.permission_mode)
        .unwrap_or(PermissionMode::Manual);
    let extra_args = profile
        .as_ref()
        .map(|profile| profile.extra_args.clone())
        .unwrap_or_default();
    let start_cmd = AgentCommand::StartSession {
        session_id: session.id.clone(),
        cwd: PathBuf::from(&session.cwd),
        executable,
        model,
        permission_mode,
        extra_args,
        resume_external_id: session.external_session_id,
        effort: None,
        fast_mode: None,
        ultracode: None,
        fork_session: false,
        prompt_suggestions: false,
    };
    ctx.runtime.ensure_started(session.agent_kind, &start_cmd)
}

fn require_running(ctx: &mut HostContext<'_>, session_id: &SessionId) -> AppResult<()> {
    require_session(ctx.core, session_id)?;
    if !ctx.runtime.session_is_running(session_id) {
        return Err(AppError::new(
            AppErrorCode::SessionStatusInvalid,
            "会话未运行，无法切换运行参数",
        ));
    }
    Ok(())
}

fn require_session(core: &AppCore, session_id: &SessionId) -> AppResult<SessionRecord> {
    core.get_session(session_id)?.ok_or_else(|| {
        AppError::new(
            AppErrorCode::SessionStatusInvalid,
            format!("会话不存在：{session_id}"),
        )
    })
}

fn list_sessions_for_space(
    core: &AppCore,
    space_id: &SpaceId,
    archived: bool,
    limit: usize,
) -> AppResult<Vec<SessionRecord>> {
    if archived {
        core.list_archived_sessions(space_id, limit)
    } else {
        core.list_active_sessions(space_id, limit)
    }
}

fn parse_params<T: DeserializeOwned>(params: Value) -> AppResult<T> {
    let params = if params.is_null() {
        Value::Object(serde_json::Map::new())
    } else {
        params
    };
    serde_json::from_value(params).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("参数解析失败：{err}"),
        )
    })
}

fn to_json<T: Serialize>(value: T) -> AppResult<Value> {
    serde_json::to_value(value).map_err(|err| {
        AppError::new(
            AppErrorCode::AdapterProtocolError,
            format!("序列化响应失败：{err}"),
        )
    })
}

fn clamp_limit(limit: Option<usize>, default: usize, max: usize) -> usize {
    limit.unwrap_or(default).clamp(1, max)
}

fn normalize_path_key(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_ascii_lowercase()
}

/// 校验远程 `sessions.create` 传入的 `cwd` 必须位于已注册的 Space 根目录内，防止绕过文件沙箱。
fn validate_remote_session_cwd(core: &AppCore, raw_cwd: &str) -> AppResult<String> {
    let trimmed = raw_cwd.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err(AppError::new(
            AppErrorCode::SpaceDirNotFound,
            "远程会话目录为空或包含非法字符",
        ));
    }
    if std::path::Path::new(trimmed)
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err(AppError::new(
            AppErrorCode::SpaceDirNotFound,
            "远程会话目录禁止包含上级路径跳转",
        ));
    }
    let spaces = core.list_spaces(500)?;
    if let Ok(canon_cwd) = std::fs::canonicalize(trimmed) {
        for space in &spaces {
            if let Ok(canon_root) = std::fs::canonicalize(&space.root_dir) {
                if canon_cwd.starts_with(&canon_root) {
                    return Ok(arcpi_contract::strip_windows_extended_prefix(
                        &canon_cwd.to_string_lossy(),
                    ));
                }
            }
        }
        return Err(AppError::new(
            AppErrorCode::SpaceDirNotFound,
            "远程创建会话的目录必须位于已注册项目空间内",
        ));
    }
    // 兼容无磁盘目录的单元测试/WSL 虚拟路径：仅允许与已注册 Space 根目录精确匹配。
    let needle = normalize_path_key(trimmed);
    for space in &spaces {
        if normalize_path_key(&space.root_dir) == needle {
            return Ok(space.root_dir.clone());
        }
    }
    Err(AppError::new(
        AppErrorCode::SpaceDirNotFound,
        "远程创建会话的目录必须位于已注册项目空间内",
    ))
}

/// 远程只读返回托管 MCP 列表与同步状态（强制脱敏 env/headers/URL 凭据，满足 P9）。
pub fn list_extensions_mcp_redacted(
    ext_root: &std::path::Path,
    home_dir: &std::path::Path,
) -> AppResult<Value> {
    let ov = arcpi_core::load_mcp_overview(ext_root, home_dir, None)?;
    let servers: Vec<arcpi_contract::ManagedMcpServer> =
        ov.servers.iter().map(|s| s.redacted()).collect();
    to_json(json!({
        "servers": servers,
        "sync_statuses": ov.sync_statuses,
    }))
}

/// 远程只读返回托管 Skills 列表与同步状态。
pub fn list_extensions_skills(
    ext_root: &std::path::Path,
    home_dir: &std::path::Path,
) -> AppResult<Value> {
    let ov = arcpi_core::load_skill_overview(ext_root, home_dir, None)?;
    to_json(json!({
        "skills": ov.skills,
        "sync_statuses": ov.sync_statuses,
    }))
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::time::Instant;

    use arcpi_contract::{
        AgentEvent, AgentEventEnvelope, ApprovalKind, ApprovalOption, SessionStatus,
    };

    use super::*;

    #[derive(Default)]
    struct FakeRuntime {
        started: Vec<(SessionId, AgentKind, AgentCommand)>,
        commands: Vec<(SessionId, AgentCommand)>,
        events: Vec<AgentEventEnvelope>,
        running: HashSet<SessionId>,
        fail_send: bool,
    }

    impl AgentRuntime for FakeRuntime {
        fn ensure_started(&mut self, kind: AgentKind, start_cmd: &AgentCommand) -> AppResult<()> {
            if let AgentCommand::StartSession { session_id, .. } = start_cmd {
                self.running.insert(session_id.clone());
                self.started
                    .push((session_id.clone(), kind, start_cmd.clone()));
            }
            Ok(())
        }

        fn send_command(&mut self, session_id: &SessionId, cmd: AgentCommand) -> AppResult<()> {
            if self.fail_send {
                return Err(AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "模拟发送失败",
                ));
            }
            self.commands.push((session_id.clone(), cmd));
            Ok(())
        }

        fn drain_events(&mut self) -> Vec<AgentEventEnvelope> {
            std::mem::take(&mut self.events)
        }

        fn stop_session(&mut self, session_id: &SessionId) {
            self.running.remove(session_id);
        }

        fn session_is_running(&mut self, session_id: &SessionId) -> bool {
            self.running.contains(session_id)
        }
    }

    const CWD: &str = env!("CARGO_MANIFEST_DIR");

    fn setup() -> (AppCore, ClaudeLiveStore, FakeRuntime, SessionRecord) {
        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::new();
        let session = store
            .create_claude_session(&mut core, CWD, "arcpi-host-test", "测试会话")
            .expect("create session");
        (core, store, FakeRuntime::default(), session)
    }

    fn call(
        core: &mut AppCore,
        store: &mut ClaudeLiveStore,
        runtime: &mut FakeRuntime,
        method: &str,
        params: Value,
    ) -> AppResult<Value> {
        let mut ctx = HostContext {
            core,
            runtime,
            store,
        };
        dispatch_rpc(&mut ctx, method, params)
    }

    #[test]
    fn ac_rpc_spaces_profiles_sessions_list_and_create() {
        let (mut core, mut store, mut runtime, session) = setup();
        let spaces = call(
            &mut core,
            &mut store,
            &mut runtime,
            "spaces.list",
            Value::Null,
        )
        .expect("spaces.list");
        assert_eq!(spaces["spaces"].as_array().expect("spaces array").len(), 1);
        let profiles = call(
            &mut core,
            &mut store,
            &mut runtime,
            "profiles.list",
            Value::Null,
        )
        .expect("profiles.list");
        assert_eq!(
            profiles["profiles"]
                .as_array()
                .expect("profiles array")
                .len(),
            1
        );

        let listed = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.list",
            json!({ "space_id": session.space_id.as_str() }),
        )
        .expect("sessions.list");
        let sessions = listed["sessions"].as_array().expect("sessions array");
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0]["id"], session.id.as_str());
        assert_eq!(sessions[0]["title"], "测试会话");

        let created = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": CWD, "kind": "codex", "project_name": "arcpi-host-test", "title": "Codex 远程会话" }),
        )
        .expect("sessions.create");
        let created_id = created["id"].as_str().expect("created id");
        let created_id = SessionId::from_raw(created_id);
        assert_eq!(created["agent_kind"], "codex");
        let reloaded = core
            .get_session(&created_id)
            .expect("get created")
            .expect("created exists");
        assert_eq!(reloaded.title, "Codex 远程会话");
        assert_eq!(reloaded.agent_kind, AgentKind::Codex);

        let renamed = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.rename",
            json!({ "session_id": created_id.as_str(), "title": "重命名会话" }),
        )
        .expect("rename");
        assert_eq!(renamed["title"], "重命名会话");
        let archived = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.archive",
            json!({ "session_id": created_id.as_str() }),
        )
        .expect("archive");
        assert!(archived["archived_at"].as_i64().is_some());
        let archived_list = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.list",
            json!({ "space_id": session.space_id.as_str(), "archived": true }),
        )
        .expect("archived list");
        assert_eq!(
            archived_list["sessions"]
                .as_array()
                .expect("archived sessions")
                .len(),
            1
        );
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.restore",
            json!({ "session_id": created_id.as_str() }),
        )
        .expect("restore");
        assert!(core
            .get_session(&created_id)
            .expect("get restored")
            .expect("restored exists")
            .archived_at
            .is_none());
        let pinned = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.pin",
            json!({ "session_id": created_id.as_str(), "pin_state": "pinned" }),
        )
        .expect("pin");
        assert_eq!(pinned["pin_state"], "pinned");
    }

    #[test]
    fn ac_rpc_sessions_send_starts_runtime_once_and_persists_user_message() {
        let (mut core, mut store, mut runtime, session) = setup();
        let sent = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "你好，远程", "attachments": [] }),
        )
        .expect("send");
        let client_msg_id = sent["client_msg_id"].as_str().expect("client_msg_id");
        assert!(!client_msg_id.is_empty());
        assert_eq!(runtime.started.len(), 1);
        let (_, kind, start_cmd) = &runtime.started[0];
        assert_eq!(*kind, AgentKind::Claude);
        match start_cmd {
            AgentCommand::StartSession {
                session_id,
                cwd,
                executable,
                permission_mode,
                resume_external_id,
                ..
            } => {
                assert_eq!(session_id, &session.id);
                assert_eq!(cwd, &PathBuf::from(CWD));
                assert_eq!(executable, "claude");
                assert_eq!(*permission_mode, PermissionMode::Manual);
                assert!(resume_external_id.is_none());
            }
            other => panic!("期望 StartSession，收到 {other:?}"),
        }
        assert_eq!(runtime.commands.len(), 1);
        match &runtime.commands[0].1 {
            AgentCommand::SendUserMessage {
                session_id,
                client_msg_id: sent_id,
                text,
                attachments,
                ..
            } => {
                assert_eq!(session_id, &session.id);
                assert_eq!(sent_id, client_msg_id);
                assert_eq!(text, "你好，远程");
                assert!(attachments.is_empty());
            }
            other => panic!("期望 SendUserMessage，收到 {other:?}"),
        }
        let messages = core
            .list_messages_page(&session.id, None, 10)
            .expect("messages");
        assert_eq!(messages.len(), 1);
        assert_eq!(messages[0].role, "user");
        assert_eq!(messages[0].content, "你好，远程");
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Running
        );

        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "第二轮" }),
        )
        .expect("second send");
        assert_eq!(runtime.started.len(), 1, "运行中不应重复启动进程");
        assert_eq!(runtime.commands.len(), 2);
        assert_eq!(
            core.list_messages_page(&session.id, None, 10)
                .expect("messages")
                .len(),
            2
        );
    }

    #[test]
    fn ac_rpc_send_failure_marks_session_error_and_stops_runtime() {
        let (mut core, mut store, mut runtime, session) = setup();
        runtime.fail_send = true;
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "会失败" }),
        )
        .expect_err("send must fail");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
        assert!(!runtime.running.contains(&session.id));
        let reloaded = core.get_session(&session.id).expect("get").expect("exists");
        assert_eq!(reloaded.status, SessionStatus::Error);
        assert!(reloaded
            .last_error
            .as_deref()
            .is_some_and(|message| message.contains("发送消息失败")));
    }

    #[test]
    fn ac_rpc_approval_resolve_is_atomic_and_forwards_once() {
        let (mut core, mut store, mut runtime, session) = setup();
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "需要审批" }),
        )
        .expect("send");
        store
            .on_agent_event(
                &mut core,
                &session.id,
                &AgentEvent::ApprovalRequested {
                    external_request_id: "req-remote-1".to_owned(),
                    kind: ApprovalKind::CommandExec,
                    summary: "执行命令".to_owned(),
                    details_json: r#"{"command":"dir"}"#.to_owned(),
                    options: vec![
                        ApprovalOption {
                            decision: ApprovalDecision::AllowOnce,
                            label: "允许一次".to_owned(),
                        },
                        ApprovalOption {
                            decision: ApprovalDecision::Deny,
                            label: "拒绝".to_owned(),
                        },
                    ],
                },
                Instant::now(),
            )
            .expect("approval event");
        let pending = call(
            &mut core,
            &mut store,
            &mut runtime,
            "approvals.pending",
            json!({ "session_id": session.id.as_str() }),
        )
        .expect("approvals.pending");
        assert_eq!(
            pending["approvals"]
                .as_array()
                .expect("pending approvals")
                .len(),
            1
        );
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::WaitingApproval
        );

        let snapshot = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.snapshot",
            json!({ "session_id": session.id.as_str() }),
        )
        .expect("snapshot");
        assert_eq!(snapshot["session"]["id"], session.id.as_str());
        assert_eq!(snapshot["messages"].as_array().expect("messages").len(), 1);
        assert_eq!(
            snapshot["pending_approvals"]
                .as_array()
                .expect("pending")
                .len(),
            1
        );

        let commands_before = runtime.commands.len();
        let resolved = call(
            &mut core,
            &mut store,
            &mut runtime,
            "approvals.resolve",
            json!({
                "session_id": session.id.as_str(),
                "external_request_id": "req-remote-1",
                "decision": "allow_once",
                "feedback": "ok"
            }),
        )
        .expect("resolve approval");
        assert_eq!(resolved["changed"], true);
        assert_eq!(resolved["forwarded"], true);
        assert_eq!(runtime.commands.len(), commands_before + 1);
        match &runtime.commands.last().expect("command").1 {
            AgentCommand::RespondApproval {
                decision,
                feedback,
                external_request_id,
                ..
            } => {
                assert_eq!(*decision, ApprovalDecision::AllowOnce);
                assert_eq!(feedback.as_deref(), Some("ok"));
                assert_eq!(external_request_id, "req-remote-1");
            }
            other => panic!("期望 RespondApproval，收到 {other:?}"),
        }

        let again = call(
            &mut core,
            &mut store,
            &mut runtime,
            "approvals.resolve",
            json!({
                "session_id": session.id.as_str(),
                "external_request_id": "req-remote-1",
                "decision": "deny"
            }),
        )
        .expect("second resolve");
        assert_eq!(again["changed"], false);
        assert_eq!(again["forwarded"], false);
        assert_eq!(runtime.commands.len(), commands_before + 1);
        let approval = core
            .get_approval_by_external_id(&session.id, "req-remote-1")
            .expect("approval")
            .expect("exists");
        assert_eq!(approval.decision, Some(ApprovalDecision::AllowOnce));
        assert_eq!(approval.feedback.as_deref(), Some("ok"));
        assert!(core
            .list_pending_approvals(&session.id, 10)
            .expect("pending")
            .is_empty());
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Running
        );
    }

    #[test]
    fn ac_rpc_setters_require_running_session_and_block_remote_full_access() {
        let (mut core, mut store, mut runtime, session) = setup();
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_model",
            json!({ "session_id": session.id.as_str(), "model": "sonnet" }),
        )
        .expect_err("not running");
        assert_eq!(err.code, AppErrorCode::SessionStatusInvalid);

        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "启动" }),
        )
        .expect("send");
        let commands_before = runtime.commands.len();

        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_permission_mode",
            json!({ "session_id": session.id.as_str(), "mode": "full_access" }),
        )
        .expect_err("full access must be rejected");
        assert!(err.message.contains("完全访问"));
        assert_eq!(runtime.commands.len(), commands_before);

        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_permission_mode",
            json!({ "session_id": session.id.as_str(), "mode": "manual" }),
        )
        .expect("manual mode");
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_model",
            json!({ "session_id": session.id.as_str(), "model": "  sonnet  " }),
        )
        .expect("set model");
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_effort",
            json!({ "session_id": session.id.as_str(), "effort": "high" }),
        )
        .expect("set effort");
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_fast_mode",
            json!({ "session_id": session.id.as_str(), "fast": true }),
        )
        .expect("set fast");
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.set_ultracode",
            json!({ "session_id": session.id.as_str(), "enabled": true }),
        )
        .expect("set ultracode");
        assert_eq!(runtime.commands.len(), commands_before + 5);
        assert!(matches!(
            &runtime.commands[commands_before].1,
            AgentCommand::SetPermissionMode {
                mode: PermissionMode::Manual,
                ..
            }
        ));
        assert!(matches!(
            &runtime.commands[commands_before + 1].1,
            AgentCommand::SetModel { model: Some(model), .. } if model == "sonnet"
        ));
        assert!(matches!(
            &runtime.commands[commands_before + 2].1,
            AgentCommand::SetEffort { effort: Some(effort), .. } if effort == "high"
        ));
        assert!(matches!(
            &runtime.commands[commands_before + 3].1,
            AgentCommand::SetFastMode { fast: true, .. }
        ));
        assert!(matches!(
            &runtime.commands[commands_before + 4].1,
            AgentCommand::SetUltracode { enabled: true, .. }
        ));
    }

    #[test]
    fn ac_rpc_interrupt_and_stop_update_state_and_forward_to_runtime() {
        let (mut core, mut store, mut runtime, session) = setup();
        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "开始" }),
        )
        .expect("send");
        let interrupted = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.interrupt",
            json!({ "session_id": session.id.as_str() }),
        )
        .expect("interrupt");
        assert_eq!(interrupted["was_running"], true);
        assert_eq!(interrupted["forwarded"], true);
        assert!(matches!(
            runtime.commands.last().expect("command").1,
            AgentCommand::InterruptTurn { .. }
        ));
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Idle
        );

        call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.send",
            json!({ "session_id": session.id.as_str(), "text": "再次开始" }),
        )
        .expect("send again");
        assert!(runtime.session_is_running(&session.id));
        let stopped = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.stop",
            json!({ "session_id": session.id.as_str() }),
        )
        .expect("stop");
        assert_eq!(stopped["stopped"], true);
        assert_eq!(stopped["was_running"], true);
        assert!(!runtime.session_is_running(&session.id));
        assert_eq!(
            core.get_session(&session.id)
                .expect("get")
                .expect("exists")
                .status,
            SessionStatus::Idle
        );
    }

    #[test]
    fn ac_rpc_rejects_unknown_method_and_invalid_params() {
        let (mut core, mut store, mut runtime, _session) = setup();
        let err = call(&mut core, &mut store, &mut runtime, "no.such", Value::Null)
            .expect_err("unknown method");
        assert!(err.message.contains("未知"));
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.get",
            json!({}),
        )
        .expect_err("missing session_id");
        assert!(err.message.contains("参数解析失败"));
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.tool_calls",
            json!({ "session_id": "missing" }),
        )
        .expect_err("unknown session");
        assert_eq!(err.code, AppErrorCode::SessionStatusInvalid);
    }

    #[test]
    fn ac_rpc_sessions_create_rejects_unregistered_cwd() {
        let base = std::env::temp_dir().join(format!("arcpi-rpc-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let allowed_root = base.join("space");
        let allowed_sub = allowed_root.join("sub");
        let outside = base.join("outside");
        std::fs::create_dir_all(&allowed_sub).expect("create allowed sub");
        std::fs::create_dir_all(&outside).expect("create outside");

        let mut core = AppCore::open_in_memory().expect("open core");
        let mut store = ClaudeLiveStore::default();
        let mut runtime = FakeRuntime::default();
        let profile = core
            .create_profile(
                AgentKind::Claude,
                "Claude",
                "claude",
                None,
                PermissionMode::Manual,
                Vec::new(),
            )
            .expect("create profile");
        core.create_space(
            "SandboxSpace",
            &allowed_root.to_string_lossy(),
            "#638C7D",
            Some(&profile.id),
        )
        .expect("create space");

        // 越界目录被拒绝
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": outside.to_string_lossy() }),
        )
        .expect_err("outside cwd must fail");
        assert_eq!(err.code, AppErrorCode::SpaceDirNotFound);

        // 含 .. 的目录穿越被拒绝
        let traversal = allowed_root.join("..").join("outside");
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": traversal.to_string_lossy() }),
        )
        .expect_err("traversal cwd must fail");
        assert_eq!(err.code, AppErrorCode::SpaceDirNotFound);

        // 未注册的虚拟路径也被拒绝
        let err = call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": r"C:\Windows\System32" }),
        )
        .expect_err("system cwd must fail");
        assert_eq!(err.code, AppErrorCode::SpaceDirNotFound);

        // 已注册 Space 根目录与子目录允许创建
        assert!(call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": allowed_root.to_string_lossy(), "title": "Root" }),
        )
        .is_ok());
        assert!(call(
            &mut core,
            &mut store,
            &mut runtime,
            "sessions.create",
            json!({ "cwd": allowed_sub.to_string_lossy(), "title": "Sub" }),
        )
        .is_ok());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ac_ext_10_remote_extensions_rpc_redacts_secrets() {
        let base = std::env::temp_dir().join(format!("arcpi-host-ext-test-{}", std::process::id()));
        let ext = base.join("ext");
        let home = base.join("home");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&ext).expect("mkdir ext");
        std::fs::create_dir_all(&home).expect("mkdir home");

        arcpi_core::upsert_managed_mcp(
            &ext,
            arcpi_contract::ManagedMcpServer {
                id: String::new(),
                name: "secret-srv".to_owned(),
                enabled: true,
                transport: arcpi_contract::McpTransport::Http {
                    url: "https://user:pass@mcp.example.com/v1?token=raw-url-token".to_owned(),
                    headers: std::collections::BTreeMap::from([
                        (
                            "Authorization".to_owned(),
                            "Bearer raw-secret-token".to_owned(),
                        ),
                        ("X-Ref".to_owned(), "${KEEP_REF}".to_owned()),
                    ]),
                },
                scope: arcpi_contract::McpTargetScope::All,
                source_label: Some("测试".to_owned()),
                updated_at_ms: 0,
            },
        )
        .expect("upsert secret mcp");
        arcpi_core::create_blank_skill(&ext, "demo-skill", "演示 Skill").expect("create skill");

        let mcp_json = list_extensions_mcp_redacted(&ext, &home).expect("mcp list");
        let dumped = mcp_json.to_string();
        assert!(dumped.contains("secret-srv"));
        assert!(!dumped.contains("raw-secret-token"));
        assert!(!dumped.contains("raw-url-token"));
        assert!(!dumped.contains("user:pass"));
        assert!(dumped.contains("${KEEP_REF}"));

        let skill_json = list_extensions_skills(&ext, &home).expect("skills list");
        assert!(skill_json.to_string().contains("demo-skill"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
