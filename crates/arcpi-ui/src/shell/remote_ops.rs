//! `shell.rs` 拆分模块：remote_ops（自 `commands.rs` 拆分，保持单文件 `< 2000` 行）。

use super::*;

impl ArcPiShell {
    /// 在 UI 线程执行远程桥接投递的 RPC 请求（保持 SQLite 与子进程唯一所有者）。
    pub(crate) fn process_remote_requests(&mut self) {
        loop {
            let Some(command) = self
                .remote
                .as_ref()
                .and_then(|bridge| bridge.requests.try_recv())
            else {
                break;
            };
            let result = {
                let mut runtime = crate::runtime::AgentRuntimeAdapter::new(self.runtime.as_mut());
                let mut ctx = arcpi_host::HostContext {
                    core: &mut self.core,
                    runtime: &mut runtime,
                    store: &mut self.live_store,
                };
                arcpi_host::dispatch_rpc(&mut ctx, &command.method, command.params.clone())
            };
            command.respond(result);
        }
    }

    /// 把已落库的 Agent 事件广播给远程客户端。
    pub(crate) fn publish_remote_event(&self, envelope: &arcpi_contract::AgentEventEnvelope) {
        if let Some(bridge) = self.remote.as_ref() {
            bridge.events.publish(envelope.clone());
        }
    }

    /// 挂载远程桥接（由桌面入口在窗口创建后注入）。
    pub fn attach_remote_bridge(&mut self, bridge: arcpi_host::RemoteHostBridge) {
        self.remote = Some(bridge);
    }

    /// 挂载远程访问控制器（由桌面入口在窗口创建后注入），并按持久化偏好尝试启动。
    pub fn attach_remote_access(
        &mut self,
        controller: Box<dyn arcpi_host::RemoteAccessController>,
    ) {
        self.remote_controller = Some(controller);
        self.remote_apply_preferences_inner();
    }

    fn remote_apply_preferences_inner(&mut self) {
        let desired = self.fm.settings.remote_enabled;
        let allow_lan = self.fm.settings.remote_allow_lan;
        let Some(controller) = self.remote_controller.as_mut() else {
            return;
        };
        if let Err(err) = controller.set_enabled(desired, allow_lan) {
            if desired {
                self.fm.settings.remote_enabled = false;
            }
            self.fm.toast = Some(ToastNotice {
                message: format!("远程访问启动失败：{}", err.message),
                can_undo: false,
            });
        }
        self.sync_remote_access();
    }

    pub(crate) fn remote_apply_preferences(&mut self, cx: &mut Context<Self>) {
        self.remote_apply_preferences_inner();
        cx.notify();
    }

    /// 轮询远程访问状态：把设备变更落盘并刷新设置页展示；返回状态是否有变化。
    pub(crate) fn sync_remote_access(&mut self) -> bool {
        let dirty_devices = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_devices());
        let mut changed = false;
        if let Some(devices) = dirty_devices {
            let records: Vec<arcpi_core::PairedDeviceRecord> = devices
                .into_iter()
                .map(|device| arcpi_core::PairedDeviceRecord {
                    id: device.id,
                    name: device.name,
                    public_key: device.public_key,
                    added_at: device.added_at_ms,
                })
                .collect();
            match self.core.replace_paired_devices(&records) {
                Ok(()) => changed = true,
                Err(err) => tracing::warn!(
                    error = %err.message,
                    "persist paired remote devices failed"
                ),
            }
        }
        let snapshot = self
            .remote_controller
            .as_ref()
            .map(|controller| controller.snapshot());
        if let Some(snapshot) = snapshot {
            let previous_pending = self.fm.settings.remote.pending_pairings.clone();
            let mut next = self.fm.settings.remote.clone();
            next.apply_snapshot(snapshot);
            if next != self.fm.settings.remote {
                let new_request = next
                    .pending_pairings
                    .iter()
                    .find(|request| {
                        !previous_pending
                            .iter()
                            .any(|previous| previous.id == request.id)
                    })
                    .map(|request| request.device_name.clone());
                if let Some(device_name) = new_request {
                    self.fm.toast = Some(ToastNotice {
                        message: format!(
                            "设备 {device_name} 请求配对，请在「设置 › 远程控制」确认"
                        ),
                        can_undo: false,
                    });
                }
                self.fm.settings.remote = next;
                changed = true;
            }
        }
        changed
    }

    pub(crate) fn toggle_remote_access(&mut self, cx: &mut Context<Self>) {
        let next = !self.fm.settings.remote_enabled;
        self.fm.settings.remote_enabled = next;
        if !next {
            self.fm.settings.remote_allow_lan = false;
        }
        let allow_lan = self.fm.settings.remote_allow_lan;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_enabled(next, allow_lan));
        match result {
            Some(Ok(())) => {
                self.fm.toast = Some(ToastNotice {
                    message: if next {
                        "已启用 Android 远程访问".to_owned()
                    } else {
                        "已关闭 Android 远程访问".to_owned()
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                if next {
                    self.fm.settings.remote_enabled = false;
                }
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换远程访问失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {
                self.fm.settings.remote_enabled = false;
                self.fm.toast = Some(ToastNotice {
                    message: "远程访问服务未装配".to_owned(),
                    can_undo: false,
                });
            }
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn toggle_remote_lan(&mut self, cx: &mut Context<Self>) {
        if !self.fm.settings.remote_enabled {
            return;
        }
        let next = !self.fm.settings.remote_allow_lan;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_enabled(true, next));
        match result {
            Some(Ok(())) => {
                self.fm.settings.remote_allow_lan = next;
                self.fm.toast = Some(ToastNotice {
                    message: if next {
                        "已允许局域网访问（远程服务已重启）".to_owned()
                    } else {
                        "已限制为仅本机访问（远程服务已重启）".to_owned()
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换局域网访问失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn issue_remote_pairing(&mut self, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.issue_pairing());
        let message = match result {
            Some(Ok(())) => "已生成一次性配对链接（5 分钟内有效）".to_owned(),
            Some(Err(err)) => format!("生成配对链接失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn confirm_remote_pairing(
        &mut self,
        request_id: &str,
        accept: bool,
        cx: &mut Context<Self>,
    ) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.confirm_pairing(request_id, accept));
        let message = match result {
            Some(Ok(())) => {
                if accept {
                    "已允许设备配对".to_owned()
                } else {
                    "已拒绝设备配对".to_owned()
                }
            }
            Some(Err(err)) => format!("处理配对请求失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn revoke_remote_device(&mut self, device_id: &str, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.revoke_device(device_id));
        let message = match result {
            Some(Ok(())) => "已撤销设备配对".to_owned(),
            Some(Err(err)) => format!("撤销设备失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }
}
