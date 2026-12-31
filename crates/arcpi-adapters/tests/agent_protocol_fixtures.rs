//! Codex / Pi 协议 JSONL fixture 回放与伪 CLI 进程级集成测试（specs/testing.md T4）。

use std::path::PathBuf;
use std::time::{Duration, Instant};

use arcpi_adapters::pi::PiAdapter;
use arcpi_adapters::{
    AcpAdapter, AgentAdapter, ClaudeAdapter, CodexAdapter, ProcessSession, ProtocolCodec,
};
use arcpi_contract::{
    AgentCommand, AgentEvent, AgentKind, AppResult, ApprovalKind, PermissionMode, SessionId,
};

fn start_cmd(session_id: &SessionId, executable: &str) -> AgentCommand {
    AgentCommand::StartSession {
        session_id: session_id.clone(),
        cwd: std::env::current_dir().expect("cwd"),
        executable: executable.to_owned(),
        model: None,
        permission_mode: PermissionMode::Manual,
        extra_args: Vec::new(),
        resume_external_id: None,
        fork_session: false,
        effort: None,
        fast_mode: None,
        ultracode: None,
        prompt_suggestions: false,
    }
}

fn fake_script() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("fake_cli.ps1")
}

fn powershell_args(mode: &str) -> (String, Vec<String>) {
    (
        "powershell".to_owned(),
        vec![
            "-NoProfile".to_owned(),
            "-ExecutionPolicy".to_owned(),
            "Bypass".to_owned(),
            "-File".to_owned(),
            fake_script().to_string_lossy().into_owned(),
            mode.to_owned(),
        ],
    )
}

struct FakeCodex {
    inner: CodexAdapter,
}

impl ProtocolCodec for FakeCodex {
    fn kind(&self) -> AgentKind {
        self.inner.kind()
    }

    fn build_spawn_args(&self, _cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        Ok(powershell_args("codex"))
    }

    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>> {
        self.inner.encode_command(cmd)
    }

    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        self.inner.parse_line(line)
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        self.inner.take_pending_frames()
    }

    fn handshake_complete(&self) -> bool {
        self.inner.handshake_complete()
    }
}

struct FakePi {
    inner: PiAdapter,
}

impl ProtocolCodec for FakePi {
    fn kind(&self) -> AgentKind {
        self.inner.kind()
    }

    fn build_spawn_args(&self, _cmd: &AgentCommand) -> AppResult<(String, Vec<String>)> {
        Ok(powershell_args("pi"))
    }

    fn encode_command(&mut self, cmd: &AgentCommand) -> AppResult<Vec<String>> {
        self.inner.encode_command(cmd)
    }

    fn parse_line(&mut self, line: &str) -> Vec<AgentEvent> {
        self.inner.parse_line(line)
    }

    fn take_pending_frames(&mut self) -> Vec<String> {
        self.inner.take_pending_frames()
    }

    fn handshake_complete(&self) -> bool {
        self.inner.handshake_complete()
    }
}

fn collect_until_settled(session: &mut ProcessSession) -> Vec<AgentEvent> {
    let deadline = Instant::now() + Duration::from_secs(12);
    let mut events = Vec::new();
    loop {
        events.extend(
            session
                .try_recv_events()
                .into_iter()
                .map(|envelope| envelope.event),
        );
        if events
            .iter()
            .any(|event| matches!(event, AgentEvent::TurnCompleted { .. }))
        {
            return events;
        }
        if Instant::now() >= deadline {
            panic!("fake CLI did not settle in time; events={events:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn codex_full_turn_fixture_replays_stream_tools_approval_and_diff() {
    let mut adapter = CodexAdapter::new();
    let fixture = include_str!("fixtures/codex_full_turn.jsonl");
    let mut events = Vec::new();
    for line in fixture.lines() {
        events.extend(adapter.parse_line(line));
    }
    assert!(matches!(
        &events[0],
        AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-fixture"
    ));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::ThinkingDelta { text } if text == "fixture thinking")));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::MessageDelta { text } if text == "fixture answer")));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallStarted { call_id, name, .. }
            if call_id == "call-fixture" && name == "Bash"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested {
            external_request_id,
            kind: ApprovalKind::CommandExec,
            ..
        } if external_request_id == "approval-fixture"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallFinished { call_id, output_text, is_error: false, .. }
            if call_id == "call-fixture" && output_text == "test result: ok"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallFinished {
            call_id,
            inline_diff: Some(diff),
            ..
        } if call_id == "edit-fixture" && diff == "+added line"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::TurnCompleted { .. })));
}

