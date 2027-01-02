//! `FmState` 目录缓存、异步搜索、文件工作区操作、`@路径` 补全、命令面板与模板弹窗（自 `workspace_ops.rs` 纯结构拆分）。

use super::*;

impl FmState {
    /// 读取真实目录（带 2 秒内存缓存，避免每帧同步扫描磁盘）。
    fn cached_real_entries(&self, path: &str) -> Option<Vec<MockEntry>> {
        if let Some(cached) = self.dir_cache.borrow().get(path) {
            if cached.loaded_at.elapsed() < DIR_CACHE_TTL {
                return Some(cached.entries.clone());
            }
        }
        let entries = real_entries_for_path(path)?;
        self.dir_cache.borrow_mut().insert(
            path.to_owned(),
            CachedDir {
                entries: entries.clone(),
                loaded_at: Instant::now(),
            },
        );
        Some(entries)
    }

    pub fn invalidate_dir_cache(&mut self, path: Option<&str>) {
        match path {
            Some(path) => {
                self.dir_cache.borrow_mut().remove(path);
            }
            None => {
                self.dir_cache.borrow_mut().clear();
            }
        }
    }

    /// 仅从内存缓存读取目录条目（渲染路径禁止同步扫描磁盘）。
    pub fn cached_entries_for_display(&self, path: &str) -> Option<Vec<MockEntry>> {
        self.dir_cache
            .borrow()
            .get(path)
            .map(|cached| cached.entries.clone())
    }

    pub fn dir_ui_state(&self, path: &str) -> DirUiState {
        self.dir_ui.borrow().get(path).cloned().unwrap_or_default()
    }

    pub fn is_dir_cache_fresh(&self, path: &str) -> bool {
        self.dir_cache
            .borrow()
            .get(path)
            .is_some_and(|cached| cached.loaded_at.elapsed() < DIR_CACHE_TTL)
    }

    pub fn begin_dir_load(&mut self, path: &str) -> bool {
        let mut ui = self.dir_ui.borrow_mut();
        let state = ui.entry(path.to_owned()).or_default();
        if state.loading {
            return false;
        }
        state.loading = true;
        state.error = None;
        true
    }

    pub fn finish_dir_load(&mut self, path: &str, result: Result<(Vec<MockEntry>, bool), String>) {
        let mut ui = self.dir_ui.borrow_mut();
        let state = ui.entry(path.to_owned()).or_default();
        state.loading = false;
        match result {
            Ok((entries, truncated)) => {
                state.error = None;
                state.truncated = truncated;
                self.dir_cache.borrow_mut().insert(
                    path.to_owned(),
                    CachedDir {
                        entries,
                        loaded_at: Instant::now(),
                    },
                );
            }
            Err(err) => {
                state.error = Some(err);
                state.truncated = false;
                self.dir_cache.borrow_mut().remove(path);
            }
        }
    }

    pub fn workspace_search_key(
        path: &str,
        query: &str,
        include_subfolders: bool,
        folders_only: bool,
        show_hidden: bool,
    ) -> String {
        format!(
            "{path}|{}|{include_subfolders}|{folders_only}|{show_hidden}",
            query.trim().to_lowercase()
        )
    }

    pub fn workspace_search_pending(&self, key: &str) -> bool {
        self.search_pending.borrow().contains(key)
    }

    pub fn begin_workspace_search(&mut self, key: &str) -> bool {
        let mut pending = self.search_pending.borrow_mut();
        if pending.contains(key) {
            return false;
        }
        pending.insert(key.to_owned());
        true
    }

    pub fn finish_workspace_search(&mut self, path: &str, key: &str, results: Vec<MockEntry>) {
        self.search_pending.borrow_mut().remove(key);
        self.search_cache
            .borrow_mut()
            .insert(path.to_owned(), (key.to_owned(), results));
    }

