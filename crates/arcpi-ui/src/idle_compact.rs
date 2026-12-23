//! 空闲缓存过期前自动压缩策略（Idle Compact Policy）。
//!
//! 对齐 Kettu 策略：仅针对 Claude Code、上下文占用 ≥ 50%、距缓存过期 `min(5min, 20% ttl)` 前
//! 触发一次 `/compact`，每段空闲期最多尝试一次，失败不再重试。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use arcpi_contract::AgentKind;

pub const IDLE_COMPACT_MIN_PERCENT: u8 = 50;
pub const IDLE_COMPACT_LEAD_MAX_SECS: u64 = 5 * 60;
pub const IDLE_COMPACT_LEAD_SHARE: f32 = 0.2;
pub const IDLE_COMPACT_MIN_LEFT_SECS: u64 = 10;
/// Claude Code 默认 5 分钟 prompt cache TTL，用于空闲自动压缩调度。
pub const DEFAULT_CLAUDE_CACHE_TTL_SECS: u64 = 5 * 60;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleCompactInput {
    pub agent: AgentKind,
    pub context_pct: u8,
    pub cache_ttl_secs: u64,
    pub last_request_elapsed_secs: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IdleCompactPlan {
    pub trigger_in_secs: u64,
    pub expires_in_secs: u64,
}

/// 计算空闲自动压缩触发时机；不满足条件时返回 `None`。
pub fn plan_idle_compact(input: IdleCompactInput) -> Option<IdleCompactPlan> {
    if input.agent != AgentKind::Claude || input.cache_ttl_secs == 0 {
        return None;
    }
    if input.context_pct < IDLE_COMPACT_MIN_PERCENT {
        return None;
    }
    let expires_in = input
        .cache_ttl_secs
        .saturating_sub(input.last_request_elapsed_secs);
    if expires_in <= IDLE_COMPACT_MIN_LEFT_SECS {
        return None;
    }
    let lead = (input.cache_ttl_secs as f32 * IDLE_COMPACT_LEAD_SHARE)
        .round()
        .max(0.0) as u64;
    let effective_lead = lead.min(IDLE_COMPACT_LEAD_MAX_SECS);
    let trigger_in = expires_in.saturating_sub(effective_lead);
    Some(IdleCompactPlan {
        trigger_in_secs: trigger_in,
        expires_in_secs: expires_in,
    })
}

/// 内存态空闲压缩调度器：保证每段空闲周期最多尝试一次，失败不重试。
#[derive(Debug, Default)]
pub struct IdleCompactTracker {
    armed_due: HashMap<String, Instant>,
    attempted_this_idle: HashMap<String, bool>,
}

impl IdleCompactTracker {
    pub fn on_turn_completed(&mut self, session_key: &str, plan: Option<IdleCompactPlan>) {
        self.attempted_this_idle.remove(session_key);
        if let Some(p) = plan {
            let due = Instant::now() + Duration::from_secs(p.trigger_in_secs);
            self.armed_due.insert(session_key.to_owned(), due);
        } else {
            self.armed_due.remove(session_key);
        }
    }

    pub fn on_turn_started(&mut self, session_key: &str) {
        self.armed_due.remove(session_key);
        self.attempted_this_idle.remove(session_key);
    }

    /// 检查哪些会话已到触发时间，并立即标记为已尝试（失败不重试）。
    pub fn take_due(&mut self, now: Instant) -> Vec<String> {
        let due_keys: Vec<String> = self
            .armed_due
            .iter()
            .filter(|(k, due)| now >= **due && !self.attempted_this_idle.contains_key(*k))
            .map(|(k, _)| k.clone())
            .collect();
        for key in &due_keys {
            self.armed_due.remove(key);
            self.attempted_this_idle.insert(key.clone(), true);
        }
        due_keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_compact_only_triggers_for_claude_above_threshold() {
        assert!(plan_idle_compact(IdleCompactInput {
            agent: AgentKind::Codex,
            context_pct: 80,
            cache_ttl_secs: 300,
            last_request_elapsed_secs: 0,
        })
        .is_none());

        assert!(plan_idle_compact(IdleCompactInput {
            agent: AgentKind::Claude,
            context_pct: 49,
            cache_ttl_secs: 300,
            last_request_elapsed_secs: 0,
        })
        .is_none());

        let plan = plan_idle_compact(IdleCompactInput {
            agent: AgentKind::Claude,
            context_pct: 60,
            cache_ttl_secs: 300,
            last_request_elapsed_secs: 20,
        })
        .unwrap();
        assert_eq!(plan.expires_in_secs, 280);
        // 20% of 300s = 60s lead -> 280 - 60 = 220s
        assert_eq!(plan.trigger_in_secs, 220);
    }

    #[test]
    fn tracker_fires_at_most_once_per_idle_stretch() {
        let mut tracker = IdleCompactTracker::default();
        tracker.on_turn_completed(
            "s1",
            Some(IdleCompactPlan {
                trigger_in_secs: 0,
                expires_in_secs: 60,
            }),
        );
        let first = tracker.take_due(Instant::now() + Duration::from_secs(1));
        assert_eq!(first, vec!["s1"]);
        let second = tracker.take_due(Instant::now() + Duration::from_secs(10));
        assert!(second.is_empty());

        tracker.on_turn_started("s1");
        tracker.on_turn_completed(
            "s1",
            Some(IdleCompactPlan {
                trigger_in_secs: 0,
                expires_in_secs: 60,
            }),
        );
        assert_eq!(
            tracker.take_due(Instant::now() + Duration::from_secs(1)),
            vec!["s1"]
        );
    }
}