#[test]
fn pi_full_turn_fixture_replays_events_warning_and_ignores_unknown() {
    let mut adapter = PiAdapter::new();
    let fixture = include_str!("fixtures/pi_full_turn.jsonl");
    let mut events = Vec::new();
    for line in fixture.lines() {
        events.extend(adapter.parse_line(line));
    }
    assert!(matches!(
        &events[0],
        AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "pi-fixture"
    ));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallStarted { call_id, name, .. }
            if call_id == "pi-tool-fixture" && name == "bash"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested { external_request_id, .. }
            if external_request_id == "pi-approval-fixture"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ProtocolWarning { reason, .. } if reason == "fixture warning"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::TurnCompleted { .. })));
}

#[test]
fn fake_codex_cli_flushes_queued_prompt_after_late_thread_response() {
    let session_id = SessionId::from_raw("codex-fake-session");
    let cmd = start_cmd(&session_id, "codex");
    let codec = FakeCodex {
        inner: CodexAdapter::new(),
    };
    let mut session =
        ProcessSession::spawn(session_id.clone(), Box::new(codec), &cmd).expect("spawn fake codex");
    session
        .send(AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id: "msg-1".to_owned(),
            text: "hello fake codex".to_owned(),
            streaming_behavior: None,
            attachments: Vec::new(),
        })
        .expect("queue prompt before handshake");
    let events = collect_until_settled(&mut session);
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "thr-fake"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::MessageDelta { text } if text == "codex fake reply"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::TurnCompleted { .. })));
}

#[test]
fn claude_full_turn_fixture_replays_stream_tools_approval_and_status() {
    let mut adapter = ClaudeAdapter::new();
    let fixture = include_str!("fixtures/claude_full_turn.jsonl");
    let mut events = Vec::new();
    for line in fixture.lines().filter(|line| !line.trim().is_empty()) {
        events.extend(adapter.parse_line(line));
    }
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::SessionStarted { external_session_id, model: Some(model) }
            if external_session_id == "claude-fixture-session" && model == "claude-sonnet-5-5"
    )));
    assert!(events
        .iter()
        .any(|event| matches!(event, AgentEvent::ThinkingDelta { text } if text == "先检查改动")));
    assert!(events
        .iter()
        .any(|event| matches!(event, AgentEvent::MessageDelta { text } if text == "我来修改文件")));
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "toolu_1" && name == "Edit"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ApprovalRequested { external_request_id, kind: ApprovalKind::FileChange, .. }
            if external_request_id == "approval-fixture"
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::ToolCallFinished { call_id, is_error: false, inline_diff: Some(diff), .. }
            if call_id == "toolu_1" && diff.contains("+ let a = 2;")
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::SessionConfig {
            permission_mode: Some(PermissionMode::ReadOnly),
            ..
        }
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        AgentEvent::TurnCompleted { usage: Some(usage) }
            if usage.input_tokens == Some(1200)
                && usage.output_tokens == Some(320)
                && usage.context_window == Some(200000)
    )));
}

#[test]
fn fake_pi_cli_runs_prompt_and_emits_tool_approval_and_settled() {
    let session_id = SessionId::from_raw("pi-fake-session");
    let cmd = start_cmd(&session_id, "pi");
    let codec = FakePi {
        inner: PiAdapter::new(),
    };
    let mut session =
        ProcessSession::spawn(session_id.clone(), Box::new(codec), &cmd).expect("spawn fake pi");
    session
        .send(AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id: "msg-1".to_owned(),
            text: "hello fake pi".to_owned(),
            streaming_behavior: None,
            attachments: Vec::new(),
        })
        .expect("send pi prompt");
    let events = collect_until_settled(&mut session);
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::SessionStarted { external_session_id, .. } if external_session_id == "pi-fake"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::MessageDelta { text } if text == "pi fake reply"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ApprovalRequested { external_request_id, .. }
            if external_request_id == "pi-req-1"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::TurnCompleted { .. })));
}