    /// 渲染路径使用的只读条目视图：目录与递归搜索均来自异步缓存，不阻塞 UI。
    pub fn visible_entries_for_display(
        &self,
        path: &str,
        query: &str,
        include_subfolders: bool,
    ) -> Vec<MockEntry> {
        let prefs = self.prefs_for(path);
        let q = query.trim().to_lowercase();
        if !q.is_empty() && include_subfolders && std::path::Path::new(path).is_dir() {
            let key = Self::workspace_search_key(
                path,
                query,
                include_subfolders,
                self.search_folders_only,
                self.show_hidden,
            );
            if let Some((cached_key, results)) = self.search_cache.borrow().get(path) {
                if cached_key == &key {
                    return results.clone();
                }
            }
            return Vec::new();
        }
        let base = self.cached_entries_for_display(path).unwrap_or_default();
        let mut out: Vec<MockEntry> = base
            .into_iter()
            .filter(|entry| {
                if !self.show_hidden && entry.hidden {
                    return false;
                }
                if self.search_folders_only && !entry.is_dir {
                    return false;
                }
                q.is_empty() || entry.name.to_lowercase().contains(&q)
            })
            .collect();
        Self::sort_workspace_entries(&mut out, &prefs);
        out
    }

    pub fn sort_workspace_entries(entries: &mut [MockEntry], prefs: &FolderPrefs) {
        entries.sort_by(|a, b| {
            let dir_ord = b.is_dir.cmp(&a.is_dir);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match prefs.sort_field {
                SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                SortField::Kind => a.kind_label.cmp(&b.kind_label),
                SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            };
            match prefs.sort_dir {
                SortDir::Asc => ord,
                SortDir::Desc => ord.reverse(),
            }
        });
    }

    pub fn hidden_count_for_display(&self, path: &str) -> usize {
        self.cached_entries_for_display(path)
            .map(|entries| entries.iter().filter(|e| e.hidden).count())
            .unwrap_or(0)
    }

