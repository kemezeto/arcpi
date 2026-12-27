//! `shell.rs` 拆分模块：remote_ops（自 `commands.rs` 拆分，保持单文件 `< 2000` 行）。

use super::*;

impl ArcPiShell {
    /// 在 UI 线程执行远程桥接投递的 RPC 请求（保持 SQLite 与子进程唯一所有者），
    /// 并在变更型 RPC 成功后实时同步桌面侧栏与已打开会话标签。
    pub(crate) fn process_remote_requests(&mut self) -> bool {
        let mut mutated = false;
        loop {
            let Some(command) = self
                .remote
                .as_ref()
                .and_then(|bridge| bridge.requests.try_recv())
            else {
                break;
            };
            let method = command.method.clone();
            let params = command.params.clone();
            let result = {
                let mut runtime = crate::runtime::AgentRuntimeAdapter::new(self.runtime.as_mut());
                let mut ctx = arcpi_host::HostContext {
                    core: &mut self.core,
                    runtime: &mut runtime,
                    store: &mut self.live_store,
                };
                arcpi_host::dispatch_rpc(&mut ctx, &method, params.clone())
            };
            if result.is_ok() && self.sync_desktop_after_remote_rpc(&method, &params) {
                mutated = true;
            }
            command.respond(result);
        }
        mutated
    }

