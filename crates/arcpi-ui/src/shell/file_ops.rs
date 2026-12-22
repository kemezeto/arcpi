//! `shell.rs` 拆分模块：file_ops（由 ADR-012 记录）。

use crate::fm_state::{RightPanelMode, ToastNotice};
use crate::shell::ArcPiShell;
use gpui::{ClipboardItem, Context};
use std::path::PathBuf;

impl ArcPiShell {
    pub(crate) fn open_path_in_right_terminal(&mut self, dir: String, cx: &mut Context<Self>) {
        self.fm.set_right_panel_mode(RightPanelMode::Terminal);
        let target = if PathBuf::from(&dir).is_dir() {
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
        let dir = if path_buf.is_dir() {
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
}
