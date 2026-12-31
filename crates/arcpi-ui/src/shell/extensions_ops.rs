//! `shell.rs` 拆分模块：extensions_ops（MCP & Skills 管理操作与弹窗渲染，ADR-027）。

use arcpi_contract::{
    DiscoveredMcpServer, ExtensionAgentTarget, ManagedMcpServer, McpConnectorPreset,
    McpTargetScope, McpTransport, RegistryMcpEntry,
};
use std::path::Path;

use super::*;
use crate::extensions_state::{
    cycle_target_scope, ConnectorInstallModalState, ExtensionsSubTab, McpEditorModalState,
    McpImportJsonModalState, NewSkillModalState,
};

impl ArcPiShell {
    /// 打开独立的「拓展」页面并切换到指定子标签。
    pub(crate) fn open_extensions_settings(
        &mut self,
        tab: ExtensionsSubTab,
        cx: &mut Context<Self>,
    ) {
        self.fm.onboarding.explored_extensions_or_remote = true;
        self.fm.navigate_current("拓展");
        self.fm.settings.extensions.active_tab = tab;
        self.fm.settings.extensions.confirm_delete = None;
        self.refresh_extensions_overview(cx);
    }

    /// 重新扫描本机 MCP & Skills 托管库、外部发现源与 Agent 同步状态。
    pub(crate) fn refresh_extensions_overview(&mut self, cx: &mut Context<Self>) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        let project_cwd = self.fm.active_project_path().map(PathBuf::from);
        let project_ref = project_cwd.as_deref();