    fn sync_desktop_after_remote_rpc(&mut self, method: &str, params: &serde_json::Value) -> bool {
        let list_mutation = matches!(
            method,
            "sessions.create"
                | "sessions.rename"
                | "sessions.archive"
                | "sessions.restore"
                | "sessions.pin"
        );
        if list_mutation {
            self.fm.restore_sessions_from_core(&self.core);
            return true;
        }
        let Some(sid_str) = params.get("session_id").and_then(|v| v.as_str()) else {
            return false;
        };
        let sid = arcpi_contract::SessionId::from_raw(sid_str);
        let Some(tab_key) = self.session_to_tab.get(&sid).cloned() else {
            return false;
        };
        let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) else {
            return false;
        };
        match method {
            "sessions.send" => {
                if let Some(text) = params.get("text").and_then(|v| v.as_str()) {
                    if !text.trim().is_empty() {
                        thread.items.push(crate::fm_state::ChatMessageItem::User {
                            text: text.to_owned(),
                            source: "远程".to_owned(),
                            timestamp: "刚刚".to_owned(),
                        });
                    }
                }
                thread.is_streaming = true;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "approvals.resolve" => {
                if let Some(ext_id) = params.get("external_request_id").and_then(|v| v.as_str()) {
                    let before = thread.pending_approvals.len();
                    thread
                        .pending_approvals
                        .retain(|a| a.external_request_id != ext_id);
                    if thread.pending_approvals.len() != before {
                        thread.view_revision = thread.view_revision.wrapping_add(1);
                        return true;
                    }
                }
                false
            }
            "sessions.interrupt" | "sessions.stop" => {
                thread.is_streaming = false;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_model" => {
                let model = params
                    .get("model")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                thread.launch_model = model.clone();
                thread.config_model = model;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_permission_mode" => {
                let mode = params
                    .get("mode")
                    .and_then(|v| v.as_str())
                    .and_then(|raw| match raw {
                        "manual" => Some(arcpi_contract::PermissionMode::Manual),
                        "accept_edits" => Some(arcpi_contract::PermissionMode::AcceptEdits),
                        "read_only" => Some(arcpi_contract::PermissionMode::ReadOnly),
                        "auto" => Some(arcpi_contract::PermissionMode::Auto),
                        _ => None,
                    });
                if let Some(mode) = mode {
                    thread.config_permission = Some(mode);
                    thread.launch_permission = Some(mode);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            "sessions.set_effort" => {
                let effort = params
                    .get("effort")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned);
                thread.launch_effort = effort;
                thread.view_revision = thread.view_revision.wrapping_add(1);
                true
            }
            "sessions.set_fast_mode" => {
                if let Some(fast) = params.get("fast").and_then(|v| v.as_bool()) {
                    thread.launch_fast_mode = Some(fast);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            "sessions.set_ultracode" => {
                if let Some(enabled) = params.get("enabled").and_then(|v| v.as_bool()) {
                    thread.launch_ultracode = Some(enabled);
                    thread.view_revision = thread.view_revision.wrapping_add(1);
                    true
                } else {
                    false
                }
            }
            _ => false,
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
        let bind_ip = self.fm.settings.remote_bind_ip.clone();
        let relay_url = self.fm.settings.remote_relay_url.clone();
        let relay_key = self.fm.settings.remote_relay_key.clone();
        let Some(controller) = self.remote_controller.as_mut() else {
            return;
        };
        let _ = controller.set_port(self.fm.settings.remote_port);
        let _ = controller.set_bind_ip(bind_ip);
        let _ = controller.set_relay(relay_url, relay_key);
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

    /// 轮询远程访问状态：把身份与设备变更落盘并刷新设置页展示；返回状态是否有变化。
    pub(crate) fn sync_remote_access(&mut self) -> bool {
        let dirty_identity = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_identity());
        let dirty_devices = self
            .remote_controller
            .as_mut()
            .and_then(|controller| controller.take_dirty_devices());
        let mut changed = false;
        if let Some((public_key, private_key)) = dirty_identity {
            match self.core.save_remote_identity(&public_key, &private_key) {
                Ok(_) => changed = true,
                Err(err) => tracing::warn!(
                    error = %err.message,
                    "persist remote identity failed"
                ),
            }
        }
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

    pub(crate) fn set_remote_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if port < 1024 {
            self.fm.toast = Some(ToastNotice {
                message: "监听端口必须位于 1024..=65535 范围内".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_port(port));
        match result {
            Some(Ok(())) | None => {
                self.fm.settings.remote_port = port;
                self.fm.toast = Some(ToastNotice {
                    message: if self.fm.settings.remote_enabled {
                        format!("远程监听端口已切换为 {port}（服务已重启）")
                    } else {
                        format!("已保存远程监听端口：{port}")
                    },
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换端口失败：{}", err.message),
                    can_undo: false,
                });
            }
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

    pub(crate) fn set_remote_bind_ip(&mut self, bind_ip: Option<String>, cx: &mut Context<Self>) {
        let normalized = bind_ip
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty() && s != "0.0.0.0");
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_bind_ip(normalized.clone()));
        match result {
            Some(Ok(())) => {
                self.fm.settings.remote_bind_ip = normalized.clone();
                let label = normalized.unwrap_or_else(|| "全部网卡 (0.0.0.0)".to_owned());
                self.fm.toast = Some(ToastNotice {
                    message: format!("已切换绑定地址为 {label}"),
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("切换绑定地址失败：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn reset_remote_identity(&mut self, cx: &mut Context<Self>) {
        if !self.fm.settings.remote.confirm_reset_identity {
            self.fm.settings.remote.confirm_reset_identity = true;
            cx.notify();
            return;
        }
        self.fm.settings.remote.confirm_reset_identity = false;
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.reset_host_identity());
        let message = match result {
            Some(Ok(())) => "已重置主机身份密钥，所有设备需重新配对".to_owned(),
            Some(Err(err)) => format!("重置主机身份失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.sync_remote_access();
        cx.notify();
    }

    pub(crate) fn cancel_reset_remote_identity(&mut self, cx: &mut Context<Self>) {
        self.fm.settings.remote.confirm_reset_identity = false;
        cx.notify();
    }

    pub(crate) fn apply_remote_relay_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(raw) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.fm.toast = Some(ToastNotice {
                message: "剪贴板为空，请先复制中继地址（如 http://host:4568?key=…）".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let trimmed = raw.trim().to_owned();
        let result = self
            .remote_controller
            .as_mut()
            .map(|controller| controller.set_relay(Some(trimmed.clone()), None));
        match result {
            Some(Ok(())) => {
                let snap = self.remote_controller.as_ref().map(|c| c.snapshot());
                self.fm.settings.remote_relay_url = snap.and_then(|s| s.relay_url);
                self.fm.settings.remote_relay_key = extract_relay_key(&trimmed);
                self.fm.toast = Some(ToastNotice {
                    message: "已配置自托管中继，正在建立加密隧道…".to_owned(),
                    can_undo: false,
                });
            }
            Some(Err(err)) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("中继地址无效：{}", err.message),
                    can_undo: false,
                });
            }
            None => {}
        }
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn clear_remote_relay(&mut self, cx: &mut Context<Self>) {
        if let Some(controller) = self.remote_controller.as_mut() {
            let _ = controller.set_relay(None, None);
        }
        self.fm.settings.remote_relay_url = None;
        self.fm.settings.remote_relay_key = None;
        self.fm.toast = Some(ToastNotice {
            message: "已停用自托管中继（仅保留直连）".to_owned(),
            can_undo: false,
        });
        self.sync_remote_access();
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn check_remote_relay(&mut self, cx: &mut Context<Self>) {
        let result = self
            .remote_controller
            .as_ref()
            .map(|controller| controller.check_relay());
        let message = match result {
            Some(Ok(msg)) => msg,
            Some(Err(err)) => format!("中继检测失败：{}", err.message),
            None => "远程访问服务未装配".to_owned(),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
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

fn extract_relay_key(raw: &str) -> Option<String> {
    let query = raw
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(q))
        .or_else(|| raw.split_once('#').map(|(_, h)| h))?;
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == "key" && !v.trim().is_empty() {
                return Some(v.trim().to_owned());
            }
        }
    }
    None
}