    pub fn focused_workspace_path(&self) -> String {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path.clone()
        } else {
            self.active_tab().path.clone()
        }
    }

    pub fn workspace_selected_name(&self) -> Option<String> {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_selected.clone()
        } else {
            self.active_tab().selected.clone()
        }
    }

    pub fn set_workspace_selected(&mut self, name: Option<String>) {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_selected = name;
        } else {
            self.active_tab_mut().selected = name;
        }
    }

    fn navigate_secondary(&mut self, target: String) {
        if self.secondary_path == target {
            return;
        }
        self.secondary_history
            .truncate(self.secondary_history_idx + 1);
        self.secondary_history.push(target.clone());
        self.secondary_history_idx = self.secondary_history.len() - 1;
        self.secondary_path = target;
        self.secondary_selected = None;
    }

    pub fn workspace_can_back(&self, secondary: bool) -> bool {
        if secondary {
            self.secondary_history_idx > 0
        } else {
            self.active_tab().can_back()
        }
    }

    pub fn workspace_can_forward(&self, secondary: bool) -> bool {
        if secondary {
            self.secondary_history_idx + 1 < self.secondary_history.len()
        } else {
            self.active_tab().can_forward()
        }
    }

    pub fn workspace_go_back(&mut self, secondary: bool) -> bool {
        if secondary {
            if self.secondary_history_idx == 0 {
                return false;
            }
            self.secondary_history_idx -= 1;
            self.secondary_path = self.secondary_history[self.secondary_history_idx].clone();
            self.secondary_selected = None;
            self.search_query.clear();
            true
        } else {
            let moved = self.active_tab_mut().go_back();
            if moved {
                self.search_query.clear();
            }
            moved
        }
    }

    pub fn workspace_go_forward(&mut self, secondary: bool) -> bool {
        if secondary {
            if self.secondary_history_idx + 1 >= self.secondary_history.len() {
                return false;
            }
            self.secondary_history_idx += 1;
            self.secondary_path = self.secondary_history[self.secondary_history_idx].clone();
            self.secondary_selected = None;
            self.search_query.clear();
            true
        } else {
            let moved = self.active_tab_mut().go_forward();
            if moved {
                self.search_query.clear();
            }
            moved
        }
    }

    pub fn workspace_go_up(&mut self, secondary: bool) -> bool {
        if secondary {
            if let Some(parent) = parent_of(&self.secondary_path) {
                self.navigate_secondary(parent);
                self.search_query.clear();
                return true;
            }
            false
        } else {
            let moved = self.active_tab_mut().go_up();
            if moved {
                self.search_query.clear();
            }
            moved
        }
    }

    pub fn visible_entries_for(&self, path: &str) -> Vec<MockEntry> {
        let prefs = self.prefs_for(path);
        let q = self.search_query.value.trim().to_lowercase();
        let recursive =
            !q.is_empty() && self.search_include_subfolders && std::path::Path::new(path).is_dir();
        if recursive {
            let mut found = Vec::new();
            recursive_search_entries(
                std::path::Path::new(path),
                &q,
                self.show_hidden,
                self.search_folders_only,
                0,
                400,
                &mut found,
            );
            found.sort_by(|a, b| {
                let dir_ord = b.is_dir.cmp(&a.is_dir);
                if dir_ord != std::cmp::Ordering::Equal {
                    return dir_ord;
                }
                let ord = match prefs.sort_field {
                    SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                    SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                    SortField::Kind => a.kind_label.cmp(&b.kind_label),
                    SortField::Size => a.size_bytes.cmp(&b.size_bytes),
                };
                match prefs.sort_dir {
                    SortDir::Asc => ord,
                    SortDir::Desc => ord.reverse(),
                }
            });
            return found;
        }
        let base = self.cached_real_entries(path).unwrap_or_default();
        let mut out: Vec<MockEntry> = base
            .iter()
            .filter(|e| {
                let path_ok = if !q.is_empty() && self.search_include_subfolders {
                    true
                } else {
                    e.parent_path == path
                };
                if !path_ok {
                    return false;
                }
                if !self.show_hidden && e.hidden {
                    return false;
                }
                if self.search_folders_only && !e.is_dir {
                    return false;
                }
                if !q.is_empty() && !e.name.to_lowercase().contains(&q) {
                    return false;
                }
                true
            })
            .cloned()
            .collect();

        out.sort_by(|a, b| {
            // 目录始终优先（标准文件管理器行为）
            let dir_ord = b.is_dir.cmp(&a.is_dir);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match prefs.sort_field {
                SortField::Name => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
                SortField::Modified => a.modified_rank.cmp(&b.modified_rank),
                SortField::Kind => a.kind_label.cmp(&b.kind_label),
                SortField::Size => a.size_bytes.cmp(&b.size_bytes),
            };
            match prefs.sort_dir {
                SortDir::Asc => ord,
                SortDir::Desc => ord.reverse(),
            }
        });
        out
    }

    pub fn hidden_count_for(&self, path: &str) -> usize {
        self.cached_real_entries(path)
            .map(|entries| entries.iter().filter(|e| e.hidden).count())
            .unwrap_or(0)
    }

    pub fn selected_entry(&self) -> Option<MockEntry> {
        let (path, sel) = if self.dual_pane_enabled && self.focused_secondary {
            (&self.secondary_path, self.secondary_selected.as_deref()?)
        } else {
            let tab = self.active_tab();
            (&tab.path, tab.selected.as_deref()?)
        };
        self.cached_entries_for_display(path)
            .or_else(|| self.cached_real_entries(path))
            .unwrap_or_default()
            .into_iter()
            .find(|e| e.name == sel)
    }

    /// 在真实当前目录下创建文件夹（仅本地存在的目录允许操作）。
    pub fn create_folder(&mut self, custom_name: Option<String>) {
        let parent = self.current_path();
        let parent_path = std::path::Path::new(&parent);
        if !parent_path.is_dir() {
            self.toast = Some(ToastNotice {
                message: "当前不是本地目录，无法新建文件夹".to_owned(),
                can_undo: false,
            });
            return;
        }
        let name = custom_name
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                let n = format!("新建文件夹 {}", self.new_folder_counter);
                self.new_folder_counter += 1;
                n
            });
        if name == "." || name == ".." || name.contains(['/', '\\']) {
            self.toast = Some(ToastNotice {
                message: "文件夹名称不能包含路径分隔符".to_owned(),
                can_undo: false,
            });
            return;
        }
        let target = parent_path.join(&name);
        if target.exists() {
            self.toast = Some(ToastNotice {
                message: format!("已存在同名项目「{name}」"),
                can_undo: false,
            });
            return;
        }
        match std::fs::create_dir(&target) {
            Ok(()) => {
                self.invalidate_dir_cache(Some(&parent));
                self.record_op("新建文件夹", format!("{parent} → {name}"));
                self.toast = Some(ToastNotice {
                    message: format!("已新建「{name}」"),
                    can_undo: false,
                });
                if self.dual_pane_enabled && self.focused_secondary {
                    self.secondary_selected = Some(name);
                } else {
                    self.active_tab_mut().selected = Some(name);
                }
            }
            Err(err) => {
                self.toast = Some(ToastNotice {
                    message: format!("新建文件夹失败：{err}"),
                    can_undo: false,
                });
            }
        }
    }

    /// 真实文件工作区当前为只读浏览，禁用删除避免误删磁盘文件。
    pub fn delete_selected_to_recycle(&mut self) {
        if self.selected_entry().is_none() {
            return;
        }
        self.record_op("只读浏览", "已禁用删除操作".to_owned());
        self.toast = Some(ToastNotice {
            message: "当前为真实目录只读浏览，已禁用删除操作".to_owned(),
            can_undo: false,
        });
    }

    pub fn undo_last(&mut self) -> Option<UndoAction> {
        let action = self.undo_stack.pop()?;
        match action.clone() {
            UndoAction::RestoreArchivedProject { project_id } => {
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    p.archived = false;
                    let name = p.name.clone();
                    self.record_op("已撤销归档", name.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已取消归档「{name}」"),
                        can_undo: !self.undo_stack.is_empty(),
                    });
                }
            }
            UndoAction::RestoreDeletedProject { project } => {
                let name = project.name.clone();
                self.host_projects.push(project);
                self.record_op("已撤销删除项目", name.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已恢复项目「{name}」"),
                    can_undo: !self.undo_stack.is_empty(),
                });
            }
            UndoAction::RestoreArchivedSession {
                project_id,
                session_id,
            } => {
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                        s.archived = false;
                        let title = s.title.clone();
                        self.record_op("已撤销归档会话", title.clone());
                        self.toast = Some(ToastNotice {
                            message: format!("已恢复会话「{title}」"),
                            can_undo: !self.undo_stack.is_empty(),
                        });
                    }
                }
            }
            UndoAction::RestoreDeletedSession {
                project_id,
                session,
            } => {
                let title = session.title.clone();
                if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
                    p.sessions.push(session);
                    self.record_op("已撤销删除会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已恢复会话「{title}」"),
                        can_undo: !self.undo_stack.is_empty(),
                    });
                }
            }
        }
        Some(action)
    }

    pub fn record_paste_unavailable(&mut self) {
        let path = self.current_path();
        self.record_op("只读浏览", format!("目标：{path}"));
        self.toast = Some(ToastNotice {
            message: "当前为真实目录只读浏览，暂不支持粘贴写入".to_owned(),
            can_undo: false,
        });
    }
}

