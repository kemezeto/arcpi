//! MCP 自托管 OAuth 2.1 连接状态契约（零 IO，严禁携带明文令牌，ADR-029 / P9）。

use serde::{Deserialize, Serialize};

/// 单个托管 MCP 服务的 OAuth 连接状态快照（仅包含 UI 展示所需脱敏状态）。
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum McpOAuthState {
    #[default]
    Disconnected,
    Authorizing {
        login_id: String,
        auth_url: String,
        #[serde(default)]
        user_code: Option<String>,
        #[serde(default)]
        verification_uri: Option<String>,
        expires_at_ms: i64,
    },
    Connected {
        #[serde(default)]
        account: Option<String>,
        #[serde(default)]
        expires_at_ms: Option<i64>,
        /// 为 `true` 表示目标服务端无需认证，Agent 可直连无需经过本地代理。
        #[serde(default)]
        is_open: bool,
    },
    NeedsReconnect {
        reason: String,
    },
    Error {
        message: String,
    },
}

impl McpOAuthState {
    pub const fn is_connected(&self) -> bool {
        matches!(self, Self::Connected { .. })
    }

    pub const fn uses_local_proxy(&self) -> bool {
        matches!(self, Self::Connected { is_open: false, .. })
    }

    pub const fn is_authorizing(&self) -> bool {
        matches!(self, Self::Authorizing { .. })
    }

    pub const fn status_label(&self) -> &'static str {
        match self {
            Self::Disconnected => "未连接",
            Self::Authorizing { .. } => "登录中…",
            Self::Connected { is_open: true, .. } => "免密可用",
            Self::Connected { is_open: false, .. } => "已连接",
            Self::NeedsReconnect { .. } => "需重连",
            Self::Error { .. } => "连接失败",
        }
    }
}

/// 后台 OAuth / 代理状态变更推送事件（由 `runtime_poller` 消费）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpOAuthUpdateEvent {
    pub server_id: String,
    pub state: McpOAuthState,
    /// 为 `true` 时表示需要立即按最新代理映射重新同步各 Agent CLI 配置文件。
    pub sync_needed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oauth_state_helpers_report_proxy_and_labels_correctly() {
        assert!(!McpOAuthState::Disconnected.is_connected());
        assert!(!McpOAuthState::Disconnected.uses_local_proxy());
        assert_eq!(McpOAuthState::Disconnected.status_label(), "未连接");

        let open = McpOAuthState::Connected {
            account: None,
            expires_at_ms: None,
            is_open: true,
        };
        assert!(open.is_connected());
        assert!(!open.uses_local_proxy());
        assert_eq!(open.status_label(), "免密可用");

        let proxied = McpOAuthState::Connected {
            account: Some("alice".to_owned()),
            expires_at_ms: Some(123456),
            is_open: false,
        };
        assert!(proxied.is_connected());
        assert!(proxied.uses_local_proxy());
        assert_eq!(proxied.status_label(), "已连接");

        let auth = McpOAuthState::Authorizing {
            login_id: "login-1".to_owned(),
            auth_url: "https://auth.example/authorize".to_owned(),
            user_code: None,
            verification_uri: None,
            expires_at_ms: 999999,
        };
        assert!(auth.is_authorizing());
        assert!(!auth.is_connected());
        assert_eq!(auth.status_label(), "登录中…");

        let reconn = McpOAuthState::NeedsReconnect {
            reason: "expired".to_owned(),
        };
        assert_eq!(reconn.status_label(), "需重连");
    }
}
