//! Agent 能力矩阵与 CLI 版本兼容性辅助（纯数据与纯函数，零 IO）。

use crate::ids::AgentKind;

/// 图片附件的传输方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageTransport {
    /// 不支持多模态图片。
    None,
    /// 宿主读取图片并以内联 base64 发送。
    Base64,
    /// 仅传递本地图片路径（由 Agent 自行读取）。
    LocalImagePath,
}

/// 单家 Agent 的能力描述，供 UI 统一决定控件显隐与禁用状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgentCapabilities {
    pub supports_effort: bool,
    pub supports_fast_mode: bool,
    pub supports_ultracode: bool,
    pub supports_permission_switch: bool,
    pub supports_subagent_events: bool,
    pub supports_subagent_stop: bool,
    pub supports_native_fork: bool,
    pub image_transport: ImageTransport,
}

impl AgentKind {
    /// 从 UI 显示标签/键解析 Agent 类型（未知值回退 Claude）。
    pub fn from_label(label: &str) -> Self {
        let lower = label.to_lowercase();
        if lower.contains("codex") {
            Self::Codex
        } else if lower.contains("pi") {
            Self::Pi
        } else {
            Self::Claude
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Pi => "Pi",
        }
    }

    pub const fn capabilities(self) -> AgentCapabilities {
        match self {
            Self::Claude => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: true,
                supports_ultracode: true,
                supports_permission_switch: true,
                supports_subagent_events: true,
                supports_subagent_stop: true,
                supports_native_fork: true,
                image_transport: ImageTransport::Base64,
            },
            Self::Codex => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: true,
                supports_ultracode: false,
                supports_permission_switch: true,
                supports_subagent_events: false,
                supports_subagent_stop: false,
                supports_native_fork: true,
                image_transport: ImageTransport::LocalImagePath,
            },
            Self::Pi => AgentCapabilities {
                supports_effort: true,
                supports_fast_mode: false,
                supports_ultracode: false,
                supports_permission_switch: true,
                supports_subagent_events: false,
                supports_subagent_stop: false,
                supports_native_fork: true,
                image_transport: ImageTransport::Base64,
            },
        }
    }
}

pub const MIN_CLAUDE_VERSION: &str = "2.1.332";
pub const MIN_CODEX_VERSION: &str = "0.180.0";
pub const MIN_PI_VERSION: &str = "1.11.0";

/// 各家 CLI 的实测支持基准版本（对应 ADR-015 / ADR-016）。
pub fn minimum_supported_version(kind: AgentKind) -> &'static str {
    match kind {
        AgentKind::Claude => MIN_CLAUDE_VERSION,
        AgentKind::Codex => MIN_CODEX_VERSION,
        AgentKind::Pi => MIN_PI_VERSION,
    }
}

/// 从 `--version` 首行提取第一个 `x.y[.z]` 数字版本三元组。
pub fn parse_version_triplet(raw: &str) -> Option<(u64, u64, u64)> {
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let token = &raw[start..i];
            let mut parts = token.split('.');
            let major = parts.next()?.parse::<u64>().ok()?;
            let minor = parts.next()?.parse::<u64>().ok()?;
            let patch = parts
                .next()
                .and_then(|part| part.parse::<u64>().ok())
                .unwrap_or(0);
            return Some((major, minor, patch));
        }
        i += 1;
    }
    None
}

/// 版本低于实测基准时返回非阻塞警告文案；无法解析版本时返回 `None`。
pub fn version_compat_warning(kind: AgentKind, version_line: &str) -> Option<String> {
    let found = parse_version_triplet(version_line)?;
    let min_str = minimum_supported_version(kind);
    let min = parse_version_triplet(min_str)?;
    if found < min {
        Some(format!(
            "{} 版本 {} 低于实测支持基准 {}，部分协议能力可能不可用",
            kind.display_label(),
            version_line.trim(),
            min_str
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_matrix_matches_agent_support() {
        let claude = AgentKind::Claude.capabilities();
        assert!(claude.supports_effort && claude.supports_fast_mode && claude.supports_ultracode);
        assert!(claude.supports_subagent_events && claude.supports_subagent_stop);
        assert_eq!(claude.image_transport, ImageTransport::Base64);

        let codex = AgentKind::Codex.capabilities();
        assert!(codex.supports_effort && codex.supports_fast_mode);
        assert!(!codex.supports_ultracode && !codex.supports_subagent_events);
        assert_eq!(codex.image_transport, ImageTransport::LocalImagePath);

        let pi = AgentKind::Pi.capabilities();
        assert!(pi.supports_effort && pi.supports_permission_switch);
        assert!(!pi.supports_fast_mode && !pi.supports_ultracode);
        assert_eq!(pi.image_transport, ImageTransport::Base64);
    }

    #[test]
    fn parses_version_triplets_from_cli_banners() {
        assert_eq!(
            parse_version_triplet("2.1.332 (Claude Code)"),
            Some((2, 1, 332))
        );
        assert_eq!(
            parse_version_triplet("codex-cli 0.180.0"),
            Some((0, 180, 0))
        );
        assert_eq!(parse_version_triplet("pi 1.11.0"), Some((1, 11, 0)));
        assert_eq!(parse_version_triplet("2.1"), Some((2, 1, 0)));
        assert_eq!(parse_version_triplet("unknown"), None);
    }

    #[test]
    fn warns_only_when_version_is_below_supported_baseline() {
        assert!(version_compat_warning(AgentKind::Claude, "2.1.331 (Claude Code)").is_some());
        assert!(version_compat_warning(AgentKind::Claude, "2.1.332 (Claude Code)").is_none());
        assert!(version_compat_warning(AgentKind::Codex, "codex-cli 0.179.9").is_some());
        assert!(version_compat_warning(AgentKind::Codex, "codex-cli 0.180.0").is_none());
        assert!(version_compat_warning(AgentKind::Pi, "1.10.9").is_some());
        assert!(version_compat_warning(AgentKind::Pi, "1.11.0").is_none());
        assert!(version_compat_warning(AgentKind::Pi, "dev-build").is_none());
    }

    #[test]
    fn from_label_maps_agent_tabs_and_unknown_labels() {
        assert_eq!(AgentKind::from_label("Claude Code"), AgentKind::Claude);
        assert_eq!(AgentKind::from_label("Codex"), AgentKind::Codex);
        assert_eq!(AgentKind::from_label("Pi"), AgentKind::Pi);
        assert_eq!(AgentKind::from_label("unknown"), AgentKind::Claude);
    }
}