/// 纯函数：基于指定项目根目录异步/离线安全地列出 `@路径` 补全候选。
pub(crate) fn mention_candidates_for_root(root: &str, query: &str, limit: usize) -> Vec<String> {
    let root_path = std::path::Path::new(root);
    if !root_path.is_dir() {
        return Vec::new();
    }
    let normalized = query.replace('\\', "/");
    let (dir_part, name_part) = match normalized.rfind('/') {
        Some(idx) => (&normalized[..=idx], &normalized[idx + 1..]),
        None => ("", normalized.as_str()),
    };
    let base = if dir_part.is_empty() {
        root_path.to_path_buf()
    } else {
        root_path.join(dir_part.trim_end_matches('/'))
    };
    if !base.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = read_local_dir(&base) else {
        return Vec::new();
    };
    let needle = name_part.to_lowercase();
    let mut out: Vec<String> = entries
        .into_iter()
        .filter(|entry| {
            !entry.name.starts_with('.')
                && (needle.is_empty() || entry.name.to_lowercase().contains(&needle))
        })
        .map(|entry| {
            let mut rel = format!("{dir_part}{}", entry.name);
            if entry.is_dir {
                rel.push('/');
            }
            rel
        })
        .collect();
    out.truncate(limit);
    out
}

impl FmState {
    /// 输入框 `@路径` 补全：基于当前项目根目录列出匹配的相对路径。
    pub fn mention_candidates(&self, query: &str, limit: usize) -> Vec<String> {
        let Some(root) = self.active_project_path() else {
            return Vec::new();
        };
        mention_candidates_for_root(&root, query, limit)
    }

