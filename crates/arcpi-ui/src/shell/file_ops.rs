//! `shell.rs` 拆分模块：file_ops（由 ADR-012 记录）。

use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::shell::ArcPiShell;
use gpui::{ClipboardItem, Context};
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
                tab.term_output
                    .push_str(&format!("[工作目录已切换到 {target}]\n"));
            }
        }
        self.fm.right_terminal_focused = true;
        self.fm.toast = Some(ToastNotice {
            message: format!("右侧终端工作目录：{target}"),
            can_undo: false,
        });
        cx.notify();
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
        self.fm.refresh_right_panel_files(Some(dir.clone()));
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
