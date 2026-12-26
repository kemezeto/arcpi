//! `shell.rs` 拆分模块：git_ops（由 ADR-012 记录）。

use crate::fm_state::ToastNotice;
use crate::shell::ArcPiShell;
use gpui::{AppContext as _, Context};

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
                        .then(|| arcpi_core::detect_git_repo_fast(dir))
                        .flatten();
                    (res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                match outcome {
                    (Ok(()), info) => {
                        if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                            t.apply_git_fast_info(&dir_str, info);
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
        if self.git_probe_in_flight {
            self.git_probe_pending = true;
            return;
        }
        let Some((thread_key, dir_str)) = self.fm.pending_git_probe_for_active() else {
            return;
        };
        self.git_probe_in_flight = true;
        if let Some(t) = self.fm.chat_threads.get_mut(&thread_key) {
            // 先标记已发起探测，避免连续点击或渲染重复触发
            t.git_probed = true;
        }
        let dir_for_worker = dir_str.clone();
        cx.spawn(async move |this, cx| {
            let info = cx
                .background_executor()
                .spawn(async move {
                    let path = std::path::Path::new(&dir_for_worker);
                    arcpi_core::detect_git_repo_fast(path)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.git_probe_in_flight = false;
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_fast_info(&dir_str, info);
                }
                this.spawn_git_diff_prefetch(&thread_key, dir_str.clone(), cx);
                this.spawn_git_refresh_history_if_open(cx);
                if this.git_probe_pending {
                    this.git_probe_pending = false;
                    this.spawn_git_probe_if_needed(cx);
                }
                cx.notify();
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

    pub(crate) fn set_git_diff_view(
        &mut self,
        doc: Option<crate::git_panel_tree::GitDiffDoc>,
        files: Vec<gpui_component::diff::DiffFile>,
        cx: &mut Context<Self>,
    ) {
        self.git_diff_view = doc;
        if files.is_empty() {
            self.git_diff_state = None;
            return;
        }
        if let Some(state) = &self.git_diff_state {
            state.update(cx, |s, cx| s.set_files(files, cx));
        } else {
            self.git_diff_state =
                Some(cx.new(|cx| gpui_component::diff::DiffState::new(files, cx)));
        }
    }

    pub(crate) fn spawn_git_diff_prefetch(
        &mut self,
        thread_key: &str,
        repo_path: String,
        cx: &mut Context<Self>,
    ) {
        let Some(t) = self.fm.chat_threads.get(thread_key) else {
            return;
        };
        let rev = t.git_revision;
        if t.git_changes.is_empty() || t.git_changes.len() > 80 {
            return;
        }
        if self.git_diff_prefetch_key.as_ref() == Some(&(repo_path.clone(), rev)) {
            return;
        }
        let has_unstaged = t.git_changes.iter().any(|c| !c.staged && !c.untracked);
        let has_staged = t.git_changes.iter().any(|c| c.staged);
        if !has_unstaged && !has_staged {
            return;
        }
        self.git_diff_cache
            .retain(|(r, cached_rev, _, _), _| r != &repo_path || *cached_rev == rev);
        self.git_diff_prefetch_key = Some((repo_path.clone(), rev));
        let repo_dir = std::path::PathBuf::from(repo_path.clone());
        cx.spawn(async move |this, cx| {
            let batch = cx
                .background_executor()
                .spawn(async move {
                    let unstaged = if has_unstaged {
                        arcpi_core::batch_file_diffs(&repo_dir, false).ok()
                    } else {
                        None
                    };
                    let staged = if has_staged {
                        arcpi_core::batch_file_diffs(&repo_dir, true).ok()
                    } else {
                        None
                    };
                    (unstaged, staged)
                })
                .await;
            let _ = this.update(cx, |this, _| {
                if let Some(map) = batch.0 {
                    for (path, text) in map {
                        this.git_diff_cache
                            .insert((repo_path.clone(), rev, path, false), text);
                    }
                }
                if let Some(map) = batch.1 {
                    for (path, text) in map {
                        this.git_diff_cache
                            .insert((repo_path.clone(), rev, path, true), text);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn open_git_file_diff(
        &mut self,
        repo_path: String,
        rel_path: String,
        staged: bool,
        cx: &mut Context<Self>,
    ) {
        self.git_diff_req_seq = self.git_diff_req_seq.wrapping_add(1);
        let seq = self.git_diff_req_seq;
        let tab_key = self.fm.active_tab().chat_key();
        let rev = self
            .fm
            .chat_threads
            .get(tab_key)
            .map(|t| t.git_revision)
            .unwrap_or(0);
        let cache_key = (repo_path.clone(), rev, rel_path.clone(), staged);
        if let Some(cached_text) = self.git_diff_cache.get(&cache_key) {
            let doc = crate::git_panel_tree::GitDiffDoc::parse(rel_path, cached_text);
            let files = gpui_component::diff::DiffFile::parse_with(
                cached_text,
                gpui_component::diff::DiffParseOptions::new().truncated_hunks(true),
            )
            .unwrap_or_default();
            self.set_git_diff_view(Some(doc), files, cx);
            cx.notify();
            return;
        }
        // 未命中缓存时立即展开加载态，避免 1–2 秒无反馈。
        self.set_git_diff_view(
            Some(crate::git_panel_tree::GitDiffDoc::loading(rel_path.clone())),
            Vec::new(),
            cx,
        );
        cx.notify();
        let repo_dir = std::path::PathBuf::from(repo_path);
        let file_for_ui = rel_path.clone();
        cx.spawn(async move |this, cx| {
            let diff = cx
                .background_executor()
                .spawn(async move {
                    arcpi_core::file_diff(&repo_dir, &rel_path, staged).map(|text| {
                        let doc = crate::git_panel_tree::GitDiffDoc::parse(file_for_ui, &text);
                        let files = gpui_component::diff::DiffFile::parse_with(
                            &text,
                            gpui_component::diff::DiffParseOptions::new().truncated_hunks(true),
                        )
                        .unwrap_or_default();
                        (text, doc, files)
                    })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.git_diff_req_seq != seq {
                    return;
                }
                match diff {
                    Ok((text, doc, files)) => {
                        this.git_diff_cache.insert(cache_key, text);
                        this.set_git_diff_view(Some(doc), files, cx);
                    }
                    Err(err) => {
                        this.set_git_diff_view(None, Vec::new(), cx);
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

    fn git_active_repo_and_key(&self) -> Option<(String, String)> {
        let key = self.fm.active_tab().chat_key().to_owned();
        let repo = self
            .fm
            .chat_threads
            .get(&key)
            .and_then(|t| t.git_repo_path.clone())
            .or_else(|| self.fm.active_project_path())?;
        Some((key, repo))
    }

    fn set_git_busy(&mut self, label: Option<&str>) {
        if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.git_busy_label = label.map(str::to_owned);
        }
    }

    fn spawn_git_mutation<F>(
        &mut self,
        thread_key: String,
        repo_path: String,
        busy_label: &'static str,
        success_msg: String,
        op: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(&std::path::Path) -> arcpi_contract::AppResult<()> + Send + 'static,
    {
        self.set_git_busy(Some(busy_label));
        let dir_for_worker = repo_path.clone();
        cx.spawn(async move |this, cx| {
            let (res, info) = cx
                .background_executor()
                .spawn(async move {
                    let dir = std::path::Path::new(&dir_for_worker);
                    let res = op(dir);
                    let info = arcpi_core::detect_git_repo_fast(dir);
                    (res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_git_busy(None);
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_fast_info(&repo_path, info);
                }
                this.spawn_git_diff_prefetch(&thread_key, repo_path.clone(), cx);
                this.spawn_git_refresh_history_if_open(cx);
                match res {
                    Ok(()) => {
                        this.fm.toast = Some(ToastNotice {
                            message: success_msg,
                            can_undo: false,
                        });
                    }
                    Err(err) => {
                        this.fm.toast = Some(ToastNotice {
                            message: err.message,
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn spawn_git_stage_paths(
        &mut self,
        repo_path: String,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let key = self.fm.active_tab().chat_key().to_owned();
        let count = paths.len();
        let msg = if count == 1 {
            format!("已暂存 {}", paths[0])
        } else {
            format!("已暂存 {count} 个文件")
        };
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在暂存…",
            msg,
            move |dir| arcpi_core::stage_paths(dir, &paths),
            cx,
        );
    }

    pub(crate) fn spawn_git_unstage_paths(
        &mut self,
        repo_path: String,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let key = self.fm.active_tab().chat_key().to_owned();
        let count = paths.len();
        let msg = if count == 1 {
            format!("已取消暂存 {}", paths[0])
        } else {
            format!("已取消暂存 {count} 个文件")
        };
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在取消暂存…",
            msg,
            move |dir| arcpi_core::unstage_paths(dir, &paths),
            cx,
        );
    }

    pub(crate) fn spawn_git_discard(
        &mut self,
        repo_path: String,
        rel_path: String,
        untracked: bool,
        cx: &mut Context<Self>,
    ) {
        let key = self.fm.active_tab().chat_key().to_owned();
        let msg = format!("已回滚 {rel_path}");
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在回滚…",
            msg,
            move |dir| arcpi_core::discard_path(dir, &rel_path, untracked),
            cx,
        );
    }

    pub(crate) fn spawn_git_discard_many(
        &mut self,
        repo_path: String,
        files: Vec<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        let key = self.fm.active_tab().chat_key().to_owned();
        let count = files.len();
        let msg = format!("已回滚 {count} 个文件");
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在回滚…",
            msg,
            move |dir| {
                for (path, untracked) in files {
                    arcpi_core::discard_path(dir, &path, untracked)?;
                }
                Ok(())
            },
            cx,
        );
    }

    pub(crate) fn spawn_git_toggle_amend(&mut self, cx: &mut Context<Self>) {
        let Some((_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        let next_amend = if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.git_amend = !tab.git_amend;
            tab.git_amend
        } else {
            return;
        };
        if next_amend
            && self
                .fm
                .right_panel
                .active_tab()
                .is_some_and(|tab| tab.git_commit_input.value.trim().is_empty())
        {
            cx.spawn(async move |this, cx| {
                let msg = cx
                    .background_executor()
                    .spawn(async move {
                        arcpi_core::last_commit_message(std::path::Path::new(&repo_path))
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    if let Ok(text) = msg {
                        if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                            if tab.git_amend && tab.git_commit_input.value.trim().is_empty() {
                                tab.git_commit_input.set_value(text);
                            }
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn spawn_git_commit(&mut self, and_push: bool, cx: &mut Context<Self>) {
        let Some((thread_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        let (message, amend, has_upstream) = {
            let Some(tab) = self.fm.right_panel.active_tab() else {
                return;
            };
            let has_up = self
                .fm
                .chat_threads
                .get(&thread_key)
                .and_then(|t| t.git_upstream.as_deref())
                .is_some();
            (tab.git_commit_input.value.clone(), tab.git_amend, has_up)
        };
        if message.trim().is_empty() {
            self.fm.toast = Some(ToastNotice {
                message: "请先填写提交信息".to_owned(),
                can_undo: false,
            });
            cx.notify();
            return;
        }
        self.set_git_busy(Some(if and_push {
            "正在提交并推送…"
        } else {
            "正在提交…"
        }));
        let dir_for_worker = repo_path.clone();
        cx.spawn(async move |this, cx| {
            let (res, push_res, info) = cx
                .background_executor()
                .spawn(async move {
                    let dir = std::path::Path::new(&dir_for_worker);
                    let res = arcpi_core::commit_changes(dir, &message, amend, true);
                    let push_res = if res.is_ok() && and_push {
                        Some(arcpi_core::git_push(dir, !has_upstream))
                    } else {
                        None
                    };
                    let info = arcpi_core::detect_git_repo_fast(dir);
                    (res, push_res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_git_busy(None);
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_fast_info(&repo_path, info);
                }
                this.spawn_git_diff_prefetch(&thread_key, repo_path.clone(), cx);
                this.spawn_git_refresh_history_if_open(cx);
                match res {
                    Ok((oid, subject)) => {
                        if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                            tab.git_commit_input.clear();
                            tab.git_amend = false;
                            tab.git_last_committed = if push_res.as_ref().is_some_and(Result::is_ok)
                            {
                                None
                            } else {
                                Some((oid.clone(), subject.clone()))
                            };
                        }
                        this.git_diff_req_seq = this.git_diff_req_seq.wrapping_add(1);
                        this.set_git_diff_view(None, Vec::new(), cx);
                        this.fm.toast = Some(ToastNotice {
                            message: match push_res {
                                Some(Ok(())) => format!("已提交并推送 {oid}：{subject}"),
                                Some(Err(e)) => {
                                    format!("已提交 {oid}，但推送失败：{}", e.message)
                                }
                                None => format!("已提交 {oid}：{subject}"),
                            },
                            can_undo: false,
                        });
                    }
                    Err(err) => {
                        this.fm.toast = Some(ToastNotice {
                            message: format!("提交失败：{}", err.message),
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn spawn_git_undo_last_commit(&mut self, cx: &mut Context<Self>) {
        let Some((thread_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        self.set_git_busy(Some("正在撤销提交…"));
        let dir_for_worker = repo_path.clone();
        cx.spawn(async move |this, cx| {
            let (res, info) = cx
                .background_executor()
                .spawn(async move {
                    let dir = std::path::Path::new(&dir_for_worker);
                    let res = arcpi_core::undo_last_commit(dir);
                    let info = arcpi_core::detect_git_repo_fast(dir);
                    (res, info)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.set_git_busy(None);
                if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                    t.apply_git_fast_info(&repo_path, info);
                }
                this.spawn_git_diff_prefetch(&thread_key, repo_path.clone(), cx);
                this.spawn_git_refresh_history_if_open(cx);
                match res {
                    Ok(prev_msg) => {
                        if let Some(tab) = this.fm.right_panel.active_tab_mut() {
                            tab.git_commit_input.set_value(prev_msg);
                            tab.git_last_committed = None;
                            tab.git_amend = false;
                        }
                        this.fm.toast = Some(ToastNotice {
                            message: "已撤销上次提交，改动保留在暂存区".to_owned(),
                            can_undo: false,
                        });
                    }
                    Err(err) => {
                        this.fm.toast = Some(ToastNotice {
                            message: format!("撤销失败：{}", err.message),
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn spawn_git_sync_action(
        &mut self,
        action: crate::git_panel_tree::GitSyncAction,
        cx: &mut Context<Self>,
    ) {
        let Some((thread_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        let (busy, done_msg) = match action {
            crate::git_panel_tree::GitSyncAction::Fetch => ("正在获取…", "已获取远程更新"),
            crate::git_panel_tree::GitSyncAction::Pull => ("正在拉取…", "已拉取上游更新"),
            crate::git_panel_tree::GitSyncAction::Push => ("正在推送…", "已推送到上游"),
            crate::git_panel_tree::GitSyncAction::Publish => {
                ("正在发布分支…", "已发布分支并设置上游")
            }
            crate::git_panel_tree::GitSyncAction::Sync => ("正在同步…", "已与上游同步"),
        };
        self.spawn_git_mutation(
            thread_key,
            repo_path,
            busy,
            done_msg.to_owned(),
            move |dir| match action {
                crate::git_panel_tree::GitSyncAction::Fetch => arcpi_core::git_fetch(dir),
                crate::git_panel_tree::GitSyncAction::Pull => arcpi_core::git_pull(dir),
                crate::git_panel_tree::GitSyncAction::Push => arcpi_core::git_push(dir, false),
                crate::git_panel_tree::GitSyncAction::Publish => arcpi_core::git_push(dir, true),
                crate::git_panel_tree::GitSyncAction::Sync => arcpi_core::git_sync(dir),
            },
            cx,
        );
    }

    pub(crate) fn spawn_git_init(&mut self, repo_path: String, cx: &mut Context<Self>) {
        let key = self.fm.active_tab().chat_key().to_owned();
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在初始化仓库…",
            "已初始化 Git 仓库".to_owned(),
            arcpi_core::init_repository,
            cx,
        );
    }

    pub(crate) fn spawn_git_toggle_commit_expand(
        &mut self,
        repo_path: String,
        oid: String,
        cx: &mut Context<Self>,
    ) {
        let should_fetch = if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            if tab.git_expanded_commit.as_deref() == Some(oid.as_str()) {
                tab.git_expanded_commit = None;
                false
            } else {
                tab.git_expanded_commit = Some(oid.clone());
                !self.git_commit_files_cache.contains_key(&oid)
            }
        } else {
            false
        };
        if should_fetch {
            let oid_worker = oid.clone();
            cx.spawn(async move |this, cx| {
                let res = cx
                    .background_executor()
                    .spawn(async move {
                        arcpi_core::commit_files(std::path::Path::new(&repo_path), &oid_worker)
                    })
                    .await;
                let _ = this.update(cx, |this, cx| {
                    match res {
                        Ok(files) => {
                            this.git_commit_files_cache.insert(oid, files);
                        }
                        Err(err) => {
                            this.fm.toast = Some(ToastNotice {
                                message: format!("读取提交文件失败：{}", err.message),
                                can_undo: false,
                            });
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub(crate) fn open_git_commit_file_diff(
        &mut self,
        repo_path: String,
        oid: String,
        rel_path: String,
        cx: &mut Context<Self>,
    ) {
        self.git_diff_req_seq = self.git_diff_req_seq.wrapping_add(1);
        let seq = self.git_diff_req_seq;
        let label = format!("{oid} · {rel_path}");
        self.set_git_diff_view(
            Some(crate::git_panel_tree::GitDiffDoc::loading(label.clone())),
            Vec::new(),
            cx,
        );
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    arcpi_core::commit_file_diff(std::path::Path::new(&repo_path), &oid, &rel_path)
                        .map(|diff| {
                            let doc = crate::git_panel_tree::GitDiffDoc::parse(label, &diff);
                            let files = gpui_component::diff::DiffFile::parse_with(
                                &diff,
                                gpui_component::diff::DiffParseOptions::new().truncated_hunks(true),
                            )
                            .unwrap_or_default();
                            (doc, files)
                        })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.git_diff_req_seq != seq {
                    return;
                }
                match res {
                    Ok((doc, files)) => {
                        this.set_git_diff_view(Some(doc), files, cx);
                    }
                    Err(err) => {
                        this.set_git_diff_view(None, Vec::new(), cx);
                        this.fm.toast = Some(ToastNotice {
                            message: format!("读取提交差异失败：{}", err.message),
                            can_undo: false,
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn spawn_git_load_branches(&mut self, cx: &mut Context<Self>) {
        let Some((thread_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move { arcpi_core::list_branches(std::path::Path::new(&repo_path)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(branches) = res {
                    if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                        t.git_branches = branches
                            .into_iter()
                            .map(|b| (b.name, b.relative_time))
                            .collect();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn spawn_git_refresh_history_if_open(&mut self, cx: &mut Context<Self>) {
        let is_open = self
            .fm
            .right_panel
            .active_tab()
            .is_some_and(|tab| !tab.git_history_collapsed);
        if !is_open {
            return;
        }
        let Some((thread_key, repo_path)) = self.git_active_repo_and_key() else {
            return;
        };
        let ahead = self
            .fm
            .chat_threads
            .get(&thread_key)
            .map(|t| t.git_ahead)
            .unwrap_or(0);
        cx.spawn(async move |this, cx| {
            let res = cx
                .background_executor()
                .spawn(async move {
                    arcpi_core::list_recent_commits(std::path::Path::new(&repo_path), ahead, 20)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(commits) = res {
                    if let Some(t) = this.fm.chat_threads.get_mut(&thread_key) {
                        t.git_recent_commits = commits;
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn spawn_git_toggle_history_drawer(&mut self, cx: &mut Context<Self>) {
        let opened = if let Some(tab) = self.fm.right_panel.active_tab_mut() {
            tab.git_history_collapsed = !tab.git_history_collapsed;
            !tab.git_history_collapsed
        } else {
            false
        };
        if opened {
            self.spawn_git_refresh_history_if_open(cx);
        }
        cx.notify();
    }

    pub(crate) fn spawn_git_stash_drop(
        &mut self,
        repo_path: String,
        stash_ref: String,
        cx: &mut Context<Self>,
    ) {
        let key = self.fm.active_tab().chat_key().to_owned();
        let msg = format!("已删除 {stash_ref}");
        self.spawn_git_mutation(
            key,
            repo_path,
            "正在删除储藏…",
            msg,
            move |dir| arcpi_core::stash_drop(dir, &stash_ref),
            cx,
        );
    }
}