    /// 对齐 `arke-app-src/palette.rs`：以 `>` 开头搜索命令，否则模糊匹配常用位置与工作区。
    pub fn palette_candidates(&self, query: &str) -> Vec<PaletteCandidate> {
        let trimmed = query.trim();
        let command_table = [
            ("new_folder", "新建文件夹", "Ctrl+Shift+N"),
            ("toggle_dual", "切换双窗格", "分屏"),
            ("toggle_preview", "切换预览面板", "面板"),
            ("toggle_ops", "打开操作中心", "日志"),
            ("toggle_hidden", "显示 / 隐藏隐藏项", "Ctrl+H"),
            ("toggle_sidebar", "折叠 / 展开侧栏", "Ctrl+B"),
            ("open_settings", "打开设置", "偏好"),
            ("open_extensions_mcp", "拓展：MCP 服务管理", "MCP"),
            ("open_extensions_skills", "拓展：Skills 技能管理", "Skills"),
            ("open_onboarding", "重新打开新手引导", "教程"),
            ("open_terminal", "打开右侧终端", "终端"),
            ("new_worktree_chat", "在独立 Worktree 新建会话", "Git"),
            ("export_chat", "导出当前会话 Markdown", "导出"),
            ("show_shortcuts", "快捷键帮助", "帮助"),
            ("toggle_reduce_motion", "切换减少动画", "动效"),
            ("theme_dark", "主题：深邃暗色 (Dark)", "主题"),
            ("theme_gray", "主题：经典柔灰 (Gray)", "主题"),
            ("theme_light", "主题：明亮浅色 (Light)", "主题"),
            ("theme_jade", "主题：墨玉 (Jade)", "主题"),
            ("theme_paper", "主题：宣纸 (Paper)", "主题"),
            ("theme_mist", "主题：雾蓝 (Mist)", "主题"),
        ];
        if let Some(cmd_q) = trimmed.strip_prefix('>') {
            let needle = cmd_q.trim().to_lowercase();
            return command_table
                .into_iter()
                .filter(|(_, label, _)| needle.is_empty() || label.to_lowercase().contains(&needle))
                .map(|(id, label, hint)| PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Command(id),
                })
                .collect();
        }

        let needle = trimmed.to_lowercase();
        let needle_has_space = needle.contains(char::is_whitespace);
        let mut out = Vec::new();
        let matches = |text: &str| contains_ignore_case(text, &needle);

        // 真实 Space / 项目与新建对话入口
        for project in &self.host_projects {
            if project.archived {
                continue;
            }
            let project_name_matched = !needle.is_empty() && matches(&project.name);
            let new_chat_hit = needle.is_empty()
                || project_name_matched
                || matches("新建对话")
                || matches(&project.path)
                || matches("项目")
                || (needle_has_space && matches(&format!("新建对话 · {}", project.name)));
            if new_chat_hit {
                out.push(PaletteCandidate {
                    label: format!("新建对话 · {}", project.name),
                    hint: "项目",
                    target: PaletteTarget::NewChatInProject {
                        project_id: project.id,
                    },
                });
            }
            for session in &project.sessions {
                if session.archived {
                    continue;
                }
                if !needle.is_empty()
                    && !project_name_matched
                    && !matches(&session.title)
                    && !(needle_has_space
                        && matches(&format!("{} {}", session.title, project.name)))
                {
                    continue;
                }
                let waiting = if let Some(db_id) = session.db_session_id.as_ref() {
                    self.chat_threads
                        .get(db_id.as_str())
                        .is_some_and(|t| !t.pending_approvals.is_empty())
                } else {
                    let thread_key = FmState::session_chat_key(&project.name, &session.title, None);
                    self.chat_threads
                        .get(&thread_key)
                        .is_some_and(|t| !t.pending_approvals.is_empty())
                };
                out.push(PaletteCandidate {
                    label: format!("{} · {}", session.title, project.name),
                    hint: if waiting { "待审批" } else { "会话" },
                    target: PaletteTarget::OpenSession {
                        project_id: project.id,
                        session_id: session.id,
                    },
                });
            }
        }

