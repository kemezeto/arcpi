//! 宿主事件扇出：单调递增 `seq`、最近事件环形缓冲与按订阅重放。

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::Mutex;

use arcpi_contract::AgentEventEnvelope;

use crate::protocol::EventFrame;

/// 环形缓冲保留的最近事件条数（用于断线重连按 `since_seq` 补发）。
pub const EVENT_RING_CAPACITY: usize = 512;

/// 每个订阅连接的事件待发送队列上限；队列满时移除该订阅，避免阻塞桌面 UI 线程。
const EVENT_SUBSCRIBER_QUEUE: usize = 256;

#[derive(Debug)]
struct EventHubInner {
    next_seq: u64,
    ring: VecDeque<EventFrame>,
    subscribers: Vec<SyncSender<EventFrame>>,
}

/// 事件总线：发布时分配单调递增序号并扇出给所有订阅连接。
#[derive(Debug)]
pub struct EventHub {
    inner: Mutex<EventHubInner>,
}

impl Default for EventHub {
    fn default() -> Self {
        Self::new()
    }
}

impl EventHub {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(EventHubInner {
                next_seq: 0,
                ring: VecDeque::with_capacity(EVENT_RING_CAPACITY),
                subscribers: Vec::new(),
            }),
        }
    }

    /// 发布一条事件：分配 `seq`、写入环形缓冲并推送给当前订阅者。
    pub fn publish(&self, envelope: AgentEventEnvelope) -> EventFrame {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.next_seq = inner.next_seq.saturating_add(1);
        let frame = EventFrame {
            seq: inner.next_seq,
            envelope,
        };
        if inner.ring.len() >= EVENT_RING_CAPACITY {
            inner.ring.pop_front();
        }
        inner.ring.push_back(frame.clone());
        inner.subscribers.retain(|sender| {
            !matches!(
                sender.try_send(frame.clone()),
                Err(TrySendError::Full(_) | TrySendError::Disconnected(_))
            )
        });
        frame
    }

    /// 订阅事件，返回 `(since_seq 之后的重放事件, 实时事件接收端)`。
    ///
    /// `since_seq = None` 返回环形缓冲内全部事件；重放与注册订阅在同一把锁内完成，
    /// 不会漏发或重复发送并发发布的事件。
    pub fn subscribe(&self, since_seq: Option<u64>) -> (Vec<EventFrame>, Receiver<EventFrame>) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let backlog = inner
            .ring
            .iter()
            .filter(|frame| since_seq.is_none_or(|since| frame.seq > since))
            .cloned()
            .collect();
        let (sender, receiver) = mpsc::sync_channel(EVENT_SUBSCRIBER_QUEUE);
        inner.subscribers.push(sender);
        (backlog, receiver)
    }

    /// 清空事件环形缓冲并断开全部现有订阅者（启停远程服务时调用，避免旧事件泄漏给新设备）。
    ///
    /// `seq` 保持单调递增，避免重连客户端以旧 `since_seq` 比较时丢失后续事件。
    pub fn clear(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.ring.clear();
        inner.subscribers.clear();
    }

    /// 当前最新事件序号（尚无事件时为 0）。
    pub fn latest_seq(&self) -> u64 {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .next_seq
    }

    /// 当前仍在接收事件的订阅者数量（用于测试与诊断）。
    pub fn subscriber_count(&self) -> usize {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .subscribers
            .len()
    }
}

#[cfg(test)]
mod tests {
    use arcpi_contract::{AgentEvent, SessionId};

    use super::*;

    fn envelope(session_id: &SessionId, text: &str) -> AgentEventEnvelope {
        AgentEventEnvelope {
            session_id: session_id.clone(),
            received_at_ms: 1,
            event: AgentEvent::MessageDelta {
                text: text.to_owned(),
            },
        }
    }

    #[test]
    fn ac_event_hub_assigns_monotonic_seq_and_replays_since() {
        let hub = EventHub::new();
        let session_id = SessionId::new_v7();
        let first = hub.publish(envelope(&session_id, "one"));
        let second = hub.publish(envelope(&session_id, "two"));
        assert_eq!(first.seq, 1);
        assert_eq!(second.seq, 2);
        assert_eq!(hub.latest_seq(), 2);

        let (backlog, _rx_all) = hub.subscribe(None);
        assert_eq!(backlog.len(), 2);
        assert_eq!(backlog[0].seq, 1);
        assert_eq!(backlog[1].seq, 2);

        let (backlog, _rx_since) = hub.subscribe(Some(1));
        assert_eq!(backlog.len(), 1);
        assert_eq!(backlog[0].seq, 2);

        let (backlog, _rx_latest) = hub.subscribe(Some(2));
        assert!(backlog.is_empty());
        assert_eq!(hub.subscriber_count(), 3);
    }

    #[test]
    fn ac_event_hub_clear_drops_backlog_and_subscribers() {
        let hub = EventHub::new();
        let session_id = SessionId::new_v7();
        hub.publish(envelope(&session_id, "old"));
        let (_backlog, receiver) = hub.subscribe(Some(0));
        hub.clear();
        assert_eq!(hub.latest_seq(), 1);
        assert!(hub.subscribe(None).0.is_empty());
        assert_eq!(hub.subscriber_count(), 1, "仅保留新订阅者");
        let frame = hub.publish(envelope(&session_id, "new"));
        assert_eq!(frame.seq, 2);
        assert!(receiver
            .recv_timeout(std::time::Duration::from_millis(50))
            .is_err());
    }

    #[test]
    fn ac_event_hub_fans_out_live_events_and_keeps_ring_bounded() {
        let hub = EventHub::new();
        let session_id = SessionId::new_v7();
        let (backlog, receiver) = hub.subscribe(Some(0));
        assert!(backlog.is_empty());
        let frame = hub.publish(envelope(&session_id, "live"));
        let received = receiver.recv_timeout(std::time::Duration::from_millis(500));
        assert_eq!(received.expect("live event"), frame);

        for index in 0..(EVENT_RING_CAPACITY + 3) {
            hub.publish(envelope(&session_id, &format!("event-{index}")));
        }
        let (backlog, _rx) = hub.subscribe(None);
        assert_eq!(backlog.len(), EVENT_RING_CAPACITY);
        assert_eq!(backlog.first().map(|frame| frame.seq), Some(5));
        assert_eq!(
            backlog.last().map(|frame| frame.seq),
            Some((EVENT_RING_CAPACITY + 4) as u64)
        );
    }
}
