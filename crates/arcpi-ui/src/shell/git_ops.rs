//! `shell.rs` 拆分模块：git_ops（由 ADR-012 记录）。

use crate::fm_state::ToastNotice;
use crate::shell::ArcPiShell;
use gpui::Context;

impl ArcPiShell {
    pub(crate) fn spawn_git_checkout(
        &mut self,
        thread_key: String,
        raw_name: String,
        create: bool,
        cx: &mut Context<Self>,
    ) {
        let repo_path = self
            .fm
            .chat_threads
            .get(&thread_key)
            .and_then(|t| t.git_repo_path.clone());
        let Some(dir_str) = repo_path else {
            self.fm
                .set_chat_git_branch(&thread_key, raw_name.trim().to_owned());
            cx.notify();
            return;
        };
        let dir_for_worker = dir_str.clone();
        let name_for_worker = raw_name.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let dir = std::path::Path::new(&dir_for_worker);
                    let res = arcpi_core::checkout_or_create_branch(dir, &name_for_worker, create);
                    let info = res
                        .is_ok()
                        .then(|| arcpi_core::detect_git_repo(dir))
                        .flatten();
                    (res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    (Ok(()), info) => {
                        if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                            t.apply_git_info(&dir_str, info);
                            t.git_search.clear();
                            t.git_search_focused = false;
                        }
                        let action = if create {
                            "已创建并切换分支"
                        } else {
                            "已切换分支"
                        };
                        this.fm.toast = Some(crate::fm_state::ToastNotice {
                            message: format!("{action}「{}」", raw_name.trim()),
                            can_undo: false,
                        });
                    }
                    (Err(err), _) => {
                        this.fm.toast = Some(crate::fm_state::ToastNotice {
                            message: err.message,
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn spawn_git_probe_if_needed(&mut self, cx: &mut Context<Self>) {
        let Some((thread_key, dir_str)) = self.fm.pending_git_probe_for_active() else {
            return;
        };
        if let Some(t) = self.fm.chat_threads.get_mut(&thread_key) {
            // 先标记已发起探测，避免连续点击或渲染重复触发
            t.git_probed = true;
        }
        let dir_for_worker = dir_str.clone();
        cx.spawn(async move |this, cx| {
            let (info, wts) = cx
                .background_executor()
                .spawn(async move {
                    let path = std::path::Path::new(&dir_for_worker);
                    let info = arcpi_core::detect_git_repo(path);
                    let wts = if info.is_some() {
                        arcpi_core::list_worktrees(path).unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    (info, wts)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.git_worktrees.insert(dir_str.clone(), wts);
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_info(&dir_str, info);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_external_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if !self.fm.settings.browser_open_external {
            self.fm.toast = Some(ToastNotice {
                message: "已在设置中关闭外部链接打开".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        match self.runtime.open_external_url(url) {
            Ok(()) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("已在系统浏览器打开：{url}"),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.fm.toast = Some(ToastNotice {
                    message: format!("打开链接失败：{}", err.message),
                    can_undo: false,
                });
            }
        }
        cx.notify();
    }

    pub(crate) fn refresh_active_git_panel(&mut self, cx: &mut Context<Self>) {
        let key = self.fm.active_tab().chat_key().to_owned();
        if let Some(thread) = self.fm.chat_threads.get_mut(&key) {
            thread.git_probed = false;
        }
        self.spawn_git_probe_if_needed(cx);
        self.fm.toast = Some(ToastNotice {
            message: "正在刷新 Git 状态…".to_owned(),
            can_undo: false,
        });
        cx.notify();
    }

    pub(crate) fn open_git_file_diff(
        &mut self,
        repo_path: String,
        rel_path: String,
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        let repo_dir = std::path::PathBuf::from(repo_path);
        let file_for_ui = rel_path.clone();
        cx.spawn(async move |this, cx| {
            let diff = cx
                .background_executor()
                .spawn(async move { arcpi_core::file_diff(&repo_dir, &rel_path, staged) })
                .await;
            let _ = this.update(cx, |this, cx| {
                match diff {
                    Ok(text) => {
                        this.git_diff_view = Some((file_for_ui, text));
                    }
                    Err(err) => {
                        this.fm.toast = Some(ToastNotice {
                            message: format!("读取 Diff 失败：{}", err.message),
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}
