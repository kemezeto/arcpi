//! `FmState` 工作区、侧栏项目/会话、目录缓存与命令面板相关方法（自 `fm_state.rs` 纯结构拆分）。

use super::*;

impl FmState {
    /// 当前对话关联的项目目录：优先按激活会话标签的线程键解析所属项目，
    /// 新建对话页或未匹配时回退到新对话草稿所选项目。
    pub fn active_project_path(&self) -> Option<String> {
        let tab = self.active_tab();
        if tab.is_chat_tab() {
            if let Some(path) = self.project_path_for_chat_key(tab.chat_key()) {
                return Some(path);
            }
        }
        self.new_chat
            .project_id
            .and_then(|pid| self.host_project_by_id(pid))
            .map(|p| p.path.clone())
    }

    /// 切换右侧拓展面板：同模式已打开且激活时收起（保留标签），否则切换/新建对应标签。
    pub fn toggle_right_panel_mode(&mut self, mode: RightPanelMode) {
        if self.right_panel.open
            && !self.right_panel.tabs.is_empty()
            && self.right_panel.active_mode() == mode
        {
            self.right_panel.open = false;
            return;
        }
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        if let Some(idx) = self.right_panel.tabs.iter().position(|t| t.mode == mode) {
            self.right_panel.active_tab_idx = idx;
        } else if mode != RightPanelMode::Launcher
            && self.right_panel.active_mode() == RightPanelMode::Launcher
        {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.mode = mode;
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = None;
            }
        } else {
            self.right_panel.alloc_tab(mode);
        }
        if mode == RightPanelMode::Files
            && self
                .right_panel
                .active_tab()
                .is_some_and(|t| t.browse_path.is_none())
        {
            let root = self.active_project_path();
            self.refresh_right_panel_files(root);
        }
    }

    /// 展开右侧拓展面板：保留已有标签与当前激活页；若无任何标签则自动创建启动页（新建面板）。
    pub fn open_right_panel(&mut self) {
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        if self.right_panel.active_mode() == RightPanelMode::Files
            && self
                .right_panel
                .active_tab()
                .is_some_and(|t| t.browse_path.is_none())
        {
            let root = self.active_project_path();
            self.refresh_right_panel_files(root);
        }
    }

    /// 面板顶栏 `+` 按钮：复用已有空启动页标签，否则新建一个启动页标签并激活。
    pub fn open_right_panel_launcher(&mut self) {
        self.right_panel.open = true;
        if let Some(idx) = self
            .right_panel
            .tabs
            .iter()
            .position(|t| t.mode == RightPanelMode::Launcher)
        {
            self.right_panel.active_tab_idx = idx;
        } else {
            self.right_panel.alloc_tab(RightPanelMode::Launcher);
        }
    }

    /// 从启动页打开功能：`Launcher` 原地替换；非多开模式复用已有标签并移除多余启动页。
    pub fn set_right_panel_mode(&mut self, mode: RightPanelMode) {
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        let prev_idx = self.right_panel.active_tab_idx;
        let prev_was_launcher = self.right_panel.active_mode() == RightPanelMode::Launcher;

        if !mode.allows_multiple() {
            if let Some(existing_idx) = self.right_panel.tabs.iter().position(|t| t.mode == mode) {
                self.right_panel.active_tab_idx = existing_idx;
                if prev_was_launcher && prev_idx != existing_idx {
                    self.right_panel.tabs.remove(prev_idx);
                    if prev_idx < self.right_panel.active_tab_idx {
                        self.right_panel.active_tab_idx -= 1;
                    }
                }
                return;
            }
        }

        if prev_was_launcher {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.mode = mode;
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = None;
            }
        } else {
            self.right_panel.alloc_tab(mode);
        }

        if mode == RightPanelMode::Files
            && self
                .right_panel
                .active_tab()
                .is_some_and(|t| t.browse_path.is_none())
        {
            let root = self.active_project_path();
            self.refresh_right_panel_files(root);
        }
    }

    pub fn select_right_panel_tab(&mut self, idx: usize) {
        if idx < self.right_panel.tabs.len() {
            self.right_panel.active_tab_idx = idx;
        }
    }

    /// 拖拽重排右侧拓展栏标签，并保持当前激活标签不丢失。
    pub fn reorder_right_panel_tab(&mut self, from: usize, to: usize) {
        let len = self.right_panel.tabs.len();
        if from >= len || to >= len || from == to {
            return;
        }
        let active_id = self
            .right_panel
            .tabs
            .get(self.right_panel.active_tab_idx)
            .map(|t| t.id);
        let tab = self.right_panel.tabs.remove(from);
        self.right_panel.tabs.insert(to, tab);
        if let Some(active_id) = active_id {
            if let Some(idx) = self.right_panel.tabs.iter().position(|t| t.id == active_id) {
                self.right_panel.active_tab_idx = idx;
            }
        }
    }

    /// 关闭除 `keep_idx` 外的其他右侧标签（调用方负责先停止相关终端进程）。
    pub fn close_right_panel_other_tabs(&mut self, keep_idx: usize) {
        if keep_idx >= self.right_panel.tabs.len() {
            return;
        }
        let kept = self.right_panel.tabs.remove(keep_idx);
        self.right_panel.tabs.clear();
        self.right_panel.tabs.push(kept);
        self.right_panel.active_tab_idx = 0;
    }

    /// 关闭 `idx` 右侧的所有标签（调用方负责先停止相关终端进程）。
    pub fn close_right_panel_tabs_to_right(&mut self, idx: usize) {
        if idx + 1 >= self.right_panel.tabs.len() {
            return;
        }
        self.right_panel.tabs.truncate(idx + 1);
        if self.right_panel.active_tab_idx > idx {
            self.right_panel.active_tab_idx = idx;
        }
    }

    /// 关闭指定拓展栏标签；关闭最后一个标签时自动收起面板。
    pub fn close_right_panel_tab(&mut self, idx: usize) {
        if idx >= self.right_panel.tabs.len() {
            return;
        }
        self.right_panel.tabs.remove(idx);
        if self.right_panel.tabs.is_empty() {
            self.right_panel.open = false;
            self.right_panel.solo_mode = false;
            self.right_panel.active_tab_idx = 0;
        } else if idx < self.right_panel.active_tab_idx {
            self.right_panel.active_tab_idx -= 1;
        } else if self.right_panel.active_tab_idx >= self.right_panel.tabs.len() {
            self.right_panel.active_tab_idx = self.right_panel.tabs.len() - 1;
        }
    }

    pub fn close_right_panel(&mut self) {
        self.right_panel.open = false;
        self.right_panel.solo_mode = false;
    }

    /// 切换右侧面板独享模式（隐藏主对话区、保留侧边栏与全宽右侧面板）。
    pub fn toggle_right_panel_solo(&mut self) {
        if self.right_panel.solo_mode {
            self.right_panel.solo_mode = false;
            return;
        }
        self.right_panel.open = true;
        self.right_panel.ensure_non_empty();
        self.right_panel.solo_mode = true;
    }

    pub fn toggle_right_panel_expand(&mut self) {
        self.right_panel.custom_width = None;
        self.right_panel.expanded = !self.right_panel.expanded;
    }

    pub fn refresh_right_panel_files(&mut self, target_dir: Option<String>) {
        self.right_panel.ensure_non_empty();
        let cur_dir = self
            .right_panel
            .active_tab()
            .and_then(|t| t.browse_path.clone());
        let Some(dir_str) = target_dir
            .or(cur_dir)
            .or_else(|| self.active_project_path())
        else {
            if let Some(tab) = self.right_panel.active_tab_mut() {
                tab.browse_path = None;
                tab.entries.clear();
                tab.load_error = Some("当前未关联本地项目目录".to_owned());
            }
            return;
        };
        let path = std::path::Path::new(&dir_str);
        let result = read_local_dir_limited(path);
        if let Some(tab) = self.right_panel.active_tab_mut() {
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
        }
    }

    pub fn navigate_right_panel_parent(&mut self) {
        let Some(cur) = self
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
                self.refresh_right_panel_files(Some(parent_str));
            }
        }
    }

    /// 切换或新建真实本地 Git 分支（通过 `arcpi_core::checkout_or_create_branch` 安全执行）。
    pub fn switch_or_create_chat_branch(&mut self, key: &str, raw_name: &str, create: bool) {
        let repo_path = self
            .chat_threads
            .get(key)
            .and_then(|t| t.git_repo_path.clone());
        let Some(dir_str) = repo_path else {
            self.set_chat_git_branch(key, raw_name.trim().to_owned());
            return;
        };
        let dir = std::path::Path::new(&dir_str);
        match arcpi_core::checkout_or_create_branch(dir, raw_name, create) {
            Ok(()) => {
                let info = arcpi_core::detect_git_repo(dir);
                if let Some(t) = self.chat_threads.get_mut(key) {
                    t.apply_git_info(&dir_str, info);
                    t.git_search.clear();
                    t.git_search_focused = false;
                }
                let action = if create {
                    "已创建并切换分支"
                } else {
                    "已切换分支"
                };
                self.toast = Some(ToastNotice {
                    message: format!("{action}「{}」", raw_name.trim()),
                    can_undo: false,
                });
            }
            Err(err) => {
                self.toast = Some(ToastNotice {
                    message: err.message,
                    can_undo: false,
                });
            }
        }
    }

    pub fn submit_chat_reply(&mut self) -> bool {
        let text = self.chat_reply_input.value.trim().to_owned();
        if text.is_empty() || self.active_tab().agent.is_none() {
            return false;
        }
        let key = self.active_tab().chat_key().to_owned();
        let trace_id = self.next_id;
        self.next_id += 2;
        let thread = self
            .chat_threads
            .entry(key)
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.items.push(ChatMessageItem::User {
            text: text.clone(),
            source: "DESKTOP-C0OPL7K".to_owned(),
            timestamp: "刚刚".to_owned(),
        });
        thread.items.push(ChatMessageItem::Trace(TraceGroup {
            id: trace_id,
            summary: "思考 1 次 · 运行了 1 条命令".to_owned(),
            expanded: false,
            steps: vec![
                TraceStep::simple(
                    trace_id + 100,
                    TraceKind::Thought,
                    "思考",
                    &format!("Processed follow-up: {text}"),
                    Some("0.8s"),
                ),
                TraceStep::simple(
                    trace_id + 101,
                    TraceKind::RunCommand,
                    "运行了",
                    "cargo check --workspace --offline",
                    Some("420ms"),
                ),
            ],
        }));
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![
                (false, "已收到指令：".to_owned()),
                (true, text),
                (false, "（当前未接入真实 Agent 进程）。".to_owned()),
            ],
            meta: "刚刚 · 用时 1.2 秒 · 1.4k token".to_owned(),
            changes: None,
        });
        thread.context_pct = (thread.context_pct + 2).min(95);
        thread.sync_nav_items();
        thread.nav_active_idx = thread.nav_items.len().saturating_sub(1);
        self.chat_reply_input.clear();
        true
    }

    pub fn open_session_tab(&mut self, project_name: &str, session_title: &str, agent: &str) {
        let old_key = self.active_tab().chat_key().to_owned();
        let target = format!("{project_name}/{session_title}");
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::Workspace && t.chat_key() == target)
        {
            let tab_id = self.tabs[idx].id;
            if self.is_split_active() && self.tiled_panes.contains(&tab_id) {
                self.focus_pane_tab(tab_id);
            } else {
                self.clear_split();
                self.active_tab_idx = idx;
            }
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs
                .push(PaneTab::new_session(id, project_name, session_title, agent));
            self.active_tab_idx = self.tabs.len() - 1;
            self.clear_split();
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.search_query.clear();
        self.sync_settings_flag();

        // 打开会话标签时仅做内存初始化，绝不在 UI 主线程同步 spawn git.exe
        self.chat_threads.entry(target).or_insert_with(|| {
            let mut thread = ChatThread::sample_for("开始实现吧");
            thread.sync_nav_items();
            thread
        });
    }

    pub fn navigate_current(&mut self, target: impl Into<String>) {
        let old_key = self.active_tab().chat_key().to_owned();
        let t = target.into();
        let is_secondary = self.dual_pane_enabled && self.focused_secondary;
        if !is_secondary
            && (self.active_tab().kind == TabKind::Settings || self.active_tab().is_chat_tab())
        {
            if let Some(idx) = self
                .tabs
                .iter()
                .rposition(|tab| {
                    tab.kind == TabKind::Workspace && tab.agent.is_none() && tab.path == t
                })
                .or_else(|| {
                    self.tabs
                        .iter()
                        .rposition(|tab| tab.kind == TabKind::Workspace && tab.agent.is_none())
                })
            {
                self.active_tab_idx = idx;
            } else {
                let id = self.next_id;
                self.next_id += 1;
                self.tabs.push(PaneTab::new(id, t.clone()));
                self.active_tab_idx = self.tabs.len() - 1;
            }
            let target_id = self.active_tab().id;
            if self.is_split_active() && !self.tiled_panes.contains(&target_id) {
                self.clear_split();
            }
        }
        self.settings_open = false;
        self.settings.search_focused = false;
        self.new_chat.focused = false;
        let cache_key = t.clone();
        if is_secondary {
            if self.secondary_path != t {
                self.secondary_history
                    .truncate(self.secondary_history_idx + 1);
                self.secondary_history.push(t.clone());
                self.secondary_history_idx = self.secondary_history.len() - 1;
                self.secondary_path = t;
            }
            self.secondary_selected = None;
        } else {
            let tab = self.active_tab_mut();
            tab.agent = None;
            tab.thread_key = None;
            tab.navigate(t);
        }
        self.search_query.clear();
        self.invalidate_dir_cache(Some(cache_key.as_str()));
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
    }

    pub fn open_new_tab(&mut self, path: impl Into<String>) {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new(id, path));
        self.active_tab_idx = self.tabs.len() - 1;
        self.focused_secondary = false;
        self.sync_settings_flag();
    }

    pub fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        let old_key = self.active_tab().chat_key().to_owned();
        let removed = self.tabs.remove(idx);
        let removed_id = removed.id;
        self.chat_drafts.remove(removed.chat_key());
        self.close_pane_tab(removed_id);
        if self.active_tab_idx >= self.tabs.len() {
            self.active_tab_idx = self.tabs.len() - 1;
        } else if idx < self.active_tab_idx {
            self.active_tab_idx -= 1;
        }
        if self.is_split_active() && !self.tiled_panes.contains(&self.active_tab().id) {
            if let Some(first) = self.tiled_panes.first().copied() {
                self.focus_pane_tab(first);
            }
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.sync_settings_flag();
    }

    pub fn set_tab_strip_place(&mut self, place: TabStripPlace) {
        self.settings.tab_strip_place = place;
        if place == TabStripPlace::TitleBar {
            self.search_focused = false;
        }
    }

    pub fn move_sidebar_section(&mut self, idx: usize, delta: isize) {
        let target = idx as isize + delta;
        if target < 0 || target as usize >= self.sidebar_sections.len() {
            return;
        }
        self.sidebar_sections.swap(idx, target as usize);
    }

    pub fn host_sort_mode(&self, host: HostKind) -> ProjectSortMode {
        match host {
            HostKind::ThisPc => self.this_pc_sort,
            HostKind::Wsl => self.wsl_sort,
        }
    }

    pub fn set_host_sort_mode(&mut self, host: HostKind, mode: ProjectSortMode) {
        match host {
            HostKind::ThisPc => self.this_pc_sort = mode,
            HostKind::Wsl => self.wsl_sort = mode,
        }
    }

    pub fn visible_host_projects(&self, host: HostKind) -> Vec<&HostProject> {
        let mut items: Vec<&HostProject> = self
            .host_projects
            .iter()
            .filter(|p| p.remote_host_id.is_none() && p.host == host && !p.archived)
            .collect();
        let mode = self.host_sort_mode(host);
        items.sort_by(|a, b| {
            let pin_ord = b.pinned_local.cmp(&a.pinned_local);
            if pin_ord != std::cmp::Ordering::Equal {
                return pin_ord;
            }
            match mode {
                ProjectSortMode::Recent => b.updated_rank.cmp(&a.updated_rank),
                ProjectSortMode::Manual => std::cmp::Ordering::Equal,
            }
        });
        items
    }

    pub fn visible_remote_host_projects<'a>(&'a self, host_id: &str) -> Vec<&'a HostProject> {
        let mut items: Vec<&HostProject> = self
            .host_projects
            .iter()
            .filter(|p| p.remote_host_id.as_deref() == Some(host_id) && !p.archived)
            .collect();
        items.sort_by(|a, b| {
            let pin_ord = b.pinned_local.cmp(&a.pinned_local);
            if pin_ord != std::cmp::Ordering::Equal {
                return pin_ord;
            }
            b.updated_rank.cmp(&a.updated_rank)
        });
        items
    }

    pub fn global_pinned_projects(&self) -> Vec<&HostProject> {
        self.host_projects
            .iter()
            .filter(|p| p.pinned_global && !p.archived)
            .collect()
    }

    pub fn is_session_pinned_to_favorites(&self, chat_key: &str) -> bool {
        self.pinned_favorite_sessions
            .iter()
            .any(|item| item.chat_key == chat_key)
    }

    /// 固定会话到左侧栏「常用」区块；按 `chat_key` 去重并自动展开「常用」。
    pub fn pin_session_to_favorites(
        &mut self,
        item: crate::pinned_favorites::PinnedFavoriteSession,
    ) -> bool {
        if self.is_session_pinned_to_favorites(&item.chat_key) {
            return false;
        }
        self.pinned_favorite_sessions.push(item);
        if let Some(sec) = self
            .sidebar_sections
            .iter_mut()
            .find(|s| s.id == SidebarSectionId::Favorites)
        {
            sec.visible = true;
            sec.expanded = true;
        }
        true
    }

    pub fn unpin_session_from_favorites(&mut self, chat_key: &str) -> bool {
        let before = self.pinned_favorite_sessions.len();
        self.pinned_favorite_sessions
            .retain(|item| item.chat_key != chat_key);
        self.pinned_favorite_sessions.len() != before
    }

    /// 将指定顶部会话标签解析为可固定的常用会话信息（仅 `Workspace` 且有 Agent 的标签）。
    pub fn pinned_session_for_tab(
        &self,
        idx: usize,
    ) -> Option<crate::pinned_favorites::PinnedFavoriteSession> {
        let tab = self.tabs.get(idx)?;
        if tab.kind != TabKind::Workspace {
            return None;
        }
        let agent = tab.agent.clone()?;
        let chat_key = tab.chat_key();
        // 直接借用对话线程中的会话 ID，避免每标签额外克隆一次 `SessionId`。
        let db_session_id = self
            .chat_threads
            .get(chat_key)
            .and_then(|t| t.db_session_id.as_ref());
        let target_db_session_id = db_session_id.map(SessionId::as_str);
        let project_name =
            Self::project_name_for_chat(&self.host_projects, target_db_session_id, chat_key)
                .map(str::to_owned)
                .or_else(|| tab.path.split('/').next().map(str::to_owned))
                .unwrap_or_default();
        Some(crate::pinned_favorites::PinnedFavoriteSession {
            chat_key: chat_key.to_owned(),
            title: tab.display_title(),
            agent,
            project_name,
            db_session_id: db_session_id.map(|id| id.as_str().to_owned()),
        })
    }

    /// 按 `host_projects` 原顺序返回首个命中会话所属项目名（无堆分配）：
    /// 语义等价于原 `db_session_id 命中 || session_chat_key(项目名, 标题, 会话 ID) == chat_key`，
    /// 但不再为每个被扫描会话分配临时字符串。项目名前缀重叠（如 `team/app` 与 `team`）
    /// 也必须严格按列表顺序取首个命中，不能按 `path` 首段提前收窄。
    fn project_name_for_chat<'a>(
        host_projects: &'a [HostProject],
        target_db_session_id: Option<&str>,
        chat_key: &str,
    ) -> Option<&'a str> {
        let key = chat_key.as_bytes();
        let same_key = target_db_session_id == Some(chat_key);
        let target_bytes = target_db_session_id.map(str::as_bytes);
        // 无 db_session_id 的会话只能由 `format!("{项目名}/{标题}") == chat_key` 命中；
        // 目标键不含 `/` 时不可能命中，可整体跳过。
        let none_can_match = key.contains(&b'/');
        for project in host_projects {
            let name_bytes = project.name.as_bytes();
            for session in &project.sessions {
                match session.db_session_id.as_ref() {
                    Some(session_id) => {
                        let sid = session_id.as_str().as_bytes();
                        // 真实会话标签中 chat_key 通常就是 db_session_id 字符串，此时两个条件等价。
                        let hit = if same_key {
                            Self::fast_bytes_eq(sid, key)
                        } else {
                            target_bytes.is_some_and(|target| Self::fast_bytes_eq(sid, target))
                                || Self::fast_bytes_eq(sid, key)
                        };
                        if hit {
                            return Some(project.name.as_str());
                        }
                    }
                    None if none_can_match => {
                        let title = session.title.as_bytes();
                        if key.len()
                            == name_bytes
                                .len()
                                .saturating_add(1)
                                .saturating_add(title.len())
                            && key.starts_with(name_bytes)
                            && key.get(name_bytes.len()) == Some(&b'/')
                            && key.get(name_bytes.len() + 1..) == Some(title)
                        {
                            return Some(project.name.as_str());
                        }
                    }
                    None => {}
                }
            }
        }
        None
    }

    /// 字节相等快速路径：先比长度与末尾字节，避免对同一前缀的会话 ID 反复调用 `memcmp`。
    fn fast_bytes_eq(a: &[u8], b: &[u8]) -> bool {
        let len = a.len();
        if len != b.len() {
            return false;
        }
        if len == 0 {
            return true;
        }
        if a[len - 1] != b[len - 1] {
            return false;
        }
        if len > 1 && a[len - 2] != b[len - 2] {
            return false;
        }
        a == b
    }

    /// 关闭除 `keep_idx` 外的所有顶部标签页。
    pub fn close_other_tabs(&mut self, keep_idx: usize) {
        if keep_idx >= self.tabs.len() || self.tabs.len() <= 1 {
            return;
        }
        let kept = self.tabs.remove(keep_idx);
        let kept_id = kept.id;
        for removed in self.tabs.drain(..) {
            self.chat_drafts.remove(removed.chat_key());
        }
        self.tabs.push(kept);
        self.active_tab_idx = 0;
        self.clear_split();
        self.focused_secondary = false;
        self.last_chat_tab_id = Some(kept_id);
        self.sync_settings_flag();
    }

    pub fn host_project_by_id(&self, id: u64) -> Option<&HostProject> {
        self.host_projects.iter().find(|p| p.id == id)
    }

    pub fn toggle_host_project_expand(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.expanded = !p.expanded;
        }
    }

    pub fn toggle_project_pin_local(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.pinned_local = !p.pinned_local;
            let action = if p.pinned_local {
                "已置顶到顶部"
            } else {
                "已取消项目置顶"
            };
            let name = p.name.clone();
            self.record_op(action, name.clone());
            self.toast = Some(ToastNotice {
                message: format!("{action}「{name}」"),
                can_undo: false,
            });
        }
    }

    pub fn toggle_project_pin_global(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.pinned_global = !p.pinned_global;
            let action = if p.pinned_global {
                "已全局置顶至常用"
            } else {
                "已从常用取消置顶"
            };
            let name = p.name.clone();
            self.record_op(action, name.clone());
            self.toast = Some(ToastNotice {
                message: format!("{action}「{name}」"),
                can_undo: false,
            });
        }
    }

    pub fn add_host_project(&mut self, host: HostKind, raw_input: String) -> Option<u64> {
        let trimmed = raw_input.trim();
        if trimmed.is_empty() {
            return None;
        }
        // 若已存在同主机同路径项目则直接恢复显示并复用，避免重复条目
        let existing_id = self
            .host_projects
            .iter()
            .find(|p| p.host == host && same_host_path(&p.path, trimmed))
            .map(|p| p.id);
        if let Some(eid) = existing_id {
            if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == eid) {
                p.archived = false;
                let name = p.name.clone();
                if let Some(sec) = self
                    .sidebar_sections
                    .iter_mut()
                    .find(|s| s.id == host.section_id())
                {
                    sec.expanded = true;
                }
                self.toast = Some(ToastNotice {
                    message: format!("项目「{name}」已存在，已定位到列表中"),
                    can_undo: false,
                });
            }
            return Some(eid);
        }
        let name = trimmed
            .trim_end_matches(['\\', '/'])
            .rsplit(['\\', '/'])
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed)
            .to_owned();
        let id = 1000 + self.next_id;
        self.next_id += 1;
        self.project_rank_seq += 1;
        let rank = self.project_rank_seq;
        let project = HostProject {
            id,
            host,
            name: name.clone(),
            path: trimmed.to_owned(),
            updated_rank: rank,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: false,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: Vec::new(),
        };
        self.host_projects.push(project);
        if let Some(sec) = self
            .sidebar_sections
            .iter_mut()
            .find(|s| s.id == host.section_id())
        {
            sec.expanded = true;
        }
        self.record_op("打开项目", format!("{} · {}", host.label(), name));
        self.toast = Some(ToastNotice {
            message: format!("已添加项目「{name}」"),
            can_undo: false,
        });
        Some(id)
    }

    pub fn rename_host_project(&mut self, id: u64, new_name: String) -> bool {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            let old = p.name.clone();
            p.name = trimmed.to_owned();
            self.record_op("重命名项目", format!("{old} → {trimmed}"));
            self.toast = Some(ToastNotice {
                message: format!("已重命名为「{trimmed}」"),
                can_undo: false,
            });
            return true;
        }
        false
    }

    pub fn archive_host_project(&mut self, id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == id) {
            p.archived = true;
            let name = p.name.clone();
            self.undo_stack
                .push(UndoAction::RestoreArchivedProject { project_id: id });
            self.record_op("归档项目", name.clone());
            self.toast = Some(ToastNotice {
                message: format!("已归档「{name}」"),
                can_undo: true,
            });
        }
    }

    pub fn delete_host_project(&mut self, id: u64) {
        if let Some(pos) = self.host_projects.iter().position(|p| p.id == id) {
            let removed = self.host_projects.remove(pos);
            let name = removed.name.clone();
            self.undo_stack
                .push(UndoAction::RestoreDeletedProject { project: removed });
            self.record_op("删除项目", name.clone());
            self.toast = Some(ToastNotice {
                message: format!("已删除「{name}」"),
                can_undo: true,
            });
        }
    }

    /// 手动拖动排序：将 `dragged_id` 移动到 `target_id` 所在位置，并自动切为 `Manual` 模式。
    pub fn reorder_host_project(&mut self, host: HostKind, dragged_id: u64, target_id: u64) {
        if dragged_id == target_id {
            return;
        }
        let Some(from_idx) = self
            .host_projects
            .iter()
            .position(|p| p.id == dragged_id && p.host == host)
        else {
            return;
        };
        let Some(to_idx) = self
            .host_projects
            .iter()
            .position(|p| p.id == target_id && p.host == host)
        else {
            return;
        };
        let item = self.host_projects.remove(from_idx);
        self.host_projects.insert(to_idx, item);
        self.set_host_sort_mode(host, ProjectSortMode::Manual);
    }

    pub fn visible_sessions_for(project: &HostProject) -> Vec<&ProjectSession> {
        let mut items: Vec<&ProjectSession> = project
            .sessions
            .iter()
            .filter(|s| project.show_archived_sessions || !s.archived)
            .collect();
        match project.session_sort {
            SessionSortMode::Name => {
                // 预计算小写标题键，避免比较器内为每次比较分配两个 String。
                let mut keyed: Vec<(String, &ProjectSession)> = items
                    .into_iter()
                    .map(|s| (s.title.to_lowercase(), s))
                    .collect();
                keyed.sort_by(|a, b| b.1.pinned.cmp(&a.1.pinned).then_with(|| a.0.cmp(&b.0)));
                keyed.into_iter().map(|(_, s)| s).collect()
            }
            SessionSortMode::RecentActive => {
                items.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| b.active_rank.cmp(&a.active_rank))
                });
                items
            }
            SessionSortMode::CreatedTime => {
                items.sort_by(|a, b| {
                    b.pinned
                        .cmp(&a.pinned)
                        .then_with(|| b.created_rank.cmp(&a.created_rank))
                });
                items
            }
            SessionSortMode::Custom => {
                items.sort_by_key(|a| std::cmp::Reverse(a.pinned));
                items
            }
        }
    }

    pub fn create_session_in_project(&mut self, project_id: u64, agent: &str) -> Option<u64> {
        let sid = 6000 + self.next_id;
        self.next_id += 1;
        self.project_rank_seq += 1;
        let rank = self.project_rank_seq;
        let project = self.host_projects.iter_mut().find(|p| p.id == project_id)?;
        let idx = project.sessions.len() + 1;
        let title = format!("新会话 {idx}");
        let proj_name = project.name.clone();
        project.expanded = true;
        project.sessions.insert(
            0,
            ProjectSession {
                id: sid,
                title: title.clone(),
                agent: agent.to_owned(),
                created_rank: rank,
                active_rank: rank,
                pinned: false,
                archived: false,
                db_session_id: None,
            },
        );
        self.record_op("新建会话", format!("{proj_name} · {title}"));
        Some(sid)
    }

    pub fn set_project_session_sort(&mut self, project_id: u64, mode: SessionSortMode) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            p.session_sort = mode;
        }
    }

    pub fn toggle_project_show_archived(&mut self, project_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            p.show_archived_sessions = !p.show_archived_sessions;
        }
    }

    pub fn toggle_session_pin(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                s.pinned = !s.pinned;
                let title = s.title.clone();
                let label = if s.pinned {
                    "已置顶会话"
                } else {
                    "已取消置顶会话"
                };
                self.record_op(label, title.clone());
                self.toast = Some(ToastNotice {
                    message: format!("{label}「{title}」"),
                    can_undo: false,
                });
            }
        }
    }

    pub fn rename_session(&mut self, project_id: u64, session_id: u64, new_title: String) -> bool {
        let trimmed = new_title.trim();
        if trimmed.is_empty() {
            return false;
        }
        let mut renamed: Option<(String, String, Option<String>)> = None;
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            let project_name = p.name.clone();
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                let old = s.title.clone();
                let db_key = s.db_session_id.as_ref().map(|id| id.as_str().to_owned());
                s.title = trimmed.to_owned();
                renamed = Some((project_name, old, db_key));
            }
        }
        let Some((project_name, old, db_key)) = renamed else {
            return false;
        };
        let old_path = format!("{project_name}/{old}");
        let new_path = format!("{project_name}/{trimmed}");
        for tab in &mut self.tabs {
            if tab.agent.is_none() {
                continue;
            }
            let matches = match db_key.as_deref() {
                Some(k) => {
                    tab.thread_key.as_deref() == Some(k)
                        || (tab.thread_key.is_none() && tab.path == old_path)
                }
                None => tab.thread_key.is_none() && tab.path == old_path,
            };
            if matches {
                tab.path = new_path.clone();
            }
        }
        if db_key.is_none() && old_path != new_path {
            if let Some(thread) = self.chat_threads.remove(&old_path) {
                self.chat_threads.entry(new_path.clone()).or_insert(thread);
            }
        }
        for fav in &mut self.pinned_favorite_sessions {
            let matches = match db_key.as_deref() {
                Some(k) => {
                    fav.db_session_id.as_deref() == Some(k)
                        || fav.chat_key == k
                        || (fav.db_session_id.is_none()
                            && (fav.chat_key == old_path
                                || (fav.project_name == project_name && fav.title == old)))
                }
                None => {
                    fav.db_session_id.is_none()
                        && (fav.chat_key == old_path
                            || (fav.project_name == project_name && fav.title == old))
                }
            };
            if matches {
                fav.title = trimmed.to_owned();
                if fav.chat_key == old_path {
                    fav.chat_key = new_path.clone();
                }
                if fav.db_session_id.is_none() {
                    fav.db_session_id = db_key.clone();
                }
            }
        }
        self.record_op("重命名会话", format!("{old} → {trimmed}"));
        true
    }

    fn match_favorite_session_in_projects<'a>(
        projects: &'a [HostProject],
        fav: &crate::pinned_favorites::PinnedFavoriteSession,
    ) -> Option<(&'a HostProject, &'a ProjectSession)> {
        if let Some(raw_id) = fav
            .db_session_id
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            if let Some(hit) = projects.iter().find_map(|p| {
                p.sessions
                    .iter()
                    .find(|s| {
                        s.db_session_id
                            .as_ref()
                            .is_some_and(|id| id.as_str() == raw_id)
                    })
                    .map(|s| (p, s))
            }) {
                return Some(hit);
            }
        }
        if let Some(hit) = projects.iter().find_map(|p| {
            p.sessions
                .iter()
                .find(|s| {
                    s.db_session_id
                        .as_ref()
                        .is_some_and(|id| id.as_str() == fav.chat_key)
                })
                .map(|s| (p, s))
        }) {
            return Some(hit);
        }
        projects.iter().find_map(|p| {
            p.sessions
                .iter()
                .find(|s| {
                    let key = format!("{}/{}", p.name, s.title);
                    key == fav.chat_key || (p.name == fav.project_name && s.title == fav.title)
                })
                .map(|s| (p, s))
        })
    }

    /// 解析常用栏固定会话的最新标题（优先取 `host_projects` 中的权威标题）。
    pub fn resolved_favorite_session_title(
        &self,
        fav: &crate::pinned_favorites::PinnedFavoriteSession,
    ) -> String {
        Self::match_favorite_session_in_projects(&self.host_projects, fav)
            .map(|(_, s)| s.title.clone())
            .unwrap_or_else(|| fav.title.clone())
    }

    /// 用 `host_projects` 中权威的会话标题校准 `pinned_favorite_sessions`（并回填缺失 `db_session_id`）。
    pub fn sync_pinned_favorite_titles(&mut self) {
        let projects = &self.host_projects;
        for fav in &mut self.pinned_favorite_sessions {
            if let Some((p, s)) = Self::match_favorite_session_in_projects(projects, fav) {
                if fav.title != s.title {
                    fav.title = s.title.clone();
                }
                if fav.project_name != p.name {
                    fav.project_name = p.name.clone();
                }
                if fav.db_session_id.is_none() {
                    fav.db_session_id = s.db_session_id.as_ref().map(|id| id.as_str().to_owned());
                }
            }
        }
    }

    pub fn toggle_session_archive(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(s) = p.sessions.iter_mut().find(|s| s.id == session_id) {
                s.archived = !s.archived;
                let title = s.title.clone();
                if s.archived {
                    self.undo_stack.push(UndoAction::RestoreArchivedSession {
                        project_id,
                        session_id,
                    });
                    self.record_op("归档会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已归档会话「{title}」"),
                        can_undo: true,
                    });
                } else {
                    self.record_op("恢复归档会话", title.clone());
                    self.toast = Some(ToastNotice {
                        message: format!("已取消归档「{title}」"),
                        can_undo: false,
                    });
                }
            }
        }
    }

    pub fn delete_session(&mut self, project_id: u64, session_id: u64) {
        if let Some(p) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(pos) = p.sessions.iter().position(|s| s.id == session_id) {
                let removed = p.sessions.remove(pos);
                let title = removed.title.clone();
                self.undo_stack.push(UndoAction::RestoreDeletedSession {
                    project_id,
                    session: removed,
                });
                self.record_op("删除会话", title.clone());
                self.toast = Some(ToastNotice {
                    message: format!("已删除会话「{title}」"),
                    can_undo: true,
                });
            }
        }
    }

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
        let mut out = Vec::new();
        let matches = |text: &str| needle.is_empty() || text.to_lowercase().contains(&needle);

        // 真实 Space / 项目与新建对话入口
        for project in &self.host_projects {
            if project.archived {
                continue;
            }
            let new_chat_label = format!("新建对话 · {}", project.name);
            if matches(&new_chat_label) || matches(&project.path) || matches("项目") {
                out.push(PaletteCandidate {
                    label: new_chat_label,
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
                let combined = format!("{} {}", session.title, project.name);
                if !matches(&combined) && !needle.is_empty() {
                    continue;
                }
                let thread_key = FmState::session_chat_key(
                    &project.name,
                    &session.title,
                    session.db_session_id.as_ref(),
                );
                let waiting = self
                    .chat_threads
                    .get(&thread_key)
                    .is_some_and(|t| !t.pending_approvals.is_empty());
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

    fn record_op(&mut self, label: &str, detail: String) {
        let id = self.next_id;
        self.next_id += 1;
        self.operations.insert(
            0,
            OperationLog {
                id,
                label: label.to_owned(),
                detail,
                timestamp: "刚刚".to_owned(),
            },
        );
        self.operations.truncate(20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn navigate_to_usage_from_session_preserves_session_and_allows_reopen() {
        let mut state = FmState::new();
        state.open_live_session_tab("arcpi", "调试终端", "Claude", "sid-123");
        assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));
        assert_eq!(state.active_tab().chat_key(), "sid-123");
        let tabs_with_session = state.tabs.len();

        // 在会话中点击「用量」：不应覆写会话标签，也不应残留 thread_key
        state.navigate_current("用量");
        assert_eq!(state.active_tab().path, "用量");
        assert!(state.active_tab().agent.is_none());
        assert!(state.active_tab().thread_key.is_none());
        assert!(state
            .tabs
            .iter()
            .any(|t| t.agent.as_deref() == Some("Claude") && t.chat_key() == "sid-123"));
        let usage_tab_count = state.tabs.len();
        assert!(usage_tab_count >= tabs_with_session);

        // 再次点击侧栏原会话：必须切回真正的会话标签，而不是停留在「用量」
        state.open_live_session_tab("arcpi", "调试终端", "Claude", "sid-123");
        assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));
        assert_eq!(state.active_tab().chat_key(), "sid-123");
        assert_ne!(state.active_tab().path, "用量");
        assert_eq!(state.tabs.len(), usage_tab_count);

        // 再次点击「用量」：复用已有「用量」标签，不重复创建
        state.navigate_current("用量");
        assert_eq!(state.active_tab().path, "用量");
        assert!(state.active_tab().agent.is_none());
        assert_eq!(state.tabs.len(), usage_tab_count);
    }

    #[test]
    fn rename_session_syncs_tabs_and_favorites_for_db_and_mock_sessions() {
        let mut state = FmState::new();
        let pid = state.next_id;
        state.next_id += 1;
        let sid_db = state.next_id;
        state.next_id += 1;
        let sid_mock = state.next_id;
        state.next_id += 1;
        state.host_projects.push(HostProject {
            id: pid,
            host: HostKind::ThisPc,
            name: "arcpi".to_owned(),
            path: r"E:\bio_inf\arcpi".to_owned(),
            updated_rank: 1,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions: vec![
                ProjectSession {
                    id: sid_db,
                    title: "旧标题A".to_owned(),
                    agent: "Claude".to_owned(),
                    created_rank: 1,
                    active_rank: 1,
                    pinned: false,
                    archived: false,
                    db_session_id: Some(SessionId::from_raw("db-1")),
                },
                ProjectSession {
                    id: sid_mock,
                    title: "旧标题B".to_owned(),
                    agent: "Codex".to_owned(),
                    created_rank: 2,
                    active_rank: 2,
                    pinned: false,
                    archived: false,
                    db_session_id: None,
                },
            ],
        });

        state.open_live_session_tab("arcpi", "旧标题A", "Claude", "db-1");
        state.open_session_tab("arcpi", "旧标题B", "Codex");
        state.ensure_chat_thread("arcpi/旧标题B");
        state
            .pinned_favorite_sessions
            .push(crate::pinned_favorites::PinnedFavoriteSession {
                chat_key: "db-1".to_owned(),
                title: "旧标题A".to_owned(),
                agent: "Claude".to_owned(),
                project_name: "arcpi".to_owned(),
                db_session_id: Some("db-1".to_owned()),
            });
        state
            .pinned_favorite_sessions
            .push(crate::pinned_favorites::PinnedFavoriteSession {
                chat_key: "arcpi/旧标题B".to_owned(),
                title: "旧标题B".to_owned(),
                agent: "Codex".to_owned(),
                project_name: "arcpi".to_owned(),
                db_session_id: None,
            });

        assert!(state.rename_session(pid, sid_db, " 新标题A ".to_owned()));
        assert!(state.rename_session(pid, sid_mock, "新标题B".to_owned()));

        let tab_a = state
            .tabs
            .iter()
            .find(|t| t.thread_key.as_deref() == Some("db-1"))
            .unwrap();
        assert_eq!(tab_a.display_title(), "新标题A");
        assert_eq!(tab_a.path, "arcpi/新标题A");

        let tab_b = state
            .tabs
            .iter()
            .find(|t| t.agent.as_deref() == Some("Codex"))
            .unwrap();
        assert_eq!(tab_b.display_title(), "新标题B");
        assert_eq!(tab_b.path, "arcpi/新标题B");
        assert!(state.chat_threads.contains_key("arcpi/新标题B"));
        assert!(!state.chat_threads.contains_key("arcpi/旧标题B"));

        assert_eq!(state.pinned_favorite_sessions[0].title, "新标题A");
        assert_eq!(state.pinned_favorite_sessions[0].chat_key, "db-1");
        assert_eq!(state.pinned_favorite_sessions[1].title, "新标题B");
        assert_eq!(state.pinned_favorite_sessions[1].chat_key, "arcpi/新标题B");

        // 启动恢复或旧快照中 db_session_id 缺失、标题陈旧时，sync 与 resolved 都能校准为权威标题
        state
            .pinned_favorite_sessions
            .push(crate::pinned_favorites::PinnedFavoriteSession {
                chat_key: "db-1".to_owned(),
                title: "过期旧标题".to_owned(),
                agent: "Claude".to_owned(),
                project_name: "arcpi".to_owned(),
                db_session_id: None,
            });
        assert_eq!(
            state.resolved_favorite_session_title(&state.pinned_favorite_sessions[2]),
            "新标题A"
        );
        state.sync_pinned_favorite_titles();
        assert_eq!(state.pinned_favorite_sessions[2].title, "新标题A");
        assert_eq!(
            state.pinned_favorite_sessions[2].db_session_id.as_deref(),
            Some("db-1")
        );

        // 无 db_session_id 且 chat_key 格式不同的旧常用项，重命名也能按 (project_name, old_title) 命中
        state
            .pinned_favorite_sessions
            .push(crate::pinned_favorites::PinnedFavoriteSession {
                chat_key: "legacy-key".to_owned(),
                title: "新标题B".to_owned(),
                agent: "Codex".to_owned(),
                project_name: "arcpi".to_owned(),
                db_session_id: None,
            });
        assert!(state.rename_session(pid, sid_mock, "最终标题B".to_owned()));
        assert_eq!(state.pinned_favorite_sessions[3].title, "最终标题B");
    }

    fn test_project(id: u64, name: &str, path: &str, sessions: Vec<ProjectSession>) -> HostProject {
        HostProject {
            id,
            host: HostKind::ThisPc,
            name: name.to_owned(),
            path: path.to_owned(),
            updated_rank: id,
            pinned_local: false,
            pinned_global: false,
            archived: false,
            expanded: true,
            session_sort: SessionSortMode::RecentActive,
            show_archived_sessions: false,
            db_space_id: None,
            remote_host_id: None,
            sessions,
        }
    }

    fn test_session(id: u64, title: &str, agent: &str, db: Option<&str>) -> ProjectSession {
        ProjectSession {
            id,
            title: title.to_owned(),
            agent: agent.to_owned(),
            created_rank: id,
            active_rank: id,
            pinned: false,
            archived: false,
            db_session_id: db.map(SessionId::from_raw),
        }
    }

    #[test]
    fn pinned_session_for_tab_resolves_all_matching_paths_without_per_session_allocation() {
        let mut state = FmState::new();
        state.host_projects.clear();
        state.tabs.clear();
        state.chat_threads.clear();
        state.host_projects.push(test_project(
            1,
            "alpha",
            r"D:\work\alpha",
            vec![
                test_session(1, "旧A", "Claude", Some("sid-100")),
                test_session(2, "Mock 会话", "Codex", None),
            ],
        ));
        state.host_projects.push(test_project(
            2,
            "beta",
            r"D:\work\beta",
            vec![test_session(3, "后置", "Pi", Some("sid-200"))],
        ));
        state.host_projects.push(test_project(
            3,
            "new-name",
            r"D:\work\new-name",
            vec![test_session(4, "t", "Claude", None)],
        ));
        state.host_projects.push(test_project(
            4,
            "team/app",
            "/home/team/app",
            vec![test_session(5, "s1", "Gemini CLI", None)],
        ));

        let mut thread = ChatThread::sample_for("后置");
        thread.db_session_id = Some(SessionId::from_raw("sid-200"));
        state.chat_threads.insert("sid-200".to_owned(), thread);

        state.tabs.push(
            // 真实 SessionId 标签：无 chat_threads 记录，靠会话表 db_session_id 匹配。
            PaneTab::new_session(10, "alpha", "旧A", "Claude Code").with_thread_key("sid-100"),
        );
        state.tabs.push(
            // 真实 SessionId 标签：有 chat_threads 记录，返回 db_session_id。
            PaneTab::new_session(11, "beta", "后置", "Pi").with_thread_key("sid-200"),
        );
        state.tabs.push(
            // Mock `项目名/标题` 键：会话无 db_session_id，走无分配字符串匹配。
            PaneTab::new_session(12, "alpha", "Mock 会话", "Codex"),
        );
        state.tabs.push(
            // 远端标签：无任何会话命中，回退到 path 首段。
            PaneTab::new_session(13, "ghost", "远端", "Codex")
                .with_thread_key("remote:host-1:sess-remote"),
        );
        state.tabs.push(
            // 项目重命名后 path 前缀与项目名不一致：回退 path 首段（保持原语义）。
            PaneTab::new_session(14, "old-name", "t", "Claude"),
        );
        state.tabs.push(
            // 项目名本身含 `/`：原 `format!` 与无分配匹配结果一致。
            PaneTab::new_session(15, "team/app", "s1", "Gemini CLI"),
        );
        state.tabs.push(PaneTab::new_settings(16));
        state.tabs.push(PaneTab::new_chat(17));
        state.tabs.push(PaneTab::new(18, r"D:\work\alpha"));
        state.tabs.push(
            // path 首段撞名一个不含该会话的项目：仍按原语义返回真正命中会话的项目。
            PaneTab::new_session(19, "alpha", "别处会话", "Codex").with_thread_key("sid-200"),
        );

        let fav0 = state.pinned_session_for_tab(0).expect("real session tab");
        assert_eq!(fav0.chat_key, "sid-100");
        assert_eq!(fav0.title, "旧A");
        assert_eq!(fav0.agent, "Claude Code");
        assert_eq!(fav0.project_name, "alpha");
        assert_eq!(fav0.db_session_id, None);

        let fav1 = state
            .pinned_session_for_tab(1)
            .expect("threaded session tab");
        assert_eq!(fav1.chat_key, "sid-200");
        assert_eq!(fav1.title, "后置");
        assert_eq!(fav1.agent, "Pi");
        assert_eq!(fav1.project_name, "beta");
        assert_eq!(fav1.db_session_id.as_deref(), Some("sid-200"));

        let fav2 = state.pinned_session_for_tab(2).expect("mock session tab");
        assert_eq!(fav2.chat_key, "alpha/Mock 会话");
        assert_eq!(fav2.title, "Mock 会话");
        assert_eq!(fav2.project_name, "alpha");
        assert_eq!(fav2.db_session_id, None);

        let fav3 = state
            .pinned_session_for_tab(3)
            .expect("remote tab falls back to path prefix");
        assert_eq!(fav3.chat_key, "remote:host-1:sess-remote");
        assert_eq!(fav3.project_name, "ghost");
        assert_eq!(fav3.db_session_id, None);

        let fav4 = state
            .pinned_session_for_tab(4)
            .expect("renamed project fallback");
        assert_eq!(fav4.chat_key, "old-name/t");
        assert_eq!(fav4.project_name, "old-name");

        let fav5 = state.pinned_session_for_tab(5).expect("slash project name");
        assert_eq!(fav5.chat_key, "team/app/s1");
        assert_eq!(fav5.project_name, "team/app");

        let fav6 = state
            .pinned_session_for_tab(9)
            .expect("named project without match falls back to full scan");
        assert_eq!(fav6.chat_key, "sid-200");
        assert_eq!(fav6.project_name, "beta");

        assert!(state.pinned_session_for_tab(6).is_none());
        assert!(state.pinned_session_for_tab(7).is_none());
        assert!(state.pinned_session_for_tab(8).is_none());
        assert!(state.pinned_session_for_tab(10).is_none());
    }

    /// 基线实现（逐会话分配 session_chat_key 并按 host_projects 顺序取首个命中项目）。
    fn legacy_project_name(
        host_projects: &[HostProject],
        target_db: Option<&str>,
        chat_key: &str,
    ) -> Option<String> {
        host_projects
            .iter()
            .find(|p| {
                p.sessions.iter().any(|s| {
                    (target_db.is_some()
                        && s.db_session_id.as_ref().map(|id| id.as_str()) == target_db)
                        || FmState::session_chat_key(&p.name, &s.title, s.db_session_id.as_ref())
                            == chat_key
                })
            })
            .map(|p| p.name.clone())
    }

    #[test]
    fn project_name_for_chat_matches_legacy_order_and_conditions() {
        let projects = vec![
            test_project(
                1,
                "alpha",
                r"D:\work\alpha",
                vec![
                    test_session(1, "旧A", "Claude", Some("sid-100")),
                    test_session(2, "Mock", "Codex", None),
                ],
            ),
            test_project(
                2,
                "team/app",
                "/home/team/app",
                vec![test_session(3, "s1", "Gemini CLI", None)],
            ),
        ];
        let cases: [(&str, Option<&str>); 10] = [
            ("sid-100", Some("sid-100")),
            ("sid-100", None),
            ("sid-100", Some("sid-101")),
            ("other", Some("sid-199")),
            ("alpha/Mock", Some("sid-100")),
            ("alpha/Mock", None),
            ("alpha/Mock2", None),
            ("team/app/s1", None),
            ("alpha/", None),
            ("sid-100", Some("sid-100")),
        ];
        for (key, target) in cases {
            assert_eq!(
                FmState::project_name_for_chat(&projects, target, key).map(str::to_owned),
                legacy_project_name(&projects, target, key),
                "key={key} target={target:?}"
            );
        }
    }

    #[test]
    fn project_name_for_chat_respects_project_order_when_slash_keys_overlap() {
        // 项目 `team/app`（会话 s1）与项目 `team`（会话标题 `app/s1`）都生成 `team/app/s1`。
        // 必须与基线一样按 host_projects 顺序返回首个命中项目，不能按 path 首段提前收窄。
        let ordered = vec![
            test_project(
                1,
                "team/app",
                "/home/team/app",
                vec![test_session(1, "s1", "Claude", None)],
            ),
            test_project(
                2,
                "team",
                "/home/team",
                vec![test_session(2, "app/s1", "Codex", None)],
            ),
        ];
        assert_eq!(
            FmState::project_name_for_chat(&ordered, None, "team/app/s1"),
            Some("team/app")
        );
        assert_eq!(
            legacy_project_name(&ordered, None, "team/app/s1").as_deref(),
            Some("team/app")
        );

        let reversed = vec![
            test_project(
                1,
                "team",
                "/home/team",
                vec![test_session(2, "app/s1", "Codex", None)],
            ),
            test_project(
                2,
                "team/app",
                "/home/team/app",
                vec![test_session(1, "s1", "Claude", None)],
            ),
        ];
        assert_eq!(
            FmState::project_name_for_chat(&reversed, None, "team/app/s1"),
            Some("team"),
            "按列表顺序命中先出现的 `team` 项目"
        );
        assert_eq!(
            legacy_project_name(&reversed, None, "team/app/s1").as_deref(),
            Some("team")
        );
    }
}