        // 常用位置入口（真实项目已在上面按 host_projects 列出，不再保留占位项目）
        let places = [
            ("主页", "首页"),
            ("此电脑", "设备与驱动器"),
            ("WSL", "Linux 子系统"),
        ];
        for (label, hint) in places {
            if matches(label) || matches(hint) {
                out.push(PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Navigate(label.to_owned()),
                });
            }
        }

        // 不带 `>` 时也可直接搜索常用动作
        for (id, label, hint) in command_table {
            if !needle.is_empty() && matches(label) {
                out.push(PaletteCandidate {
                    label: label.to_owned(),
                    hint,
                    target: PaletteTarget::Command(id),
                });
            }
        }
        out
    }

    /// 打开 Agent 模板编辑器（`None` 为新增）。
    pub fn open_profile_editor(&mut self, profile: Option<&AgentProfileRecord>) {
        let mut name = TextFieldState::new("模板名称");
        let mut executable = TextFieldState::new("可执行文件（如 claude / codex / pi）");
        let mut model = TextFieldState::new("默认模型（可选）");
        let mut extra_args = TextFieldState::new("附加参数（空格分隔，可选）");
        let (profile_id, kind, permission_mode) = match profile {
            Some(p) => {
                name.set_value(p.name.clone());
                executable.set_value(p.executable.clone());
                if let Some(m) = p.default_model.as_ref() {
                    model.set_value(m.clone());
                }
                if !p.extra_args.is_empty() {
                    extra_args.set_value(p.extra_args.join(" "));
                }
                (Some(p.id.clone()), p.kind, p.permission_mode)
            }
            None => (None, AgentKind::Claude, PermissionMode::Manual),
        };
        self.overlay = Some(FmOverlay::ProfileEditorModal(Box::new(
            ProfileEditorState {
                profile_id,
                kind,
                name,
                executable,
                model,
                extra_args,
                permission_mode,
                focus: 0,
                error: None,
            },
        )));
    }
}

fn contains_ignore_case(haystack: &str, needle_lower: &str) -> bool {
    if needle_lower.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle_lower.is_ascii() {
        let nb = needle_lower.as_bytes();
        return haystack
            .as_bytes()
            .windows(nb.len())
            .any(|w| w.eq_ignore_ascii_case(nb));
    }
    haystack.to_lowercase().contains(needle_lower)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_ignore_case_handles_ascii_and_unicode() {
        assert!(contains_ignore_case("ArcPi", ""));
        assert!(contains_ignore_case("ArcPi Workspace", "pi work"));
        assert!(!contains_ignore_case("ArcPi", "missing"));
        assert!(contains_ignore_case("Café 会话", "café 会话"));
    }

    #[test]
    fn palette_candidates_matches_cross_field_query_and_pending_badge() {
        let mut state = FmState::new();
        let db_id = SessionId::new_v7();
        let mut thread = ChatThread::live_for("");
        thread.pending_approvals.push(PendingApproval {
            external_request_id: "req-1".to_owned(),
            kind_label: "命令".to_owned(),
            summary: "test".to_owned(),
            details: String::new(),
            raw_details_json: "{}".to_owned(),
            safety_warning: None,
            expanded: false,
        });
        state.chat_threads.insert(db_id.as_str().to_owned(), thread);
        state.host_projects = vec![HostProject {
            id: 42,
            host: HostKind::ThisPc,
            name: "AlphaProj".to_owned(),
            path: "E:\\work\\AlphaProj".to_owned(),
            updated_rank: 1,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![ProjectSession {
                id: 99,
                title: "FixLogin".to_owned(),
                agent: "Claude".to_owned(),
                created_rank: 1,
                active_rank: 1,
                pinned: false,
                archived: false,
                db_session_id: Some(db_id),
            }],
        }];

        let all = state.palette_candidates("");
        let sess_item = all
            .iter()
            .find(|c| c.label == "FixLogin · AlphaProj")
            .expect("session item");
        assert_eq!(sess_item.hint, "待审批");

        let cross = state.palette_candidates("fixlogin alphaproj");
        assert!(cross.iter().any(|c| c.label == "FixLogin · AlphaProj"));
    }
}
