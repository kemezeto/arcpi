//! 远程请求队列与事件出口（桌面 GUI 进程内桥接）。
//!
//! 桌面端由 GPUI 线程持有 `AppCore`、`SessionRuntime` 与 [`crate::ClaudeLiveStore`]；
//! 网络线程通过 [`RemoteRequestQueue`] 把请求投递到 UI 轮询循环，在同一线程执行
//! [`crate::dispatch_rpc`]，从而保持 SQLite 与子进程的唯一所有者。

use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::time::Duration;

use arcpi_contract::{AgentEventEnvelope, AppError, AppErrorCode, AppResult};
use serde_json::Value;

/// 单次远程请求等待桌面 GUI 线程响应的最长时间。
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// 宿主事件出口（远程服务订阅后转发给已认证设备）。
pub trait HostEventSink: Send + Sync {
    fn publish(&self, envelope: AgentEventEnvelope);
}

/// 一条待桌面线程执行的远程 RPC 请求。
pub struct RemoteCommand {
    pub method: String,
    pub params: Value,
    reply: SyncSender<AppResult<Value>>,
}

impl RemoteCommand {
    /// 回送执行结果。
    pub fn respond(self, result: AppResult<Value>) {
        let _ = self.reply.send(result);
    }
}

/// 网络线程侧的请求提交句柄（可克隆）。
#[derive(Clone)]
pub struct RemoteRequestSender {
    tx: mpsc::Sender<RemoteCommand>,
}

impl RemoteRequestSender {
    /// 把 RPC 请求交给桌面线程并阻塞等待结果（带超时）。
    pub fn submit(&self, method: &str, params: Value) -> AppResult<Value> {
        let (reply_tx, reply_rx) = mpsc::sync_channel(1);
        self.tx
            .send(RemoteCommand {
                method: method.to_owned(),
                params,
                reply: reply_tx,
            })
            .map_err(|_| {
                AppError::new(
                    AppErrorCode::AdapterProtocolError,
                    "桌面宿主已关闭，无法处理远程请求",
                )
            })?;
        reply_rx.recv_timeout(REQUEST_TIMEOUT).map_err(|_| {
            AppError::new(
                AppErrorCode::AdapterProtocolError,
                "桌面宿主未在超时内响应远程请求",
            )
        })?
    }
}

/// 桌面线程侧的请求接收队列。
pub struct RemoteRequestQueue {
    tx: mpsc::Sender<RemoteCommand>,
    rx: Receiver<RemoteCommand>,
}

impl RemoteRequestQueue {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx }
    }

    /// 创建提交句柄（供网络线程的 `HostHandler` 使用）。
    pub fn sender(&self) -> RemoteRequestSender {
        RemoteRequestSender {
            tx: self.tx.clone(),
        }
    }

    /// 非阻塞取出下一条待处理命令。
    pub fn try_recv(&self) -> Option<RemoteCommand> {
        self.rx.try_recv().ok()
    }
}

impl Default for RemoteRequestQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// 桌面 UI 需要持有的远程桥接句柄：请求队列 + 事件出口。
pub struct RemoteHostBridge {
    pub requests: RemoteRequestQueue,
    pub events: Arc<dyn HostEventSink>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ac_remote_request_roundtrip_between_threads() {
        let queue = RemoteRequestQueue::new();
        let sender = queue.sender();
        let worker =
            std::thread::spawn(move || sender.submit("host.ping", serde_json::json!({ "n": 1 })));
        let command = loop {
            if let Some(command) = queue.try_recv() {
                break command;
            }
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(command.method, "host.ping");
        command.respond(Ok(serde_json::json!({ "pong": true })));
        let result = worker.join().expect("worker join").expect("rpc result");
        assert_eq!(result, serde_json::json!({ "pong": true }));
        assert!(queue.try_recv().is_none());
    }
}
