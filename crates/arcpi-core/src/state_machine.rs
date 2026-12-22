use arcpi_contract::{
    AppError, AppErrorCode, AppResult, ApprovalDecision, SessionStatus, ToolCallStatus,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolCallTransitionEvent {
    Started,
    Finished { is_error: bool },
    Interrupted,
    ProcessFailed,
}

/// 工具调用状态唯一转移入口（docs/03-详细设计/01-业务状态机与规则.md 第 2 节）。
pub fn next_tool_call_status(
    current: Option<ToolCallStatus>,
    event: ToolCallTransitionEvent,
) -> AppResult<ToolCallStatus> {
    use ToolCallStatus as T;
    use ToolCallTransitionEvent as E;

    match (current, event) {
        (None, E::Started) => Ok(T::Running),
        (Some(status), E::Started) => Ok(status),
        (Some(T::Running), E::Finished { is_error: false }) => Ok(T::Succeeded),
        (Some(T::Running), E::Finished { is_error: true }) => Ok(T::Failed),
        (Some(T::Running), E::Interrupted | E::ProcessFailed) => Ok(T::Cancelled),
        (Some(status @ (T::Succeeded | T::Failed | T::Cancelled)), _) => Ok(status),
        (None, _) => Err(AppError::new(
            AppErrorCode::AdapterProtocolError,
            "工具调用尚未开始，不能结束或取消",
        )),
    }
}

/// 审批决议唯一校验入口（docs/03-详细设计/01-业务状态机与规则.md 第 3 节）：
/// 未决（None）才允许写入决议，已决议后重复写入一律拒绝。
pub fn next_approval_decision(
    current: Option<ApprovalDecision>,
    decision: ApprovalDecision,
) -> AppResult<ApprovalDecision> {
    match current {
        None => Ok(decision),
        Some(existing) => Err(AppError::new(
            AppErrorCode::ApprovalAlreadyResolved,
            format!("审批已决议为 {}，不能再次写入", existing.as_str()),
        )),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionTransitionEvent {
    UserSentMessage,
    RestartRequested,
    ApprovalRequested,
    ApprovalResolved { has_remaining_pending: bool },
    TurnCompleted { has_remaining_pending: bool },
    TurnInterrupted,
    ProcessFailed,
    StartupRecover,
}

/// 单一会话状态转移入口（对应 docs/03-详细设计/01-业务状态机与规则.md）。
pub fn next_session_status(
    current: SessionStatus,
    event: SessionTransitionEvent,
) -> AppResult<SessionStatus> {
    use SessionStatus as S;
    use SessionTransitionEvent as E;

    let next = match (current, event) {
        (S::Idle | S::Done | S::Error, E::UserSentMessage) => S::Running,
        (S::Error, E::RestartRequested) => S::Running,
        (S::Running, E::ApprovalRequested) => S::WaitingApproval,
        (
            S::WaitingApproval,
            E::ApprovalResolved {
                has_remaining_pending: false,
            },
        ) => S::Running,
        (
            S::WaitingApproval,
            E::ApprovalResolved {
                has_remaining_pending: true,
            },
        ) => S::WaitingApproval,
        (
            S::Running,
            E::TurnCompleted {
                has_remaining_pending: false,
            },
        ) => S::Done,
        (S::Running | S::WaitingApproval, E::TurnInterrupted) => S::Idle,
        (S::Idle | S::Running | S::WaitingApproval | S::Done, E::ProcessFailed) => S::Error,
        (S::Running | S::WaitingApproval, E::StartupRecover) => S::Error,
        _ => {
            return Err(AppError::new(
                AppErrorCode::SessionStatusInvalid,
                format!("非法状态转移: {} + {:?}", current.as_str(), event),
            ));
        }
    };

    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_allows_documented_lifecycle() {
        let s = SessionStatus::Idle;
        let s = next_session_status(s, SessionTransitionEvent::UserSentMessage).expect("idle->run");
        assert_eq!(s, SessionStatus::Running);
        let s =
            next_session_status(s, SessionTransitionEvent::ApprovalRequested).expect("run->wait");
        assert_eq!(s, SessionStatus::WaitingApproval);
        let s = next_session_status(
            s,
            SessionTransitionEvent::ApprovalResolved {
                has_remaining_pending: false,
            },
        )
        .expect("wait->run");
        assert_eq!(s, SessionStatus::Running);
        let s = next_session_status(
            s,
            SessionTransitionEvent::TurnCompleted {
                has_remaining_pending: false,
            },
        )
        .expect("run->done");
        assert_eq!(s, SessionStatus::Done);
    }

    #[test]
    fn state_machine_rejects_invalid_transition() {
        let err = next_session_status(
            SessionStatus::Idle,
            SessionTransitionEvent::ApprovalRequested,
        )
        .expect_err("idle cannot request approval");
        assert_eq!(err.code, AppErrorCode::SessionStatusInvalid);

        let err = next_session_status(
            SessionStatus::Running,
            SessionTransitionEvent::TurnCompleted {
                has_remaining_pending: true,
            },
        )
        .expect_err("running with pending approval cannot complete");
        assert_eq!(err.code, AppErrorCode::SessionStatusInvalid);
    }

    #[test]
    fn tool_call_state_machine_covers_lifecycle_and_terminal_idempotency() {
        use ToolCallStatus as T;
        use ToolCallTransitionEvent as E;

        let started = next_tool_call_status(None, E::Started).expect("start");
        assert_eq!(started, T::Running);
        assert_eq!(
            next_tool_call_status(Some(T::Running), E::Finished { is_error: false })
                .expect("success"),
            T::Succeeded
        );
        assert_eq!(
            next_tool_call_status(Some(T::Running), E::Finished { is_error: true })
                .expect("failed"),
            T::Failed
        );
        assert_eq!(
            next_tool_call_status(Some(T::Running), E::Interrupted).expect("interrupted"),
            T::Cancelled
        );
        assert_eq!(
            next_tool_call_status(Some(T::Running), E::ProcessFailed).expect("process failed"),
            T::Cancelled
        );
        // 终态不可回退，重复结束事件幂等保持
        assert_eq!(
            next_tool_call_status(Some(T::Succeeded), E::Finished { is_error: true })
                .expect("terminal idempotent"),
            T::Succeeded
        );
        assert_eq!(
            next_tool_call_status(Some(T::Cancelled), E::Started).expect("duplicate start"),
            T::Cancelled
        );
        let err = next_tool_call_status(None, E::Finished { is_error: false })
            .expect_err("cannot finish without start");
        assert_eq!(err.code, AppErrorCode::AdapterProtocolError);
    }

    #[test]
    fn approval_state_machine_allows_only_pending_decision_once() {
        assert_eq!(
            next_approval_decision(None, ApprovalDecision::AllowOnce).expect("pending allow"),
            ApprovalDecision::AllowOnce
        );
        let err = next_approval_decision(Some(ApprovalDecision::AllowOnce), ApprovalDecision::Deny)
            .expect_err("already resolved");
        assert_eq!(err.code, AppErrorCode::ApprovalAlreadyResolved);
    }
}
