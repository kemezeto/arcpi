//! `shell.rs` 拆分模块：agent_switch_ops（自 `commands.rs` 拆分，保持单文件 `< 2000` 行）。

use super::*;

impl ArcPiShell {
    /// 模型弹窗左侧 Agent 栏：在现有会话内直接切换 Agent，保留同一会话与全部历史消息；
    /// 停止旧 Agent 进程、清除旧外部会话 ID，并在下一次发送时为继承对话注入交接上下文。
    pub(crate) fn switch_agent_from_picker(&mut self, agent_key: &str, cx: &mut Context<Self>) {
        let in_active_chat = self.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
            && self.fm.active_tab().agent.is_some();
        if !in_active_chat {
            return;
        }
        let tab_key = self.fm.active_tab().chat_key().to_owned();
        let Some(thread) = self.fm.chat_threads.get(&tab_key) else {
            return;
        };
        let old_label = thread.agent_label.clone();
        let lower = old_label.to_ascii_lowercase();
        let same_agent = match agent_key {
            "Claude" => lower.contains("claude"),
            "Codex" => lower.contains("codex"),
            "Pi" => lower.contains("pi"),
            _ => lower == agent_key.to_ascii_lowercase(),
        };
        if same_agent {
            return;
        }
        if thread.is_streaming {
            self.fm.toast = Some(ToastNotice {
                message: "当前回复仍在生成，请等待完成后再切换 Agent".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let Some(session_id) = self.fm.active_thread_db_session(&tab_key) else {
            self.fm.toast = Some(ToastNotice {
                message: "缺少本地会话记录，无法切换 Agent".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let kind = match agent_key {
            "Codex" => AgentKind::Codex,
            "Pi" => AgentKind::Pi,
            _ => AgentKind::Claude,
        };
        let mut target_profile = self
            .fm
            .profiles
            .iter()
            .find(|profile| profile.kind == kind)
            .map(|profile| profile.id.clone());
        if target_profile.is_none() {
            let (name, executable) = crate::live_session::agent_default_profile(kind);
            match self.core.create_profile(
                kind,
                name,
                executable,
                None,
                PermissionMode::Manual,
                Vec::new(),
            ) {
                Ok(profile) => {
                    target_profile = Some(profile.id);
                    self.fm.profiles = self.core.list_profiles(50).unwrap_or_default();
                }
                Err(err) => {
                    self.fm.toast = Some(ToastNotice {
                        message: format!("切换 Agent 失败：{}", err.message),
                        can_undo: false,
                    });
                    cx.notify();
                    return;
                }
            }
        }
        if let Err(err) = self
            .core
            .switch_session_agent(&session_id, kind, target_profile.as_ref())
        {
            self.fm.toast = Some(ToastNotice {
                message: format!("切换 Agent 失败：{}", err.message),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        if let Some(old_session_id) = self.live_sessions.remove(&tab_key) {
            self.runtime.stop_session(&old_session_id);
            self.session_to_tab.remove(&old_session_id);
        }
        let mut synced_telemetry = None;
        if let Some(thread) = self.fm.chat_threads.get_mut(&tab_key) {
            thread.set_agent_label(agent_key);
            thread.is_live = false;
            thread.is_streaming = false;
            thread.live_phase = crate::fm_state::LivePhase::Idle;
            thread.live_status_hint.clear();
            thread.stream_started_at = None;
            thread.external_session_id = None;
            thread.pending_resume = false;
            thread.pending_approvals.clear();
            thread.last_error = None;
            thread.missing_cli = None;
            thread.prompt_suggestion = None;
            thread.model_catalog.clear();
            thread.config_model = None;
            thread.config_permission = None;
            thread.fast_mode_state = None;
            thread.claude_code_version = None;
            thread.telemetry.live_model = None;
            synced_telemetry = Some(thread.telemetry.clone());
        }
        if let Some(telemetry) = synced_telemetry {
            self.fm
                .telemetry_snapshots
                .insert(tab_key.clone(), telemetry);
        }
        self.fm.set_session_launch_snapshot(
            &tab_key,
            crate::fm_state::SessionLaunchSnapshot {
                profile_id: None,
                model: None,
                permission: Some(PermissionMode::Manual),
                effort: None,
                fast_mode: Some(false),
                ultracode: Some(false),
                fork_session: false,
            },
        );
        let active_idx = self
            .fm
            .active_tab_idx
            .min(self.fm.tabs.len().saturating_sub(1));
        if let Some(tab) = self.fm.tabs.get_mut(active_idx) {
            tab.agent = Some(agent_key.to_owned());
        }
        for project in &mut self.fm.host_projects {
            for session in &mut project.sessions {
                if session.db_session_id.as_ref() == Some(&session_id) {
                    session.agent = match kind {
                        AgentKind::Claude => "Claude Code",
                        AgentKind::Codex => "Codex",
                        AgentKind::Pi => "Pi",
                    }
                    .to_owned();
                }
            }
        }
        self.fm
            .pending_agent_handoff
            .insert(tab_key, old_label.clone());
        self.fm.model_menu_highlight = None;
        self.fm.model_menu_query.clear();
        self.fm.toast = Some(ToastNotice {
            message: format!("已将会话切换到 {agent_key}，保留现有对话并继承上下文"),
            can_undo: false,
        });
        cx.notify();
    }

    /// 请求停止指定运行中的子 Agent 任务。
    pub(crate) fn stop_subagent(&mut self, tab_key: &str, task_id: &str, cx: &mut Context<Self>) {
        let Some(sid) = self.live_sessions.get(tab_key).cloned() else {
            self.fm.toast = Some(ToastNotice {
                message: "当前会话未运行，无法停止子任务".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        let message = match self.runtime.send_command(
            &sid,
            AgentCommand::StopSubagent {
                session_id: sid.clone(),
                task_id: task_id.to_owned(),
            },
        ) {
            Ok(()) => format!("已请求停止子任务：{task_id}"),
            Err(err) => format!("停止子任务失败：{}", err.message),
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }

    /// 模型弹窗键盘 `Enter`：将高亮模型应用到当前会话或新会话草稿并关闭弹窗。
    pub(crate) fn apply_model_menu_choice(
        &mut self,
        info: &arcpi_contract::AgentModelInfo,
        cx: &mut Context<Self>,
    ) {
        let is_chat = self.fm.active_tab().kind == crate::fm_state::TabKind::Workspace
            && self.fm.active_tab().agent.is_some();
        if is_chat {
            let key = self.fm.active_tab().chat_key().to_owned();
            self.switch_active_chat_model(&key, &info.value, cx);
        } else {
            self.fm.new_chat.model_name = info.value.clone();
            self.fm.new_chat.model_explicit = true;
            self.fm.new_chat.effort =
                crate::new_chat_popovers::clamp_effort_to_info(info, self.fm.new_chat.effort);
            self.fm.onboarding.explored_model_or_panel = true;
            self.persist_ui_state_if_dirty();
        }
        self.fm.overlay = None;
        self.fm.menu_anchor = None;
        self.fm.model_menu_highlight = None;
        self.fm.model_menu_query.clear();
        cx.notify();
    }

    /// 在活跃会话中切换模型：若子进程存活则实时下发 `set_model`，并按新模型能力校正 effort。
    pub(crate) fn switch_active_chat_model(
        &mut self,
        tab_key: &str,
        model_name: &str,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        let thread = self.fm.chat_threads.get(tab_key);
        let catalog = thread
            .map(|thread| thread.model_catalog.clone())
            .filter(|models| !models.is_empty())
            .unwrap_or_else(|| {
                let label = thread
                    .map(|thread| thread.agent_label.to_ascii_lowercase())
                    .unwrap_or_default();
                if label.contains("codex") {
                    self.fm.codex_models.clone()
                } else if label.contains("pi") {
                    self.fm.pi_models.clone()
                } else {
                    self.fm.claude_models.clone()
                }
            });
        let agent_key = thread
            .map(|thread| {
                let lower = thread.agent_label.to_ascii_lowercase();
                if lower.contains("codex") {
                    "Codex"
                } else if lower.contains("pi") {
                    "Pi"
                } else {
                    "Claude"
                }
            })
            .unwrap_or("Claude");
        let adjusted_effort = super::commands::adjusted_effort_for_model(
            &catalog,
            model_name,
            snap.effort.as_deref(),
        );
        snap.model = Some(model_name.to_owned());
        if adjusted_effort != snap.effort {
            snap.effort = adjusted_effort.clone();
        }
        self.fm.set_session_launch_snapshot(tab_key, snap);
        self.fm.onboarding.explored_model_or_panel = true;
        self.fm.new_chat.agent = agent_key.to_owned();
        self.fm.new_chat.model_name = model_name.to_owned();
        self.fm.new_chat.model_explicit = !model_name.eq_ignore_ascii_case("default");
        if let Some(level) = adjusted_effort
            .as_deref()
            .and_then(crate::fm_state::EffortLevel::from_cli)
        {
            self.fm.new_chat.effort = level;
        }

        let live_sid = self.live_sessions.get(tab_key).cloned();
        let mut live_sent = false;
        let mut send_error: Option<String> = None;
        if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetModel {
                session_id: sid.clone(),
                model: Some(model_name.to_owned()),
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => {
                    live_sent = true;
                    if let Some(effort) = adjusted_effort {
                        let effort_cmd = AgentCommand::SetEffort {
                            session_id: sid.clone(),
                            effort: Some(effort),
                        };
                        if let Err(err) = self.runtime.send_command(&sid, effort_cmd) {
                            send_error = Some(err.message);
                        }
                    }
                }
                Err(err) => send_error = Some(err.message),
            }
        }
        if !live_sent {
            if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
                thread.config_model = Some(model_name.to_owned());
                thread.telemetry.live_model = Some(model_name.to_owned());
                self.fm
                    .telemetry_snapshots
                    .insert(tab_key.to_owned(), thread.telemetry.clone());
            }
        }
        let message = if let Some(err) = send_error {
            format!("模型切换失败：{err}")
        } else if live_sent {
            format!("已向活跃会话发送模型切换请求（{model_name}），等待 Agent 确认")
        } else {
            format!("已将本会话模型设为 {model_name}（下次启动/新会话生效）")
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn switch_active_effort(
        &mut self,
        tab_key: &str,
        effort: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.effort = effort.clone();
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetEffort {
                session_id: sid.clone(),
                effort: effort.clone(),
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Effort 切换请求（{}），等待 Agent 确认",
                    effort.as_deref().unwrap_or("default")
                ),
                Err(err) => format!("Effort 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Effort 已设为 {}（下次启动/新会话生效）",
                effort.as_deref().unwrap_or("default")
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn switch_active_fast_mode(
        &mut self,
        tab_key: &str,
        fast: bool,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.fast_mode = Some(fast);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetFastMode {
                session_id: sid.clone(),
                fast,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Fast mode 切换请求（{}），等待 Agent 确认",
                    if fast { "开启" } else { "关闭" }
                ),
                Err(err) => format!("Fast mode 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Fast mode 已{}（下次启动/新会话生效）",
                if fast { "开启" } else { "关闭" }
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn switch_active_ultracode(
        &mut self,
        tab_key: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let mut snap = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        snap.ultracode = Some(enabled);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetUltracode {
                session_id: sid.clone(),
                enabled,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送 Ultracode 切换请求（{}），等待 Agent 确认",
                    if enabled { "开启" } else { "关闭" }
                ),
                Err(err) => format!("Ultracode 切换失败：{}", err.message),
            }
        } else {
            format!(
                "Ultracode 已{}（下次启动/新会话生效）",
                if enabled { "开启" } else { "关闭" }
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        self.persist_ui_state_if_dirty();
        cx.notify();
    }

    pub(crate) fn switch_active_permission_mode(
        &mut self,
        tab_key: &str,
        mode: PermissionMode,
        cx: &mut Context<Self>,
    ) {
        let previous_snapshot = self
            .fm
            .launch_snapshots
            .get(tab_key)
            .cloned()
            .unwrap_or_default();
        let previous_config = self
            .fm
            .chat_threads
            .get(tab_key)
            .and_then(|thread| thread.config_permission);
        let mut snap = previous_snapshot.clone();
        snap.permission = Some(mode);
        self.fm.set_session_launch_snapshot(tab_key, snap);
        if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
            thread.config_permission = Some(mode);
        }
        let live_sid = self.live_sessions.get(tab_key).cloned();
        let message = if let Some(sid) = live_sid {
            let cmd = AgentCommand::SetPermissionMode {
                session_id: sid.clone(),
                mode,
            };
            match self.runtime.send_command(&sid, cmd) {
                Ok(()) => format!(
                    "已向活跃会话发送权限模式切换请求（{}），等待 Agent 确认",
                    crate::fm_state::permission_mode_label(mode)
                ),
                Err(err) => {
                    // 回滚 UI 显示与启动快照，避免声称的模式与实际门控不一致。
                    self.fm
                        .set_session_launch_snapshot(tab_key, previous_snapshot);
                    if let Some(thread) = self.fm.chat_threads.get_mut(tab_key) {
                        thread.config_permission = previous_config;
                    }
                    format!("权限模式切换失败：{}", err.message)
                }
            }
        } else {
            format!(
                "权限模式已设为 {}（下次启动/新会话生效）",
                crate::fm_state::permission_mode_label(mode)
            )
        };
        self.fm.toast = Some(ToastNotice {
            message,
            can_undo: false,
        });
        cx.notify();
    }
}
