//! `shell.rs` 拆分模块：file_ops（由 ADR-012 记录）。

use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::shell::ArcPiShell;
use gpui::{ClipboardItem, Context, PathPromptOptions};
use std::path::PathBuf;

impl ArcPiShell {
    pub(crate) fn open_path_in_right_terminal(&mut self, dir: String, cx: &mut Context<Self>) {
        self.fm.set_right_panel_mode(RightPanelMode::Terminal);
        let target = if PathBuf::from(&dir).is_dir()
            || arcpi_contract::wsl_target_for_path(&dir).is_some()
        {
            dir
        } else {
            PathBuf::from(&dir)
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(dir)
        };
        let tab_id = self.fm.right_panel.active_tab().map(|tab| tab.id);
        if let Some(id) = tab_id {
            let started = self
                .fm
                .right_panel
                .tabs
                .iter()
                .find(|tab| tab.id == id)
                .is_some_and(|tab| tab.term_started);
            if started {
                self.stop_right_terminal_tab(id);
            }
            if let Some(tab) = self.fm.right_panel.tabs.iter_mut().find(|tab| tab.id == id) {
                tab.term_cwd = Some(target.clone());
                tab.term_exit_code = None;
                tab.term_start_error = None;
                tab.term_auto_started = false;
                tab.term_output
                    .push_str(&format!("[工作目录已切换到 {target}]\n"));
            }
            self.ensure_right_terminal_started(id, cx);
        }
        self.fm.right_terminal_focused = true;
        self.fm.toast = Some(ToastNotice {
            message: format!("右侧终端工作目录：{target}"),
            can_undo: false,
        });
        cx.notify();
    }

