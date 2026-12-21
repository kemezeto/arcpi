use arcpi_contract::{AppError, AppErrorCode, AppResult, SessionStatus};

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
}