#[test]
fn acp_full_turn_fixture_replays_handshake_updates_usage_and_error() {
    let mut adapter = AcpAdapter::new(AgentKind::OpenCode);
    let session_id = SessionId::from_raw("acp-fixture-session");
    let start = start_cmd(&session_id, "opencode");

    let init_frames = adapter.encode_command(&start).expect("encode init");
    assert_eq!(init_frames.len(), 1);
    assert!(init_frames[0].contains(r#""method":"initialize""#));

    // initialize response -> session/new
    let _ = adapter.parse_line(r#"{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":1}}"#);
    let session_frames = adapter.take_pending_frames();
    assert_eq!(session_frames.len(), 1);
    assert!(session_frames[0].contains(r#""method":"session/new""#));

    // session/new response -> SessionStarted
    let mut events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"acp-ext-99","models":{"currentModelId":"oc-pro","availableModels":[{"modelId":"oc-pro","name":"OC Pro"}]}}}"#,
    );
    let prompt_frames = adapter
        .encode_command(&AgentCommand::SendUserMessage {
            session_id: session_id.clone(),
            client_msg_id: "m-1".to_owned(),
            text: "检查状态".to_owned(),
            streaming_behavior: None,
            attachments: Vec::new(),
        })
        .expect("encode prompt");
    assert_eq!(prompt_frames.len(), 1);
    assert!(prompt_frames[0].contains(r#""method":"session/prompt""#));

    let transcript = [
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-ext-99","update":{"sessionUpdate":"agent_thought_chunk","content":{"type":"text","text":"先分析"}}}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-ext-99","update":{"sessionUpdate":"tool_call","toolCallId":"tc-9","title":"Shell","kind":"execute","rawInput":{"cmd":"git status"}}}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-ext-99","update":{"sessionUpdate":"tool_call_update","toolCallId":"tc-9","status":"completed","content":[{"type":"content","content":{"type":"text","text":"clean"}}]}}}"#,
        r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"acp-ext-99","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"工作区干净"}}}}"#,
        r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn","usage":{"inputTokens":120,"outputTokens":45}}}"#,
    ];
    for line in transcript {
        events.extend(adapter.parse_line(line));
    }

    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::SessionStarted { external_session_id, model: Some(m) }
            if external_session_id == "acp-ext-99" && m == "oc-pro"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::ThinkingDelta { text } if text == "先分析")));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallStarted { call_id, name, .. } if call_id == "tc-9" && name == "Shell"
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::ToolCallFinished { call_id, output_text, is_error: false, .. }
            if call_id == "tc-9" && output_text == "clean"
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentEvent::MessageDelta { text } if text == "工作区干净")));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentEvent::TurnCompleted { usage: Some(u) }
            if u.input_tokens == Some(120) && u.output_tokens == Some(45)
    )));

    // Next turn returns JSON-RPC error -> TurnFailed.
    let err_prompt = adapter
        .encode_command(&AgentCommand::SendUserMessage {
            session_id,
            client_msg_id: "m-2".to_owned(),
            text: "trigger error".to_owned(),
            streaming_behavior: None,
            attachments: Vec::new(),
        })
        .expect("encode second prompt");
    assert_eq!(err_prompt.len(), 1);
    let err_events = adapter.parse_line(
        r#"{"jsonrpc":"2.0","id":4,"error":{"code":-32000,"message":"Auth required"}}"#,
    );
    assert!(matches!(
        err_events.as_slice(),
        [AgentEvent::TurnFailed { reason }] if reason.contains("Auth required") && reason.contains("-32000")
    ));
}