        let mut errs = Vec::new();
        match arcpi_core::load_mcp_overview(&ext_root, &home_dir, project_ref) {
            Ok(overview) => {
                self.runtime.mcp_oauth_sync_servers(&overview.servers);
                self.fm.settings.extensions.mcp_oauth_states = self.runtime.mcp_oauth_statuses();
                self.fm.settings.extensions.mcp = overview;
            }
            Err(err) => errs.push(format!("MCP 加载失败：{}", err.message)),
        }
        match arcpi_core::load_skill_overview(&ext_root, &home_dir, project_ref) {
            Ok(overview) => self.fm.settings.extensions.skills = overview,
            Err(err) => errs.push(format!("Skills 加载失败：{}", err.message)),
        }
        self.fm.settings.extensions.project_mcp =
            project_ref.and_then(
                |cwd| match arcpi_core::load_project_mcp_report(&ext_root, cwd) {
                    Ok(report) => report,
                    Err(err) => {
                        errs.push(format!("项目 .mcp.json 读取失败：{}", err.message));
                        None
                    }
                },
            );
        self.fm.settings.extensions.loaded = true;
        self.fm.settings.extensions.last_error = if errs.is_empty() {
            None
        } else {
            Some(errs.join("；"))
        };
        cx.notify();
    }

    /// 按当前本地 OAuth 代理覆盖映射重新同步所有已启用的 Agent CLI 配置。
    pub(crate) fn sync_mcp_agents_with_proxy(&mut self, cx: &mut Context<Self>) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.refresh_extensions_overview(cx);
    }

    /// 发起托管 HTTP MCP 服务的标准 OAuth 2.1 浏览器登录。
    pub(crate) fn start_mcp_oauth_login(&mut self, srv: &ManagedMcpServer, cx: &mut Context<Self>) {
        let McpTransport::Http { url, headers } = &srv.transport else {
            return;
        };
        self.runtime
            .mcp_oauth_sync_servers(&self.fm.settings.extensions.mcp.servers);
        self.runtime
            .mcp_oauth_connect_async(&srv.id, &srv.name, url, headers.clone());
        self.fm.toast = Some(ToastNotice {
            message: format!("正在为「{}」探测 OAuth 并拉起浏览器授权…", srv.name),
            can_undo: false,
        });
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    pub(crate) fn reopen_mcp_oauth_browser(&mut self, server_id: &str, cx: &mut Context<Self>) {
        self.runtime.mcp_oauth_reopen_browser(server_id);
        cx.notify();
    }

    pub(crate) fn cancel_mcp_oauth_login(&mut self, server_id: &str, cx: &mut Context<Self>) {
        self.runtime.mcp_oauth_cancel(server_id);
        self.fm.settings.extensions.mcp_oauth_states = self.runtime.mcp_oauth_statuses();
        cx.notify();
    }

    pub(crate) fn disconnect_mcp_oauth(&mut self, server_id: &str, cx: &mut Context<Self>) {
        self.runtime.mcp_oauth_disconnect(server_id);
        self.fm.settings.extensions.mcp_oauth_states = self.runtime.mcp_oauth_statuses();
        self.sync_mcp_agents_with_proxy(cx);
        self.fm.toast = Some(ToastNotice {
            message: "已断开 OAuth 连接并移除加密令牌".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    /// 触发指定托管 MCP 服务的异步连接探活（`initialize` + `tools/list`）。
    pub(crate) fn probe_mcp_server_now(&mut self, srv: &ManagedMcpServer, cx: &mut Context<Self>) {
        self.fm
            .settings
            .extensions
            .probing_mcp_ids
            .insert(srv.id.clone());
        self.runtime
            .probe_mcp_server_async(&srv.id, srv.transport.clone());
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    /// 记录当前项目 `.mcp.json` 单条服务的允许/跳过审批（按内容摘要绑定）。
    pub(crate) fn decide_project_mcp(
        &mut self,
        name: &str,
        digest: &str,
        allowed: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(cwd) = self.fm.active_project_path().map(PathBuf::from) else {
            return;
        };
        let ext_root = arcpi_core::default_extensions_root();
        match arcpi_core::set_project_mcp_decision(&ext_root, &cwd, name, digest, allowed) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: if allowed {
                        format!("已允许项目 MCP「{name}」")
                    } else {
                        format!("已跳过项目 MCP「{name}」")
                    },
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    /// 重置当前项目的全部 `.mcp.json` 审批记录。
    pub(crate) fn reset_project_mcp(&mut self, cx: &mut Context<Self>) {
        let Some(cwd) = self.fm.active_project_path().map(PathBuf::from) else {
            return;
        };
        let ext_root = arcpi_core::default_extensions_root();
        match arcpi_core::reset_project_mcp_decisions(&ext_root, &cwd) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: "已重置当前项目 .mcp.json 审批记录".to_owned(),
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub(crate) fn open_mcp_editor_modal(
        &mut self,
        existing: Option<ManagedMcpServer>,
        cx: &mut Context<Self>,
    ) {
        self.fm.settings.extensions.connector_search_focused = false;
        let state = match existing {
            Some(srv) => McpEditorModalState::from_existing(&srv),
            None => McpEditorModalState::new_stdio(),
        };
        self.fm.overlay = Some(FmOverlay::McpEditorModal(Box::new(state)));
        cx.notify();
    }

    pub(crate) fn search_mcp_registry_now(&mut self, cx: &mut Context<Self>) {
        let query = self
            .fm
            .settings
            .extensions
            .connector_search
            .value
            .trim()
            .to_owned();
        if query.chars().count() < 3 {
            self.fm.settings.extensions.registry_loading = false;
            self.fm.settings.extensions.registry_error =
                Some("请输入至少 3 个字符后再搜索官方 MCP Registry".to_owned());
            cx.notify();
            return;
        }
        let ext = &mut self.fm.settings.extensions;
        ext.registry_loading = true;
        ext.registry_last_query = query.clone();
        ext.registry_error = None;
        self.runtime.search_mcp_registry_async(&query);
        self.ensure_runtime_poller(cx);
        cx.notify();
    }

    pub(crate) fn open_connector_install_modal(
        &mut self,
        preset: &'static McpConnectorPreset,
        cx: &mut Context<Self>,
    ) {
        self.fm.settings.extensions.connector_search_focused = false;
        let state = ConnectorInstallModalState::from_preset(
            preset,
            &self.fm.settings.extensions.mcp.servers,
        );
        self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(Box::new(state)));
        cx.notify();
    }

    pub(crate) fn open_registry_install_modal(
        &mut self,
        entry: RegistryMcpEntry,
        cx: &mut Context<Self>,
    ) {
        self.fm.settings.extensions.connector_search_focused = false;
        let state = ConnectorInstallModalState::from_registry(
            entry,
            &self.fm.settings.extensions.mcp.servers,
        );
        self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(Box::new(state)));
        cx.notify();
    }

    pub(crate) fn submit_connector_install_modal(&mut self, cx: &mut Context<Self>) {
        let Some(FmOverlay::McpConnectorInstallModal(mut state)) = self.fm.overlay.take() else {
            return;
        };
        let should_probe = state.probe_after_install;
        let should_oauth = state.oauth_after_install;
        let title = state.title().to_owned();
        let srv = match state.build_server() {
            Ok(s) => s,
            Err(msg) => {
                state.error = Some(msg);
                self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(state));
                cx.notify();
                return;
            }
        };
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        let saved = match arcpi_core::upsert_managed_mcp(&ext_root, srv) {
            Ok(s) => s,
            Err(err) => {
                state.error = Some(err.message);
                self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(state));
                cx.notify();
                return;
            }
        };
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.fm.toast = Some(ToastNotice {
            message: format!("已添加连接器「{title}」（{}）并同步", saved.name),
            can_undo: false,
        });
        self.refresh_extensions_overview(cx);
        let has_auth_header = matches!(
            &saved.transport,
            McpTransport::Http { headers, .. }
                if headers.keys().any(|k| k.eq_ignore_ascii_case("authorization"))
        );
        if should_oauth && matches!(&saved.transport, McpTransport::Http { .. }) && !has_auth_header
        {
            self.start_mcp_oauth_login(&saved, cx);
        } else if should_probe {
            self.probe_mcp_server_now(&saved, cx);
        }
    }

    pub(crate) fn open_mcp_import_json_modal(&mut self, cx: &mut Context<Self>) {
        self.fm.overlay = Some(FmOverlay::McpImportJsonModal(
            McpImportJsonModalState::default(),
        ));
        cx.notify();
    }

    pub(crate) fn open_new_skill_modal(&mut self, cx: &mut Context<Self>) {
        self.fm.overlay = Some(FmOverlay::NewSkillModal(NewSkillModalState::default()));
        cx.notify();
    }

    pub(crate) fn save_mcp_editor_modal(&mut self, cx: &mut Context<Self>) {
        let Some(FmOverlay::McpEditorModal(mut state)) = self.fm.overlay.take() else {
            return;
        };
        let srv = match state.build_server() {
            Ok(s) => s,
            Err(msg) => {
                state.error = Some(msg);
                self.fm.overlay = Some(FmOverlay::McpEditorModal(state));
                cx.notify();
                return;
            }
        };
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        if let Err(err) = arcpi_core::upsert_managed_mcp(&ext_root, srv.clone()) {
            state.error = Some(err.message);
            self.fm.overlay = Some(FmOverlay::McpEditorModal(state));
            cx.notify();
            return;
        }
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.fm.toast = Some(ToastNotice {
            message: format!("已保存 MCP 服务「{}」", srv.name),
            can_undo: false,
        });
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn submit_mcp_import_json_modal(&mut self, cx: &mut Context<Self>) {
        let Some(FmOverlay::McpImportJsonModal(mut state)) = self.fm.overlay.take() else {
            return;
        };
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        match arcpi_core::import_mcp_from_json(&ext_root, &state.json_input.value, "JSON 导入") {
            Ok(items) => {
                let overrides = self.runtime.mcp_proxy_overrides();
                let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
                    &ext_root, &home_dir, &overrides,
                );
                self.fm.toast = Some(ToastNotice {
                    message: format!("已导入 {} 个 MCP 服务", items.len()),
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                state.error = Some(err.message);
                self.fm.overlay = Some(FmOverlay::McpImportJsonModal(state));
                cx.notify();
            }
        }
    }

    pub(crate) fn import_discovered_mcp_item(
        &mut self,
        item: &DiscoveredMcpServer,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        match arcpi_core::import_discovered_mcp(&ext_root, item) {
            Ok(saved) => {
                let overrides = self.runtime.mcp_proxy_overrides();
                let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
                    &ext_root, &home_dir, &overrides,
                );
                self.fm.toast = Some(ToastNotice {
                    message: format!("已从 {} 导入「{}」", item.source_app, saved.name),
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub(crate) fn toggle_managed_mcp_enabled(
        &mut self,
        id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        if let Err(err) = arcpi_core::set_managed_mcp_enabled(&ext_root, id, enabled) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn update_managed_mcp_scope(
        &mut self,
        id: &str,
        scope: McpTargetScope,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        if let Err(err) = arcpi_core::set_managed_mcp_scope(&ext_root, id, scope) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn delete_managed_mcp_by_id(&mut self, id: &str, cx: &mut Context<Self>) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        self.fm.settings.extensions.confirm_delete = None;
        self.runtime.mcp_oauth_disconnect(id);
        if let Err(err) = arcpi_core::delete_managed_mcp(&ext_root, id) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let overrides = self.runtime.mcp_proxy_overrides();
        let _ = arcpi_core::sync_all_enabled_mcp_agents_with_overrides(
            &ext_root, &home_dir, &overrides,
        );
        self.fm.toast = Some(ToastNotice {
            message: "已删除托管 MCP 服务".to_owned(),
            can_undo: false,
        });
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn toggle_agent_mcp_sync(
        &mut self,
        agent: ExtensionAgentTarget,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        let overrides = self.runtime.mcp_proxy_overrides();
        match arcpi_core::set_agent_mcp_sync_with_overrides(
            &ext_root, &home_dir, agent, enabled, &overrides,
        ) {
            Ok(st) => {
                let msg = if let Some(err) = st.last_error {
                    format!("{} MCP 同步失败：{err}", agent.label())
                } else if enabled {
                    format!(
                        "已开启 {} MCP 同步（{} 项）",
                        agent.label(),
                        st.synced_names.len()
                    )
                } else {
                    format!("已关闭 {} MCP 同步", agent.label())
                };
                self.fm.toast = Some(ToastNotice {
                    message: msg,
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub(crate) fn save_new_skill_modal(&mut self, cx: &mut Context<Self>) {
        let Some(FmOverlay::NewSkillModal(mut state)) = self.fm.overlay.take() else {
            return;
        };
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        match arcpi_core::create_blank_skill(
            &ext_root,
            state.name.value.trim(),
            state.description.value.trim(),
        ) {
            Ok(skill) => {
                let _ = arcpi_core::sync_all_enabled_skill_agents(&ext_root, &home_dir);
                self.fm.toast = Some(ToastNotice {
                    message: format!("已创建 Skill「{}」", skill.name),
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                state.error = Some(err.message);
                self.fm.overlay = Some(FmOverlay::NewSkillModal(state));
                cx.notify();
            }
        }
    }

    pub(crate) fn pick_and_import_skill_dir(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("选择包含 SKILL.md 的 Skill 文件夹".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                let dir_str = dir.to_string_lossy().into_owned();
                shell.import_discovered_skill_dir(&dir_str, "本地文件夹", cx);
            });
        })
        .detach();
    }

    pub(crate) fn import_discovered_skill_dir(
        &mut self,
        dir_path: &str,
        source_app: &str,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        match arcpi_core::import_skill_from_dir(&ext_root, Path::new(dir_path), source_app) {
            Ok(skill) => {
                let _ = arcpi_core::sync_all_enabled_skill_agents(&ext_root, &home_dir);
                self.fm.toast = Some(ToastNotice {
                    message: format!("已导入 Skill「{}」", skill.name),
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    pub(crate) fn toggle_managed_skill_enabled(
        &mut self,
        id: &str,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        if let Err(err) = arcpi_core::set_managed_skill_enabled(&ext_root, id, enabled) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let _ = arcpi_core::sync_all_enabled_skill_agents(&ext_root, &home_dir);
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn update_managed_skill_scope(
        &mut self,
        id: &str,
        scope: McpTargetScope,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        if let Err(err) = arcpi_core::set_managed_skill_scope(&ext_root, id, scope) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let _ = arcpi_core::sync_all_enabled_skill_agents(&ext_root, &home_dir);
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn delete_managed_skill_by_id(&mut self, id: &str, cx: &mut Context<Self>) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        self.fm.settings.extensions.confirm_delete = None;
        if let Err(err) = arcpi_core::delete_managed_skill(&ext_root, id) {
            self.fm.settings.extensions.last_error = Some(err.message);
            cx.notify();
            return;
        }
        let _ = arcpi_core::sync_all_enabled_skill_agents(&ext_root, &home_dir);
        self.fm.toast = Some(ToastNotice {
            message: "已删除托管 Skill".to_owned(),
            can_undo: false,
        });
        self.refresh_extensions_overview(cx);
    }

    pub(crate) fn toggle_agent_skill_sync(
        &mut self,
        agent: ExtensionAgentTarget,
        enabled: bool,
        cx: &mut Context<Self>,
    ) {
        let ext_root = arcpi_core::default_extensions_root();
        let home_dir = arcpi_core::default_home_dir();
        match arcpi_core::set_agent_skill_sync(&ext_root, &home_dir, agent, enabled) {
            Ok(st) => {
                let msg = if let Some(err) = st.last_error {
                    format!("{} Skills 同步失败：{err}", agent.label())
                } else if enabled {
                    format!(
                        "已开启 {} Skills 同步（{} 项）",
                        agent.label(),
                        st.synced_names.len()
                    )
                } else {
                    format!("已关闭 {} Skills 同步", agent.label())
                };
                self.fm.toast = Some(ToastNotice {
                    message: msg,
                    can_undo: false,
                });
                self.refresh_extensions_overview(cx);
            }
            Err(err) => {
                self.fm.settings.extensions.last_error = Some(err.message);
                cx.notify();
            }
        }
    }

    /// 处理拓展相关弹窗的键盘输入（返回 `true` 表示事件已被消费）。
    pub(super) fn handle_extensions_modal_key(
        &mut self,
        key: &str,
        shift: bool,
        ctrl: bool,
        alt: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if matches!(self.fm.overlay, Some(FmOverlay::McpEditorModal(_))) {
            if let Some(FmOverlay::McpEditorModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" && !shift {
                    self.fm.overlay = Some(FmOverlay::McpEditorModal(state));
                    self.save_mcp_editor_modal(cx);
                    return true;
                }
                if key == "tab" {
                    let count = state.field_count();
                    state.focus = if shift {
                        (state.focus + count - 1) % count
                    } else {
                        (state.focus + 1) % count
                    };
                } else {
                    Self::handle_text_key(
                        state.active_field_mut(),
                        key,
                        shift,
                        ctrl,
                        alt,
                        window,
                        cx,
                    );
                    state.error = None;
                }
                self.fm.overlay = Some(FmOverlay::McpEditorModal(state));
                cx.notify();
                return true;
            }
        }
        if matches!(
            self.fm.overlay,
            Some(FmOverlay::McpConnectorInstallModal(_))
        ) {
            if let Some(FmOverlay::McpConnectorInstallModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" && !shift {
                    self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(state));
                    self.submit_connector_install_modal(cx);
                    return true;
                }
                if key == "tab" {
                    let count = state.field_count();
                    state.focus = if shift {
                        (state.focus + count - 1) % count
                    } else {
                        (state.focus + 1) % count
                    };
                } else {
                    Self::handle_text_key(
                        state.active_field_mut(),
                        key,
                        shift,
                        ctrl,
                        alt,
                        window,
                        cx,
                    );
                    state.error = None;
                }
                self.fm.overlay = Some(FmOverlay::McpConnectorInstallModal(state));
                cx.notify();
                return true;
            }
        }
        if matches!(self.fm.overlay, Some(FmOverlay::McpImportJsonModal(_))) {
            if let Some(FmOverlay::McpImportJsonModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" && ctrl {
                    self.fm.overlay = Some(FmOverlay::McpImportJsonModal(state));
                    self.submit_mcp_import_json_modal(cx);
                    return true;
                }
                Self::handle_text_key(&mut state.json_input, key, shift, ctrl, alt, window, cx);
                state.error = None;
                self.fm.overlay = Some(FmOverlay::McpImportJsonModal(state));
                cx.notify();
                return true;
            }
        }
        if matches!(self.fm.overlay, Some(FmOverlay::NewSkillModal(_))) {
            if let Some(FmOverlay::NewSkillModal(mut state)) = self.fm.overlay.take() {
                if key == "escape" {
                    cx.notify();
                    return true;
                }
                if key == "enter" && !shift {
                    self.fm.overlay = Some(FmOverlay::NewSkillModal(state));
                    self.save_new_skill_modal(cx);
                    return true;
                }
                if key == "tab" {
                    state.focus = (state.focus + 1) % 2;
                } else {
                    Self::handle_text_key(
                        state.active_field_mut(),
                        key,
                        shift,
                        ctrl,
                        alt,
                        window,
                        cx,
                    );
                    state.error = None;
                }
                self.fm.overlay = Some(FmOverlay::NewSkillModal(state));
                cx.notify();
                return true;
            }
        }
        false
    }

    pub(super) fn render_mcp_editor_modal(
        &self,
        state: &McpEditorModalState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = if state.id.is_empty() {
            "新增 MCP 服务"
        } else {
            "编辑 MCP 服务"
        };
        let mut el = dialog_surface(DIALOG_W_WIDE, palette)
            .p(px(S_20))
            .gap(px(S_12))
            .child(
                div()
                    .text_size(px(FS_15))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child(title),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .child(
                        button(
                            "ext-dlg-type-stdio",
                            "stdio（本地命令）",
                            None,
                            if !state.is_http {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Standard
                            },
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(FmOverlay::McpEditorModal(st)) = &mut this.fm.overlay {
                                st.is_http = false;
                                st.focus = st.focus.min(3);
                                st.error = None;
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "ext-dlg-type-http",
                            "http（远程 URL）",
                            None,
                            if state.is_http {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Standard
                            },
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(FmOverlay::McpEditorModal(st)) = &mut this.fm.overlay {
                                st.is_http = true;
                                st.focus = st.focus.min(2);
                                st.error = None;
                            }
                            cx.notify();
                        })),
                    ),
            )
            .child(ext_field_row(
                ("ext-mcp-f0", 0, "服务名称"),
                &state.name,
                state.focus,
                palette,
                window,
                cx,
            ));

        if state.is_http {
            el = el
                .child(ext_field_row(
                    ("ext-mcp-f1", 1, "远程 URL"),
                    &state.url,
                    state.focus,
                    palette,
                    window,
                    cx,
                ))
                .child(ext_field_row(
                    (
                        "ext-mcp-f2",
                        2,
                        "请求头（KEY=VALUE，分号分隔；推荐 Bearer ${TOKEN}）",
                    ),
                    &state.headers_text,
                    state.focus,
                    palette,
                    window,
                    cx,
                ));
        } else {
            el = el
                .child(ext_field_row(
                    ("ext-mcp-f1", 1, "启动命令（command）"),
                    &state.command,
                    state.focus,
                    palette,
                    window,
                    cx,
                ))
                .child(ext_field_row(
                    ("ext-mcp-f2", 2, "参数（args，空格分隔）"),
                    &state.args,
                    state.focus,
                    palette,
                    window,
                    cx,
                ))
                .child(ext_field_row(
                    (
                        "ext-mcp-f3",
                        3,
                        "环境变量（KEY=VALUE，分号分隔；推荐 ${ENV_VAR}）",
                    ),
                    &state.env_text,
                    state.focus,
                    palette,
                    window,
                    cx,
                ));
        }

        el.when_some(state.error.clone(), |el, msg| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(S_8))
                .child(
                    button(
                        "ext-mcp-dlg-cancel",
                        "取消",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Regular,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.overlay = None;
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "ext-mcp-dlg-save",
                        "保存",
                        None,
                        ButtonVariant::Primary,
                        ButtonSize::Regular,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.save_mcp_editor_modal(cx);
                    })),
                ),
        )
        .into_any_element()
    }

    pub(super) fn render_connector_install_modal(
        &self,
        state: &ConnectorInstallModalState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let next_scope = cycle_target_scope(&state.scope);
        let probe_on = state.probe_after_install;
        let oauth_on = state.oauth_after_install;
        let auth_kind = state.auth_kind();
        let auth_note = state.auth_note();
        let submit_label = if auth_kind.is_remote() {
            "连接并同步"
        } else {
            "安装并同步"
        };
        let transport_summary = state.transport_summary();
        let badge = match state.curated_preset() {
            Some(preset) => {
                crate::extensions_connectors::render_connector_brand_badge(preset, 40.0, palette)
            }
            None => crate::extensions_connectors::render_registry_brand_badge(
                auth_kind.is_remote(),
                40.0,
                palette,
            ),
        };

        let mut el = dialog_surface(DIALOG_W_WIDE, palette)
            .p(px(S_20))
            .gap(px(S_12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_12))
                    .child(badge)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(
                                        div()
                                            .text_size(px(FS_15))
                                            .font_weight(FW_STRONG)
                                            .text_color(palette.text())
                                            .truncate()
                                            .child(state.title().to_owned()),
                                    )
                                    .when(state.official(), |el| {
                                        el.child(icon(
                                            LucideIcon::SquareCheck,
                                            12.0,
                                            palette.warning,
                                        ))
                                    })
                                    .child(
                                        div()
                                            .text_size(px(FS_12))
                                            .text_color(palette.text_subtle())
                                            .child(state.publisher().to_owned()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_size(px(FS_12))
                                    .text_color(palette.text_subtle())
                                    .truncate()
                                    .child(format!(
                                        "{} · {transport_summary}",
                                        auth_kind.badge_label()
                                    )),
                            ),
                    ),
            )
            .when(!auth_note.is_empty(), |el| {
                el.child(
                    div()
                        .w_full()
                        .px(px(S_12))
                        .py(px(S_8))
                        .rounded(px(R_8))
                        .bg(palette.wash())
                        .border_1()
                        .border_color(palette.line())
                        .flex()
                        .items_start()
                        .gap(px(S_8))
                        .child(icon(LucideIcon::Info, 13.0, palette.text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child(auth_note),
                        ),
                )
            })
            .child(ext_field_row(
                ("ext-conn-f0", 0, "托管服务名称（Agent 配置键名）"),
                &state.name,
                state.focus,
                palette,
                window,
                cx,
            ));

        for (idx, (spec, field)) in state.inputs.iter().enumerate() {
            let focus_idx = idx + 1;
            let row_id = format!("ext-conn-f{focus_idx}");
            let label = if spec.required {
                format!("{} *（{}）", spec.label, spec.key)
            } else {
                format!("{}（{}）", spec.label, spec.key)
            };
            let boxed = field.render_box_with_id(
                SharedString::from(row_id),
                Some(focus_idx),
                spec.placeholder.clone(),
                palette,
                state.focus == focus_idx,
                window,
                cx,
            );
            el = el.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(
                        div()
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .child(label),
                    )
                    .child(boxed)
                    .when(!spec.hint.is_empty(), |el| {
                        el.child(
                            div()
                                .text_size(px(crate::theme::FS_11))
                                .text_color(palette.text_subtle())
                                .child(spec.hint.clone()),
                        )
                    }),
            );
        }

        el.child(
            div()
                .w_full()
                .pt(px(S_4))
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(S_8))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child("生效范围："),
                        )
                        .child(
                            button(
                                "ext-conn-dlg-scope",
                                state.scope.summary_label(),
                                None,
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(FmOverlay::McpConnectorInstallModal(st)) =
                                        &mut this.fm.overlay
                                    {
                                        st.scope = next_scope.clone();
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                )
                .when(
                    auth_kind == arcpi_contract::ConnectorAuthKind::RemoteOAuth,
                    |el| {
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(S_8))
                                .child(
                                    div()
                                        .text_size(px(FS_12))
                                        .text_color(palette.text_muted())
                                        .child("立即 OAuth 登录"),
                                )
                                .child(
                                    crate::settings_page::switch(
                                        "ext-conn-dlg-oauth",
                                        "添加后立即浏览器 OAuth 登录",
                                        oauth_on,
                                        palette,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            if let Some(FmOverlay::McpConnectorInstallModal(st)) =
                                                &mut this.fm.overlay
                                            {
                                                st.oauth_after_install = !oauth_on;
                                            }
                                            cx.notify();
                                        },
                                    )),
                                ),
                        )
                    },
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_8))
                        .child(
                            div()
                                .text_size(px(FS_12))
                                .text_color(palette.text_muted())
                                .child("添加后立即探测"),
                        )
                        .child(
                            crate::settings_page::switch(
                                "ext-conn-dlg-probe",
                                "添加后立即探测",
                                probe_on,
                                palette,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(FmOverlay::McpConnectorInstallModal(st)) =
                                        &mut this.fm.overlay
                                    {
                                        st.probe_after_install = !probe_on;
                                    }
                                    cx.notify();
                                },
                            )),
                        ),
                ),
        )
        .when_some(state.error.clone(), |el, msg| {
            el.child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.danger)
                    .child(msg),
            )
        })
        .child(
            div()
                .flex()
                .justify_end()
                .gap(px(S_8))
                .child(
                    button(
                        "ext-conn-dlg-cancel",
                        "取消",
                        None,
                        ButtonVariant::Standard,
                        ButtonSize::Regular,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.overlay = None;
                        cx.notify();
                    })),
                )
                .child(
                    button(
                        "ext-conn-dlg-submit",
                        submit_label,
                        Some(LucideIcon::Plus),
                        ButtonVariant::Primary,
                        ButtonSize::Regular,
                        palette,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.submit_connector_install_modal(cx);
                    })),
                ),
        )
        .into_any_element()
    }

    pub(super) fn render_mcp_import_json_modal(
        &self,
        state: &McpImportJsonModalState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        dialog_surface(DIALOG_W_WIDE, palette)
            .p(px(S_20))
            .gap(px(S_12))
            .child(
                div()
                    .text_size(px(FS_15))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child("粘贴 JSON 导入 MCP 服务"),
            )
            .child(
                div()
                    .text_size(px(FS_12))
                    .text_color(palette.text_subtle())
                    .child("支持 {\"mcpServers\": {...}}、{\"servers\": {...}} 或直接对象；按 Ctrl+Enter 提交导入。"),
            )
            .child(ext_field_row(
                ("ext-json-f0", 0, "JSON 内容"),
                &state.json_input,
                0,
                palette,
                window,
                cx,
            ))
            .when_some(state.error.clone(), |el, msg| {
                el.child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.danger)
                        .child(msg),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(S_8))
                    .child(
                        button(
                            "ext-json-cancel",
                            "取消",
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "ext-json-submit",
                            "导入",
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.submit_mcp_import_json_modal(cx);
                        })),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_new_skill_modal(
        &self,
        state: &NewSkillModalState,
        palette: &FmPalette,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        dialog_surface(DIALOG_W, palette)
            .p(px(S_20))
            .gap(px(S_12))
            .child(
                div()
                    .text_size(px(FS_15))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child("新建空白 Skill"),
            )
            .child(ext_field_row(
                ("ext-skill-f0", 0, "名称（例如 code-review）"),
                &state.name,
                state.focus,
                palette,
                window,
                cx,
            ))
            .child(ext_field_row(
                ("ext-skill-f1", 1, "描述（可选）"),
                &state.description,
                state.focus,
                palette,
                window,
                cx,
            ))
            .when_some(state.error.clone(), |el, msg| {
                el.child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.danger)
                        .child(msg),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(S_8))
                    .child(
                        button(
                            "ext-skill-dlg-cancel",
                            "取消",
                            None,
                            ButtonVariant::Standard,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fm.overlay = None;
                            cx.notify();
                        })),
                    )
                    .child(
                        button(
                            "ext-skill-dlg-save",
                            "创建",
                            None,
                            ButtonVariant::Primary,
                            ButtonSize::Regular,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.save_new_skill_modal(cx);
                        })),
                    ),
            )
            .into_any_element()
    }
}

fn ext_field_row(
    meta: (&'static str, usize, &'static str),
    field: &TextFieldState,
    active_focus: usize,
    palette: &FmPalette,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let (id, focus_idx, label) = meta;
    let boxed = field.render_box_with_id(
        SharedString::from(id),
        Some(focus_idx),
        label,
        palette,
        active_focus == focus_idx,
        window,
        cx,
    );
    div()
        .flex()
        .flex_col()
        .gap(px(S_4))
        .child(
            div()
                .text_size(px(FS_12))
                .text_color(palette.text_muted())
                .child(label),
        )
        .child(boxed)
        .into_any_element()
}