    /// 异步返回右侧文件面板上级目录（把 WSL UNC / 本地目录读取移出 UI 主线程）。
    pub(crate) fn spawn_right_panel_parent_refresh(&mut self, cx: &mut Context<Self>) {
        let Some(cur) = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|t| t.browse_path.clone())
        else {
            return;
        };
        let path = std::path::Path::new(&cur);
        if let Some(parent) = path.parent() {
            let parent_str = parent.to_string_lossy().to_string();
            if !parent_str.is_empty() && parent_str != cur {
                self.spawn_right_panel_files_refresh(Some(parent_str), cx);
            }
        }
    }

    /// 异步刷新右侧文件面板（把磁盘 / WSL UNC 目录读取移出 UI 主线程）。
    pub(crate) fn spawn_right_panel_files_refresh(
        &mut self,
        target_dir: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.fm.right_panel.ensure_non_empty();
        let session_key = self.fm.active_tab().chat_key().to_owned();
        let tab_id = self.fm.right_panel.active_tab().map(|t| t.id);
        let cur_dir = self
            .fm
            .right_panel
            .active_tab()
            .and_then(|t| t.browse_path.clone());
        let Some(dir_str) = target_dir
            .or(cur_dir)
            .or_else(|| self.fm.active_project_path())
        else {
            if let Some(tab) = self.fm.right_panel.active_tab_mut() {
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = Some("当前未关联本地项目目录".to_owned());
            }
            cx.notify();
            return;
        };
        let dir_worker = dir_str.clone();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move {
                    crate::fm_files::read_local_dir_limited(std::path::Path::new(&dir_worker))
                })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let panel = if shell.fm.active_tab().chat_key() == session_key {
                    &mut shell.fm.right_panel
                } else if let Some(saved) = shell.fm.right_panels.get_mut(&session_key) {
                    saved
                } else {
                    return;
                };
                let target_idx = tab_id
                    .and_then(|id| panel.tabs.iter().position(|tab| tab.id == id))
                    .unwrap_or(panel.active_tab_idx);
                if let Some(tab) = panel.tabs.get_mut(target_idx) {
                    match result {
                        Ok((entries, truncated)) => {
                            tab.browse_path = Some(dir_str);
                            tab.entries = entries;
                            tab.file_truncated = truncated;
                            tab.load_error = None;
                            if let Some(selected) = &tab.selected_path {
                                if !tab.entries.iter().any(|entry| entry.path == *selected) {
                                    tab.selected_path = None;
                                }
                            }
                        }
                        Err(err) => {
                            tab.browse_path = Some(dir_str);
                            tab.entries.clear();
                            tab.file_truncated = false;
                            tab.selected_path = None;
                            tab.load_error = Some(err);
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_path_in_right_files(&mut self, path: String, cx: &mut Context<Self>) {
        let path_buf = PathBuf::from(&path);
        let dir = if path_buf.is_dir() || arcpi_contract::wsl_target_for_path(&path).is_some() {
            path
        } else {
            path_buf
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(path)
        };
        self.fm.set_right_panel_mode(RightPanelMode::Files);
        self.spawn_right_panel_files_refresh(Some(dir.clone()), cx);
        self.fm.toast = Some(ToastNotice {
            message: format!("已在右侧文件面板打开：{dir}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn copy_path_to_clipboard(&mut self, path: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(path.clone()));
        self.fm.toast = Some(ToastNotice {
            message: format!("已复制路径：{path}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn refresh_active_file_workspace(&mut self, cx: &mut Context<Self>) {
        let path = self.fm.current_path();
        self.fm.invalidate_dir_cache(Some(&path));
        self.fm.toast = Some(ToastNotice {
            message: "已刷新当前目录".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn check_database_integrity_now(&mut self, cx: &mut Context<Self>) {
        match self.core.integrity_check() {
            Ok(result) => {
                let _ = self.core.checkpoint_wal();
                self.fm.toast = Some(ToastNotice {
                    message: if result == "ok" {
                        "数据库完整性检查通过（ok），已完成 WAL checkpoint".to_owned()
                    } else {
                        format!("数据库完整性检查异常：{result}")
                    },
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("数据库完整性检查失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn backup_database_now(&mut self, cx: &mut Context<Self>) {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("ArcPi").join("backups");
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dest = dir.join(format!("arcpi-backup-{stamp}.db"));
        match self.core.backup_database(&dest) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已备份数据库：{}", dest.display()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("数据库备份失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    /// 打开系统文件/文件夹选择器并向 Composer 追加附件（支持多选）。
    pub(crate) fn open_composer_attachment_picker(
        &mut self,
        directories: bool,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: !directories,
            directories,
            multiple: true,
            prompt: Some(if directories {
                "选择要添加的文件夹".into()
            } else {
                "选择要添加的文件或照片".into()
            }),
        });
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                let mut added = 0usize;
                for path in paths {
                    let id = shell.fm.next_id;
                    shell.fm.next_id += 1;
                    let label = crate::composer_extras::attachment_label(&path);
                    let is_image =
                        path.extension()
                            .and_then(|ext| ext.to_str())
                            .is_some_and(|ext| {
                                matches!(
                                    ext.to_ascii_lowercase().as_str(),
                                    "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp"
                                )
                            });
                    shell.fm.composer_attachments.push(
                        crate::composer_extras::ComposerAttachment {
                            id,
                            label,
                            path,
                            is_image,
                        },
                    );
                    added += 1;
                }
                shell.fm.toast = Some(ToastNotice {
                    message: if added > 0 {
                        format!("已添加 {added} 个附件")
                    } else {
                        "未选择附件".to_owned()
                    },
                    can_undo: false,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// 将指定会话导出为 Markdown 文件并提示保存路径（`%LOCALAPPDATA%\ArcPi\exports`）。
    pub(crate) fn export_chat_markdown_for_tab(&mut self, tab_key: &str, cx: &mut Context<Self>) {
        let Some(thread) = self.fm.chat_threads.get(tab_key) else {
            self.fm.toast = Some(ToastNotice {
                message: "当前没有可导出的会话内容".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        };
        if thread.items.is_empty() {
            self.fm.toast = Some(ToastNotice {
                message: "当前会话暂无可导出消息".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let title = self
            .fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == tab_key)
            .and_then(|tab| tab.path.rsplit('/').next())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("会话")
            .to_owned();
        let agent = if thread.agent_label.trim().is_empty() {
            "Agent".to_owned()
        } else {
            thread.agent_label.clone()
        };
        let markdown = crate::chat_export::export_thread_markdown(&title, &agent, &thread.items);
        let dir = crate::settings_extras::arcpi_app_dir().join("exports");
        if let Err(err) = std::fs::create_dir_all(&dir) {
            self.fm.toast = Some(ToastNotice {
                message: format!("创建导出目录失败：{err}"),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let dest = dir.join(format!("arcpi-chat-{stamp}.md"));
        match std::fs::write(&dest, markdown) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已导出会话 Markdown：{}", dest.display()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("导出会话 Markdown 失败：{err}"),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn export_settings_now(&mut self, cx: &mut Context<Self>) {
        let dest = crate::settings_extras::settings_export_path();
        if let Some(parent) = dest.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                self.fm.toast = Some(ToastNotice {
                    message: format!("创建导出目录失败：{err}"),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
        }
        match crate::ui_store::export_settings_json(&self.fm.settings).and_then(|json| {
            std::fs::write(&dest, json).map_err(|e| {
                arcpi_contract::AppError::new(
                    arcpi_contract::AppErrorCode::DbWriteFailed,
                    format!("写入设置文件失败：{e}"),
                )
            })
        }) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已导出设置：{}", dest.display()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("导出设置失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn import_settings_now(&mut self, cx: &mut Context<Self>) {
        let src = crate::settings_extras::settings_export_path();
        let raw = match std::fs::read_to_string(&src) {
            Ok(s) => s,
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("未找到可导入的设置文件（{}）：{err}", src.display()),
                    can_undo: false,
                });
                cx.notify();
                return;
            }
        };
        match crate::ui_store::import_settings_json(&raw, &mut self.fm.settings) {
            Ok(()) => {
                self.sync_platform_settings();
                self.persist_ui_state_if_dirty();
                self.fm.toast = Some(ToastNotice {
                    message: format!("已导入设置：{}", src.display()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("导入设置失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn scan_storage_now(&mut self, cx: &mut Context<Self>) {
        let base = crate::settings_extras::arcpi_app_dir();
        let report = crate::settings_extras::scan_local_storage(&base);
        let total = crate::settings_extras::format_bytes(report.total_bytes());
        self.fm.settings.storage_scan = Some(report);
        self.fm.toast = Some(ToastNotice {
            message: format!("存储扫描完成，共占用 {total}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn clean_old_backups_now(&mut self, cx: &mut Context<Self>) {
        let base = crate::settings_extras::arcpi_app_dir();
        match crate::settings_extras::clean_old_backups(&base, 3) {
            Ok((count, freed)) => {
                self.fm.settings.storage_scan =
                    Some(crate::settings_extras::scan_local_storage(&base));
                let size_text = crate::settings_extras::format_bytes(freed);
                self.fm.toast = Some(ToastNotice {
                    message: if count == 0 {
                        "备份快照未超过 3 份，无需清理".to_owned()
                    } else {
                        format!("已清理 {count} 份旧备份，释放 {size_text}")
                    },
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("清理旧备份失败：{err}"),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn clean_rotated_logs_now(&mut self, cx: &mut Context<Self>) {
        let base = crate::settings_extras::arcpi_app_dir();
        match crate::settings_extras::clean_rotated_logs(&base) {
            Ok((count, freed)) => {
                self.fm.settings.storage_scan =
                    Some(crate::settings_extras::scan_local_storage(&base));
                let size_text = crate::settings_extras::format_bytes(freed);
                self.fm.toast = Some(ToastNotice {
                    message: if count == 0 {
                        "暂无历史轮转日志需要清理".to_owned()
                    } else {
                        format!("已清理 {count} 个轮转日志，释放 {size_text}")
                    },
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("清理轮转日志失败：{err}"),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn open_app_folder_now(&mut self, subdir: &str, cx: &mut Context<Self>) {
        let target = crate::settings_extras::arcpi_app_dir().join(subdir);
        let path_str = target.to_string_lossy().into_owned();
        match self.runtime.open_local_folder(&path_str) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已打开目录：{path_str}"),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("打开目录失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn copy_app_path_now(&mut self, subdir: &str, cx: &mut Context<Self>) {
        let target = crate::settings_extras::arcpi_app_dir().join(subdir);
        let path_str = target.to_string_lossy().into_owned();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(path_str.clone()));
        self.fm.toast = Some(ToastNotice {
            message: format!("已复制路径：{path_str}"),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn send_test_notification_now(&mut self, cx: &mut Context<Self>) {
        self.runtime
            .show_system_notification(&crate::runtime::SystemNotification {
                title: "ArcPi 测试通知".to_owned(),
                body: "系统通知通道工作正常".to_owned(),
                session_key: String::new(),
            });
        self.fm.toast = Some(ToastNotice {
            message: "已发送测试通知".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn probe_git_version_now(&mut self, cx: &mut Context<Self>) {
        match self.runtime.probe_executable("git") {
            Ok(ver) => {
                let text = ver.trim().to_owned();
                self.fm.settings.git_cli_status = Some(text.clone());
                self.fm.toast = Some(ToastNotice {
                    message: format!("已检测到 Git：{text}"),
                    can_undo: false,
                });
            }
            Err(err) => {
                let msg = format!("未检测到可用 Git：{}", err.message);
                self.fm.settings.git_cli_status = Some("未检测到".to_owned());
                self.fm.toast = Some(ToastNotice {
                    message: msg,
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }
}
