use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AppErrorCode {
    SpaceNameInvalid,
    SpaceDirNotFound,
    ProfileExecNotFound,
    SessionCwdNotFound,
    SessionStatusInvalid,
    SessionArchivedReadonly,
    ApprovalAlreadyResolved,
    SplitLimitExceeded,
    InputEmpty,
    DbWriteFailed,
    AdapterProtocolError,
    AdapterSpawnFailed,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("[{code:?}] {message}")]
pub struct AppError {
    pub code: AppErrorCode,
    pub message: String,
}

impl AppError {
    pub fn new(code: AppErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;
