//! `FmState` 对话、分屏、Trace 与实时事件相关方法（自 `fm_state.rs` 纯结构拆分）。

use super::*;

impl FmState {
    pub fn new() -> Self {
        let mut prefs = HashMap::new();
        prefs.insert("D:\\".to_owned(), FolderPrefs::default());

        let tabs = vec![PaneTab::new(1, "D:\\")];
        let mut state = Self {
            next_id: 2,
            sidebar_collapsed: false,
            sidebar_sections: vec![
                SidebarSectionConfig {
                    id: SidebarSectionId::Home,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Favorites,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Bot,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::ThisPc,
                    visible: true,
                    expanded: true,
                },
                SidebarSectionConfig {
                    id: SidebarSectionId::Wsl,
                    visible: true,
                    expanded: false,
                },
            ],
            sidebar_search: TextFieldState::new("搜索项目与会话"),
            sidebar_search_focused: false,
            sidebar_search_selected: 0,
            sidebar_filter: crate::sidebar_model::SidebarFilter::All,
            sidebar_nav_index: 0,
            sidebar_keyboard_active: false,
            host_projects: if cfg!(test) {
                default_host_projects()
            } else {
                Vec::new()
            },
            this_pc_sort: ProjectSortMode::Manual,
            wsl_sort: ProjectSortMode::Manual,
            wsl_distros: Vec::new(),
            wsl_distros_loading: false,
            wsl_distros_error: None,
            wsl_selected_distro: None,
            wsl_browser: crate::wsl_browser_ui::WslBrowserState::default(),
            wsl_agent_versions: std::collections::BTreeMap::new(),
            wsl_probing_distros: std::collections::HashSet::new(),
            claude_models: Vec::new(),
            codex_models: Vec::new(),
            pi_models: Vec::new(),
            pending_agent_handoff: HashMap::new(),
            approval_text_answers: HashMap::new(),
            model_menu_highlight: None,
            model_menu_query: String::new(),
            chat_item_heights: RefCell::new(HashMap::new()),
            chat_view_caches: RefCell::new(HashMap::new()),
            chat_text_block_probes: RefCell::new(HashMap::new()),
            chat_text_selection: None,
            slash_menu_selected: 0,
            slash_menu_dismissed_start: None,
            pinned_favorite_sessions: Vec::new(),
            project_rank_seq: 400,
            tabs,
            active_tab_idx: 0,
            last_chat_tab_id: None,
            tiled_panes: Vec::new(),
            pane_ratios: Vec::new(),
            maximized_pane: None,
            dual_pane_enabled: false,
            secondary_path: "项目1".to_owned(),
            secondary_history: vec!["项目1".to_owned()],
            secondary_history_idx: 0,
            secondary_selected: None,
            focused_secondary: false,
            aux_panel: AuxiliaryPanel::None,
            right_panel: RightPanelState::default(),
            right_panels: HashMap::new(),
            show_hidden: false,
            search_query: TextFieldState::new(""),
            search_focused: false,
            path_input: TextFieldState::new("输入本地目录路径，如 D:\\projects"),
            path_input_focused: false,
            search_include_subfolders: false,
            search_folders_only: false,
            folder_prefs: prefs,
            undo_stack: Vec::new(),
            operations: vec![OperationLog {
                id: 1,
                label: "已就绪".to_owned(),
                detail: "演示数据已载入".to_owned(),
                timestamp: "刚刚".to_owned(),
            }],
            toast: None,
            overlay: None,
            menu_anchor: None,
            settings_open: false,
            settings: SettingsState::default(),
            new_chat: NewChatDraft::default(),
            chat_threads: HashMap::new(),
            chat_reply_input: TextFieldState::new_multiline("回复..."),
            chat_reply_focused: false,
            chat_input_history: crate::composer_extras::InputHistoryState::default(),
            composer_attachments: Vec::new(),
            composer_height: 0.0,
            composer_drag: None,
            right_terminal_focused: false,
            probing_profile: None,
            initial_probe_done: false,
            install_guide_dismissed: false,
            install_dep_probes: std::collections::BTreeMap::new(),
            probing_all_profiles: false,
            probing_batch_ids: HashSet::new(),
            chat_drafts: HashMap::new(),
            dir_cache: Rc::new(RefCell::new(HashMap::new())),
            dir_ui: RefCell::new(HashMap::new()),
            search_cache: RefCell::new(HashMap::new()),
            search_pending: RefCell::new(HashSet::new()),
            new_folder_counter: 1,
            profiles: Vec::new(),
            launch_snapshots: HashMap::new(),
            telemetry_snapshots: HashMap::new(),
        };
        // 默认选中 D:\ 的首条以演示预览面板
        if let Some(first) = state.visible_entries_for("D:\\").first() {
            let name = first.name.clone();
            state.tabs[0].selected = Some(name);
        }
        state
    }

    pub fn active_tab(&self) -> &PaneTab {
        &self.tabs[self.active_tab_idx.min(self.tabs.len() - 1)]
    }

    pub fn active_tab_mut(&mut self) -> &mut PaneTab {
        let idx = self.active_tab_idx.min(self.tabs.len() - 1);
        &mut self.tabs[idx]
    }

    pub fn current_path(&self) -> String {
        if self.dual_pane_enabled && self.focused_secondary {
            self.secondary_path.clone()
        } else {
            self.active_tab().path.clone()
        }
    }

    pub fn prefs_for(&self, path: &str) -> FolderPrefs {
        self.folder_prefs.get(path).cloned().unwrap_or_default()
    }

    pub fn prefs_mut(&mut self, path: &str) -> &mut FolderPrefs {
        self.folder_prefs.entry(path.to_owned()).or_default()
    }

    pub(super) fn sync_settings_flag(&mut self) {
        self.settings_open = self.active_tab().kind == TabKind::Settings;
        if !self.settings_open {
            self.settings.search_focused = false;
        }
        let cur = self.active_tab();
        if cur.is_chat_tab() {
            self.last_chat_tab_id = Some(cur.id);
        }
    }

    /// 回到上一次打开的对话界面；若当前没有对话标签，则新建本地且未选项目的对话。
    pub fn show_last_chat_or_new(&mut self) {
        let target_idx = self
            .last_chat_tab_id
            .and_then(|id| self.tabs.iter().position(|t| t.id == id && t.is_chat_tab()))
            .or_else(|| self.tabs.iter().rposition(PaneTab::is_chat_tab));

        if let Some(idx) = target_idx {
            let old_key = self.active_tab().chat_key().to_owned();
            self.active_tab_idx = idx;
            self.switch_chat_draft(Some(&old_key), idx);
            self.focused_secondary = false;
            self.overlay = None;
            self.menu_anchor = None;
            self.search_focused = false;
            self.sync_settings_flag();
        } else {
            self.open_new_chat_tab(None);
        }
    }

    pub fn tab_index_by_id(&self, tab_id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == tab_id)
    }

    pub fn is_split_active(&self) -> bool {
        self.tiled_panes.len() >= 2
    }

    pub fn clear_split(&mut self) {
        self.tiled_panes.clear();
        self.pane_ratios.clear();
        self.maximized_pane = None;
    }

    pub fn normalize_pane_ratios(&mut self) {
        while self.pane_ratios.len() < self.tiled_panes.len() {
            self.pane_ratios.push(1.0);
        }
        self.pane_ratios.truncate(self.tiled_panes.len());
        for weight in &mut self.pane_ratios {
            if !weight.is_finite() || *weight <= 0.0 {
                *weight = 1.0;
            }
        }
        let sum: f32 = self.pane_ratios.iter().sum();
        if sum > 0.0 {
            for weight in &mut self.pane_ratios {
                *weight /= sum;
            }
        }
    }

    /// 清理已不存在标签的分屏槽位；不足 2 栏时退出分屏。
    pub fn prune_split_panes(&mut self) {
        let old_panes = self.tiled_panes.clone();
        let old_ratios = self.pane_ratios.clone();
        let mut panes = Vec::new();
        let mut ratios = Vec::new();
        for (idx, tab_id) in old_panes.iter().enumerate() {
            if self.tabs.iter().any(|tab| tab.id == *tab_id) {
                panes.push(*tab_id);
                ratios.push(old_ratios.get(idx).copied().unwrap_or(1.0));
            }
        }
        if panes.len() < 2 {
            self.clear_split();
            return;
        }
        self.tiled_panes = panes;
        self.pane_ratios = ratios;
        self.normalize_pane_ratios();
        if let Some(max_id) = self.maximized_pane {
            if !self.tiled_panes.contains(&max_id) {
                self.maximized_pane = None;
            }
        }
    }

    pub(super) fn switch_chat_draft(&mut self, old_key: Option<&str>, new_tab_idx: usize) {
        let new_key = self
            .tabs
            .get(new_tab_idx)
            .map(|tab| tab.chat_key().to_owned())
            .unwrap_or_default();
        let new_is_chat = self
            .tabs
            .get(new_tab_idx)
            .is_some_and(|tab| tab.kind == TabKind::Workspace && tab.agent.is_some());
        let same_key = old_key == Some(new_key.as_str());
        if let Some(old_key) = old_key {
            if !same_key {
                let draft = std::mem::replace(
                    &mut self.chat_reply_input,
                    TextFieldState::new_multiline("回复..."),
                );
                self.chat_drafts.insert(old_key.to_owned(), draft);
            }
        }
        if !same_key {
            crate::fm_files::swap_right_panel_for_session(
                &mut self.right_panel,
                &mut self.right_panels,
                old_key,
                &new_key,
            );
            self.right_terminal_focused = false;
        }
        if new_is_chat {
            if !same_key {
                self.chat_reply_input = self
                    .chat_drafts
                    .remove(&new_key)
                    .unwrap_or_else(|| TextFieldState::new_multiline("回复..."));
            }
        } else if !same_key {
            self.chat_reply_input = TextFieldState::new_multiline("回复...");
        }
    }

    pub fn focus_pane_tab(&mut self, tab_id: u64) {
        if let Some(idx) = self.tab_index_by_id(tab_id) {
            let old_key = self.active_tab().chat_key().to_owned();
            self.active_tab_idx = idx;
            self.switch_chat_draft(Some(&old_key), idx);
            self.focused_secondary = false;
            self.sync_settings_flag();
        }
    }

    /// Ctrl+1..4 聚焦分屏第 `slot` 栏（0-based）；未分屏时返回 false。
    pub fn focus_pane_slot(&mut self, slot: usize) -> bool {
        if !self.is_split_active() {
            return false;
        }
        let Some(tab_id) = self.tiled_panes.get(slot).copied() else {
            return false;
        };
        self.focus_pane_tab(tab_id);
        true
    }

    /// 将标签加入左右分屏：未分屏时与当前标签组成 2 栏；最多 4 栏，超出时提示并替换当前聚焦栏。
    pub fn add_pane_tab(&mut self, tab_id: u64) -> bool {
        self.prune_split_panes();
        if self.tiled_panes.contains(&tab_id) {
            self.focus_pane_tab(tab_id);
            return true;
        }
        if !self.is_split_active() {
            let current = self.active_tab().id;
            if current == tab_id {
                return true;
            }
            self.tiled_panes = vec![current, tab_id];
            self.pane_ratios = vec![1.0, 1.0];
            self.normalize_pane_ratios();
            self.maximized_pane = None;
            self.focus_pane_tab(tab_id);
            return true;
        }
        if self.tiled_panes.len() >= 4 {
            self.toast = Some(ToastNotice {
                message: "最多支持 4 栏并排".to_owned(),
                can_undo: false,
            });
            if self.tab_index_by_id(tab_id).is_some() {
                let active_id = self.active_tab().id;
                let slot = self
                    .tiled_panes
                    .iter()
                    .position(|id| *id == active_id)
                    .unwrap_or(0);
                self.tiled_panes[slot] = tab_id;
                self.focus_pane_tab(tab_id);
            }
            return false;
        }
        self.tiled_panes.push(tab_id);
        self.pane_ratios.push(1.0);
        self.normalize_pane_ratios();
        self.maximized_pane = None;
        self.focus_pane_tab(tab_id);
        true
    }

    pub fn start_split_with(&mut self, left_tab_id: u64, right_tab_id: u64) {
        if left_tab_id == right_tab_id {
            self.focus_pane_tab(right_tab_id);
            return;
        }
        if self.tab_index_by_id(left_tab_id).is_none()
            || self.tab_index_by_id(right_tab_id).is_none()
        {
            return;
        }
        if self.is_split_active() {
            self.add_pane_tab(right_tab_id);
            return;
        }
        self.tiled_panes = vec![left_tab_id, right_tab_id];
        self.pane_ratios = vec![1.0, 1.0];
        self.normalize_pane_ratios();
        self.maximized_pane = None;
        self.focus_pane_tab(right_tab_id);
    }

    pub fn close_pane_tab(&mut self, tab_id: u64) {
        if let Some(pos) = self.tiled_panes.iter().position(|id| *id == tab_id) {
            self.tiled_panes.remove(pos);
            if pos < self.pane_ratios.len() {
                self.pane_ratios.remove(pos);
            }
            if self.maximized_pane == Some(tab_id) {
                self.maximized_pane = None;
            }
            if self.tiled_panes.len() < 2 {
                self.clear_split();
            } else {
                self.normalize_pane_ratios();
                if !self.tiled_panes.contains(&self.active_tab().id) {
                    if let Some(first) = self.tiled_panes.first().copied() {
                        self.focus_pane_tab(first);
                    }
                }
            }
        }
    }

    pub fn toggle_maximized_pane(&mut self, tab_id: u64) {
        if !self.tiled_panes.contains(&tab_id) {
            return;
        }
        if self.maximized_pane == Some(tab_id) {
            self.maximized_pane = None;
        } else {
            self.maximized_pane = Some(tab_id);
            self.focus_pane_tab(tab_id);
        }
    }

    /// 当前可渲染的分屏标签索引（从左到右）；未分屏时为空。
    pub fn tiled_pane_indices(&self) -> Vec<(usize, u64)> {
        if !self.is_split_active() {
            return Vec::new();
        }
        self.tiled_panes
            .iter()
            .filter_map(|id| self.tab_index_by_id(*id).map(|idx| (idx, *id)))
            .collect()
    }

    pub fn select_tab(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let tab_id = self.tabs[idx].id;
        if self.is_split_active() && self.tiled_panes.contains(&tab_id) {
            self.focus_pane_tab(tab_id);
            return;
        }
        let old_key = self.active_tab().chat_key().to_owned();
        self.clear_split();
        self.active_tab_idx = idx;
        self.switch_chat_draft(Some(&old_key), idx);
        self.focused_secondary = false;
        self.sync_settings_flag();
    }

    pub fn open_settings_page(&mut self) {
        let old_key = self.active_tab().chat_key().to_owned();
        if let Some(idx) = self.tabs.iter().position(|t| t.kind == TabKind::Settings) {
            self.active_tab_idx = idx;
        } else {
            let id = self.next_id;
            self.next_id += 1;
            self.tabs.push(PaneTab::new_settings(id));
            self.active_tab_idx = self.tabs.len() - 1;
        }
        self.clear_split();
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.settings_open = true;
        self.overlay = None;
        self.menu_anchor = None;
        self.search_focused = false;
    }

    /// 在新的或已有的工作区标签中打开真实本地目录（不替换当前对话标签）。
    pub fn open_folder_tab(&mut self, path: impl Into<String>) {
        let path = path.into();
        if let Some(idx) = self.tabs.iter().position(|tab| {
            tab.kind == TabKind::Workspace && tab.agent.is_none() && tab.path == path
        }) {
            self.select_tab(idx);
            return;
        }
        let old_key = (!self.tabs.is_empty()).then(|| self.active_tab().chat_key().to_owned());
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new(id, path));
        self.active_tab_idx = self.tabs.len() - 1;
        self.switch_chat_draft(old_key.as_deref(), self.active_tab_idx);
        self.clear_split();
        self.focused_secondary = false;
        self.settings_open = false;
        self.settings.search_focused = false;
        self.search_focused = false;
        self.overlay = None;
        self.menu_anchor = None;
        self.sync_settings_flag();
    }

    pub fn open_new_chat_tab(&mut self, project_id: Option<u64>) {
        let old_key = (!self.tabs.is_empty()).then(|| self.active_tab().chat_key().to_owned());
        match project_id {
            Some(pid) => {
                if let Some(proj) = self.host_project_by_id(pid).cloned() {
                    self.new_chat.host = proj.host;
                    self.new_chat.project_id = Some(pid);
                }
            }
            None => {
                self.new_chat.host = HostKind::ThisPc;
                self.new_chat.project_id = None;
            }
        }
        let id = self.next_id;
        self.next_id += 1;
        self.tabs.push(PaneTab::new_chat(id));
        self.active_tab_idx = self.tabs.len() - 1;
        self.switch_chat_draft(old_key.as_deref(), self.active_tab_idx);
        self.last_chat_tab_id = Some(id);
        self.clear_split();
        self.focused_secondary = false;
        self.settings_open = false;
        self.settings.search_focused = false;
        self.search_focused = false;
        self.new_chat.focused = self.new_chat.project_id.is_some();
        self.overlay = None;
        self.menu_anchor = None;
    }

    pub fn submit_new_chat_draft(&mut self) -> Option<(u64, u64)> {
        let prompt = self.new_chat.input.value.trim().to_owned();
        if prompt.is_empty() {
            return None;
        }
        let target_pid = self
            .new_chat
            .project_id
            .filter(|pid| self.host_project_by_id(*pid).is_some_and(|p| !p.archived))?;
        let title: String = prompt.chars().take(24).collect();
        let agent = self.new_chat.agent.clone();
        let sid = self.create_session_in_project(target_pid, &agent)?;
        self.rename_session(target_pid, sid, title.clone());
        let proj = self.host_project_by_id(target_pid)?.clone();
        let proj_name = proj.name;
        let thread_key = format!("{proj_name}/{title}");
        let mut thread = ChatThread::sample_for(&prompt);
        thread.sync_nav_items();
        self.chat_threads.insert(thread_key, thread);
        self.new_chat.input.clear();
        self.new_chat.focused = false;
        self.chat_reply_focused = true;

        if let Some(active_idx) = (!self.tabs.is_empty())
            .then(|| self.active_tab_idx.min(self.tabs.len() - 1))
            .filter(|&idx| self.tabs[idx].kind == TabKind::NewChat)
        {
            let tab_id = self.tabs[active_idx].id;
            self.tabs[active_idx] = PaneTab::new_session(tab_id, &proj_name, &title, &agent);
        } else {
            self.open_session_tab(&proj_name, &title, &agent);
        }
        self.sync_settings_flag();
        self.toast = Some(ToastNotice {
            message: format!("已创建会话「{title}」（{agent} · 未连接真实 Agent 进程）"),
            can_undo: false,
        });
        Some((target_pid, sid))
    }

    pub fn ensure_chat_thread(&self, key: &str) -> ChatThread {
        self.chat_threads
            .get(key)
            .cloned()
            .unwrap_or_else(|| ChatThread::sample_for("开始实现吧"))
    }

    /// 针对真实 Claude 会话创建标签页并写入首条用户消息（不填充 Mock 样例）。
    pub fn create_live_chat_session(
        &mut self,
        project_id: u64,
        agent: &str,
        prompt: &str,
        db_session_id: SessionId,
    ) -> Option<(u64, u64, String)> {
        let trimmed = prompt.trim().to_owned();
        if trimmed.is_empty() {
            return None;
        }
        let proj = self.host_project_by_id(project_id)?.clone();
        if proj.archived {
            return None;
        }
        let sid = self.create_session_in_project(project_id, agent)?;
        if let Some(project) = self.host_projects.iter_mut().find(|p| p.id == project_id) {
            if let Some(session) = project.sessions.iter_mut().find(|s| s.id == sid) {
                session.db_session_id = Some(db_session_id.clone());
            }
        }
        let title: String = trimmed.chars().take(24).collect();
        self.rename_session(project_id, sid, title.clone());
        let tab_key = db_session_id.as_str().to_owned();
        let mut thread = ChatThread::live_for(&trimmed);
        thread.set_agent_label(agent);
        thread.db_session_id = Some(db_session_id);
        self.chat_threads.insert(tab_key.clone(), thread);
        self.new_chat.input.clear();
        self.new_chat.focused = false;
        self.chat_reply_focused = true;

        if let Some(active_idx) = (!self.tabs.is_empty())
            .then(|| self.active_tab_idx.min(self.tabs.len() - 1))
            .filter(|&idx| self.tabs[idx].kind == TabKind::NewChat)
        {
            let tab_id = self.tabs[active_idx].id;
            self.tabs[active_idx] = PaneTab::new_session(tab_id, &proj.name, &title, agent)
                .with_thread_key(tab_key.clone());
        } else {
            self.open_live_session_tab(&proj.name, &title, agent, &tab_key);
        }
        self.sync_settings_flag();
        Some((project_id, sid, tab_key))
    }

    /// 打开或聚焦真实会话标签（以 `SessionId` 作为线程键）。
    pub fn open_live_session_tab(
        &mut self,
        project_name: &str,
        session_title: &str,
        agent: &str,
        thread_key: &str,
    ) {
        let old_key = self.active_tab().chat_key().to_owned();
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|t| t.kind == TabKind::Workspace && t.chat_key() == thread_key)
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
            self.tabs.push(
                PaneTab::new_session(id, project_name, session_title, agent)
                    .with_thread_key(thread_key.to_owned()),
            );
            self.active_tab_idx = self.tabs.len() - 1;
            self.clear_split();
        }
        let active_idx = self.active_tab_idx;
        self.switch_chat_draft(Some(&old_key), active_idx);
        self.focused_secondary = false;
        self.search_query.clear();
        self.sync_settings_flag();
    }

    /// 侧栏会话高亮使用的线程键。
    pub fn session_chat_key(
        project_name: &str,
        session_title: &str,
        db_session_id: Option<&SessionId>,
    ) -> String {
        match db_session_id {
            Some(id) => id.as_str().to_owned(),
            None => format!("{project_name}/{session_title}"),
        }
    }

    /// 返回当前线程对应的真实 SQLite 会话 ID；Mock 线程返回 `None`。
    pub fn active_thread_db_session(&self, key: &str) -> Option<SessionId> {
        self.chat_threads
            .get(key)
            .and_then(|t| t.db_session_id.clone())
    }

    /// 根据对话线程键解析所属项目目录（支持真实会话 `SessionId` 键与 Mock `项目名/标题` 键）。
    pub fn project_path_for_chat_key(&self, key: &str) -> Option<String> {
        for project in &self.host_projects {
            if project.sessions.iter().any(|session| {
                session
                    .db_session_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == key)
            }) {
                return Some(project.path.clone());
            }
        }
        let (project_name, _) = key.rsplit_once('/')?;
        self.host_projects
            .iter()
            .find(|p| !p.archived && p.name == project_name)
            .map(|p| p.path.clone())
    }

    /// 根据对话线程键解析所属项目名称与宿主类型（支持真实会话 `SessionId` 键与 Mock `项目名/标题` 键）。
    pub fn active_thread_project_host(&self, key: &str) -> Option<(String, HostKind)> {
        for project in &self.host_projects {
            if project.sessions.iter().any(|session| {
                session
                    .db_session_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == key)
            }) {
                return Some((project.name.clone(), project.host));
            }
        }
        let (project_name, _) = key.rsplit_once('/')?;
        self.host_projects
            .iter()
            .find(|p| !p.archived && p.name == project_name)
            .map(|p| (p.name.clone(), p.host))
    }

    /// 按 SQLite 会话 ID 查找侧栏中的（项目名、标题、Agent 展示名）。
    pub fn find_project_session_by_db_id(
        &self,
        db_session_id: &SessionId,
    ) -> Option<(String, String, String)> {
        for project in &self.host_projects {
            if let Some(session) = project
                .sessions
                .iter()
                .find(|s| s.db_session_id.as_ref() == Some(db_session_id))
            {
                return Some((
                    project.name.clone(),
                    session.title.clone(),
                    session.agent.clone(),
                ));
            }
        }
        None
    }

    /// 对话标签对应的真实会话 ID（Mock/文件标签返回 `None`）。
    pub fn tab_db_session_id(&self, tab: &PaneTab) -> Option<SessionId> {
        self.chat_threads
            .get(tab.chat_key())
            .and_then(|t| t.db_session_id.clone())
    }

    /// 当前活跃标签所属项目的 Space ID。
    pub fn active_space_id(&self) -> Option<SpaceId> {
        let tab = self.active_tab();
        let project_ref = if tab.is_chat_tab() {
            self.active_thread_project_host(tab.chat_key())
                .and_then(|(name, host)| {
                    self.host_projects
                        .iter()
                        .find(|p| p.host == host && p.name == name)
                })
                .or_else(|| {
                    tab.path
                        .rsplit_once('/')
                        .map(|(name, _)| name)
                        .and_then(|name| self.host_projects.iter().find(|p| p.name == name))
                })
        } else {
            None
        };
        project_ref
            .or_else(|| {
                self.new_chat
                    .project_id
                    .and_then(|pid| self.host_projects.iter().find(|p| p.id == pid))
            })
            .and_then(|p| p.db_space_id.clone())
    }

    /// 查找项目 + 会话对应的真实 SQLite 会话 ID。
    pub fn session_db_id_in_project(&self, project_id: u64, session_id: u64) -> Option<SessionId> {
        self.host_projects
            .iter()
            .find(|p| p.id == project_id)?
            .sessions
            .iter()
            .find(|s| s.id == session_id)?
            .db_session_id
            .clone()
    }

    /// 启动时从 Core 恢复 Space / 会话列表到侧栏（保留既有 Mock 演示项目）。
    pub fn restore_sessions_from_core(&mut self, core: &AppCore) {
        let spaces = core.list_spaces(200).unwrap_or_default();
        self.profiles = core.list_profiles(50).unwrap_or_default();
        let mut next_project_id = self.host_projects.iter().map(|p| p.id).max().unwrap_or(100) + 1;
        let mut next_session_id = self
            .host_projects
            .iter()
            .flat_map(|p| p.sessions.iter().map(|s| s.id))
            .max()
            .unwrap_or(6000)
            + 1;

        for space in spaces {
            let host = HostKind::for_project_path(&space.root_dir);
            let project_idx = self
                .host_projects
                .iter()
                .position(|p| p.host == host && same_host_path(&p.path, &space.root_dir));
            let project_idx = match project_idx {
                Some(idx) => idx,
                None => {
                    let project = HostProject {
                        id: next_project_id,
                        host,
                        name: space.name.chars().take(32).collect(),
                        path: space.root_dir.clone(),
                        updated_rank: self.project_rank_seq + 1,
                        pinned_local: false,
                        pinned_global: false,
                        archived: false,
                        expanded: false,
                        session_sort: SessionSortMode::RecentActive,
                        show_archived_sessions: false,
                        db_space_id: Some(space.id.clone()),
                        sessions: Vec::new(),
                    };
                    next_project_id += 1;
                    self.project_rank_seq += 1;
                    self.host_projects.push(project);
                    self.host_projects.len() - 1
                }
            };
            self.host_projects[project_idx].db_space_id = Some(space.id.clone());

            let mut records = core
                .list_active_sessions(&space.id, 500)
                .unwrap_or_default();
            records.extend(
                core.list_archived_sessions(&space.id, 500)
                    .unwrap_or_default(),
            );

            let project = &mut self.host_projects[project_idx];
            for record in records {
                let agent = match record.agent_kind {
                    AgentKind::Claude => "Claude Code",
                    AgentKind::Codex => "Codex",
                    AgentKind::Pi => "Pi",
                }
                .to_owned();
                let archived = record.archived_at.is_some();
                let pinned = record.pin_state == PinState::Pinned;
                if let Some(existing) = project
                    .sessions
                    .iter_mut()
                    .find(|s| s.db_session_id.as_ref() == Some(&record.id))
                {
                    existing.title = record.title;
                    existing.agent = agent;
                    existing.pinned = pinned;
                    existing.archived = archived;
                    existing.active_rank = record.updated_at.max(0) as u64;
                    continue;
                }
                project.sessions.push(ProjectSession {
                    id: next_session_id,
                    title: record.title,
                    agent,
                    created_rank: record.created_at.max(0) as u64,
                    active_rank: record.updated_at.max(0) as u64,
                    pinned,
                    archived,
                    db_session_id: Some(record.id),
                });
                next_session_id += 1;
            }
        }
    }

    /// 打开真实 Claude 会话标签并从 SQLite 恢复历史消息与工具调用。
    pub fn open_session_tab_with_core(
        &mut self,
        project_name: &str,
        session_title: &str,
        agent: &str,
        db_session_id: &SessionId,
        core: &AppCore,
    ) -> arcpi_contract::AppResult<()> {
        let target = db_session_id.as_str().to_owned();
        self.open_live_session_tab(project_name, session_title, agent, &target);

        if !self.chat_threads.contains_key(&target) {
            let thread = crate::live_session::restore_thread_from_core(
                core,
                db_session_id,
                &mut self.next_id,
            )?;
            self.chat_threads.insert(target.clone(), thread);
        } else if let Some(thread) = self.chat_threads.get_mut(&target) {
            if thread.db_session_id.is_none() {
                thread.db_session_id = Some(db_session_id.clone());
            }
        }
        self.apply_launch_snapshot_to_thread(&target);
        self.apply_telemetry_snapshot_to_thread(&target);
        Ok(())
    }

    /// 在已有的真实会话线程中追加一轮用户消息并进入流式等待态。
    pub fn start_live_user_turn(&mut self, key: &str, prompt: &str) {
        let text = prompt.trim().to_owned();
        if text.is_empty() {
            return;
        }
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(&text));
        thread.items.push(ChatMessageItem::User {
            text,
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        });
        thread.is_live = true;
        thread.is_streaming = true;
        thread.live_phase = LivePhase::Processing;
        thread.live_status_hint = "正在思考与分析指令…".to_owned();
        thread.stream_started_at = Some(Instant::now());
        thread.telemetry.turn_speed_tokens = 0;
        thread.telemetry.turn_speed_ms = 0;
        thread.telemetry.turn_speed_requests = 0;
        thread.telemetry.first_token_at = None;
        thread.last_error = None;
        thread.missing_cli = None;
        thread.prompt_suggestion = None;
        thread.sync_nav_items();
    }

    /// 将真实 Agent 事件流增量应用到对应会话线程。
    pub fn apply_agent_event(&mut self, key: &str, event: &AgentEvent) {
        let next_step_id = self.next_id;
        self.next_id += 1;
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));

        let mut sync_tel: Option<crate::fm_state::SessionTelemetry> = None;
        let mut cached_models: Option<(String, Vec<arcpi_contract::AgentModelInfo>)> = None;
        let mut resume_handoff_label: Option<String> = None;
        let mut reset_fork_snapshot = false;
        match event {
            AgentEvent::SessionStarted {
                external_session_id,
                model,
            } => {
                thread.external_session_id = Some(external_session_id.clone());
                thread.pending_resume = false;
                thread.launch_fork_session = false;
                if let Some(snapshot) = self.launch_snapshots.get_mut(key) {
                    snapshot.fork_session = false;
                }
                if let Some(m) = model.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    thread.telemetry.live_model = Some(m.to_owned());
                    sync_tel = Some(thread.telemetry.clone());
                }
                thread.is_live = true;
                thread.is_streaming = true;
                thread.missing_cli = None;
                thread.prompt_suggestion = None;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "会话已就绪，正在处理指令…".to_owned();
                }
            }
            AgentEvent::ThinkingDelta { text } => {
                thread.is_streaming = true;
                thread.prompt_suggestion = None;
                thread
                    .telemetry
                    .first_token_at
                    .get_or_insert_with(Instant::now);
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                    thread.live_status_hint = "正在深度思考…".to_owned();
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                if let Some(step) = group
                    .steps
                    .iter_mut()
                    .rev()
                    .find(|s| s.kind == TraceKind::Thought)
                {
                    if step.thought_body.is_empty() {
                        step.thought_body.push(text.clone());
                    } else if let Some(last) = step.thought_body.last_mut() {
                        last.push_str(text);
                    }
                    step.detail = summarize_inline(&step.thought_body.join(" "));
                    if step.status != TraceStatus::Running {
                        step.mark_running();
                    }
                } else {
                    let mut step = TraceStep::simple(
                        next_step_id,
                        TraceKind::Thought,
                        "思考",
                        &summarize_inline(text),
                        None,
                    );
                    step.thought_body = vec![text.clone()];
                    step.mark_running();
                    group.steps.push(step);
                }
                refresh_trace_summary(group);
            }
            AgentEvent::MessageDelta { text } => {
                thread.is_streaming = true;
                thread.prompt_suggestion = None;
                thread
                    .telemetry
                    .first_token_at
                    .get_or_insert_with(Instant::now);
                thread.live_phase = LivePhase::Replying;
                thread.live_status_hint = "正在流式输出回复…".to_owned();
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.kind == TraceKind::Thought
                                && step.status == TraceStatus::Running
                            {
                                step.finish(TraceStatus::Completed);
                            }
                        }
                    }
                }
                if let Some(ChatMessageItem::Assistant { parts, .. }) = thread.items.last_mut() {
                    if let Some((false, existing)) = parts.last_mut() {
                        existing.push_str(text);
                    } else {
                        parts.push((false, text.clone()));
                    }
                } else {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, text.clone())],
                        meta: format!("{} · 流式生成中…", thread.agent_label),
                        changes: None,
                    });
                }
            }
            AgentEvent::ToolCallStarted {
                call_id,
                name,
                input_json,
            } => {
                thread.is_streaming = true;
                let (kind, label) = map_tool_kind_and_label(name);
                let detail = summarize_tool_input(name, input_json);
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                }
                thread.live_status_hint = format!("正在执行 · {label} {detail}");
                let mut step = TraceStep::simple(next_step_id, kind, label, &detail, None);
                step.mark_running();
                if !call_id.is_empty() {
                    step.command_text = Some(format!("[{call_id}] {detail}"));
                }
                let group = ensure_current_trace_group(thread, next_step_id);
                group.steps.push(step);
                refresh_trace_summary(group);
            }
            AgentEvent::ToolCallFinished {
                call_id,
                output_text,
                is_error,
                inline_diff,
            } => {
                let tag = format!("[{call_id}]");
                let mut matched = false;
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|s| {
                            s.command_text
                                .as_deref()
                                .is_some_and(|c| c.starts_with(&tag))
                        }) {
                            if *is_error {
                                step.extra_lines_note = Some("执行返回错误".to_owned());
                            }
                            step.finish(if *is_error {
                                TraceStatus::Failed
                            } else {
                                TraceStatus::Completed
                            });
                            if !output_text.trim().is_empty() {
                                let truncated = output_text.len() > 50 * 1024;
                                step.output_text = Some(output_text.to_string());
                                step.output_truncated = truncated;
                                if truncated && step.extra_lines_note.is_none() {
                                    step.extra_lines_note = Some(format!(
                                        "输出较长（{} 字节），仅展示预览，可复制完整输出",
                                        output_text.len()
                                    ));
                                }
                            }
                            if let Some(diff) = inline_diff {
                                for line in diff.lines().take(24) {
                                    let kind = if line.starts_with('+') {
                                        step.additions += 1;
                                        DiffLineKind::Added
                                    } else if line.starts_with('-') {
                                        step.deletions += 1;
                                        DiffLineKind::Removed
                                    } else {
                                        DiffLineKind::Context
                                    };
                                    step.lines.push((None, line.to_owned(), kind));
                                }
                            } else if !output_text.trim().is_empty() && step.lines.is_empty() {
                                for line in output_text.lines().take(12) {
                                    step.lines
                                        .push((None, line.to_owned(), DiffLineKind::Context));
                                }
                            }
                            matched = true;
                            break;
                        }
                    }
                    if matches!(item, ChatMessageItem::User { .. }) {
                        break;
                    }
                }
                if !matched && *is_error && !output_text.trim().is_empty() {
                    thread.last_error = Some(summarize_inline(output_text));
                }
            }
            AgentEvent::ApprovalRequested {
                external_request_id,
                kind,
                summary,
                details_json,
                ..
            } => {
                if !thread
                    .pending_approvals
                    .iter()
                    .any(|p| p.external_request_id == *external_request_id)
                {
                    let kind_label = match kind {
                        ApprovalKind::CommandExec => "命令执行",
                        ApprovalKind::FileChange => "文件修改",
                        ApprovalKind::Permission => "工具调用",
                        ApprovalKind::UserInput => "用户输入",
                    }
                    .to_owned();
                    let safety_warning = approval_safety_warning(*kind, details_json);
                    thread.pending_approvals.push(PendingApproval {
                        external_request_id: external_request_id.clone(),
                        kind_label,
                        summary: summary.clone(),
                        details: summarize_inline(details_json),
                        raw_details_json: details_json.clone(),
                        safety_warning,
                        expanded: false,
                    });
                }
            }
            AgentEvent::ApprovalCancelled {
                external_request_id,
            } => {
                thread
                    .pending_approvals
                    .retain(|p| p.external_request_id != *external_request_id);
                self.approval_text_answers.remove(external_request_id);
            }
            AgentEvent::SubagentStarted {
                task_id,
                description,
                subagent_type,
                background,
            } => {
                let kind = subagent_type
                    .as_deref()
                    .map(str::trim)
                    .filter(|kind| !kind.is_empty());
                let detail = if description.trim().is_empty() {
                    kind.unwrap_or("子任务").to_owned()
                } else if let Some(kind) = kind {
                    format!("{} · {kind}", description.trim())
                } else {
                    description.trim().to_owned()
                };
                thread.is_streaming = true;
                if thread.live_phase != LivePhase::Replying {
                    thread.live_phase = LivePhase::Processing;
                }
                thread.live_status_hint = format!("正在运行 · 子 Agent {detail}");
                let label = if *background {
                    "后台子 Agent"
                } else {
                    "子 Agent"
                };
                let mut step =
                    TraceStep::simple(next_step_id, TraceKind::Subagent, label, &detail, None);
                step.mark_running();
                step.command_text = Some(format!("[subagent:{task_id}] {detail}"));
                let group = ensure_current_trace_group(thread, next_step_id);
                group.steps.push(step);
                refresh_trace_summary(group);
            }
            AgentEvent::SubagentActivity { task_id, summary } => {
                let tag = format!("[subagent:{task_id}]");
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|step| {
                            step.command_text
                                .as_deref()
                                .is_some_and(|text| text.starts_with(&tag))
                        }) {
                            let activity = summary.trim();
                            if !activity.is_empty() {
                                let mut lines: Vec<String> = step
                                    .output_text
                                    .as_deref()
                                    .unwrap_or("")
                                    .lines()
                                    .map(str::to_owned)
                                    .collect();
                                if lines.last().map(String::as_str) != Some(activity) {
                                    lines.push(activity.to_owned());
                                    if lines.len() > 40 {
                                        let drop_n = lines.len() - 40;
                                        lines.drain(0..drop_n);
                                    }
                                    step.output_text = Some(lines.join("\n"));
                                }
                            }
                            break;
                        }
                    }
                }
            }
            AgentEvent::SubagentFinished {
                task_id,
                status,
                summary,
            } => {
                let tag = format!("[subagent:{task_id}]");
                for item in thread.items.iter_mut().rev() {
                    if let ChatMessageItem::Trace(group) = item {
                        if let Some(step) = group.steps.iter_mut().rev().find(|step| {
                            step.command_text
                                .as_deref()
                                .is_some_and(|text| text.starts_with(&tag))
                        }) {
                            let lower = status.to_ascii_lowercase();
                            let final_status = if lower.contains("fail") || lower.contains("error")
                            {
                                TraceStatus::Failed
                            } else if lower.contains("stop") || lower.contains("cancel") {
                                TraceStatus::Cancelled
                            } else {
                                TraceStatus::Completed
                            };
                            step.finish(final_status);
                            if let Some(summary) = summary
                                .as_deref()
                                .map(str::trim)
                                .filter(|summary| !summary.is_empty())
                            {
                                let existing = step.output_text.clone().unwrap_or_default();
                                if existing.trim().is_empty() {
                                    step.output_text = Some(summary.to_owned());
                                } else if !existing.lines().any(|line| line.trim() == summary) {
                                    step.output_text = Some(format!("{existing}\n{summary}"));
                                }
                                if final_status == TraceStatus::Failed {
                                    step.extra_lines_note = Some("子 Agent 执行失败".to_owned());
                                }
                            }
                            break;
                        }
                    }
                }
            }
            AgentEvent::ContextCompaction { phase, detail } => match phase.as_str() {
                "started" => {
                    thread.live_status_hint = "正在压缩上下文…".to_owned();
                }
                "aborted" => {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, "上下文压缩已中止".to_owned())],
                        meta: format!("{} · 上下文", thread.agent_label),
                        changes: None,
                    });
                }
                _ => {
                    let text = detail
                        .as_deref()
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(|text| format!("上下文已压缩：{text}"))
                        .unwrap_or_else(|| "上下文已压缩".to_owned());
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, text)],
                        meta: format!("{} · 上下文", thread.agent_label),
                        changes: None,
                    });
                }
            },
            AgentEvent::TurnCompleted { usage } => {
                let now = Instant::now();
                let elapsed_ms = thread
                    .stream_started_at
                    .map(|start| now.saturating_duration_since(start).as_millis() as u64)
                    .unwrap_or(0);
                let first_token_ms =
                    match (thread.stream_started_at, thread.telemetry.first_token_at) {
                        (Some(start), Some(first)) if first >= start => {
                            Some(first.saturating_duration_since(start).as_millis() as u64)
                        }
                        _ => None,
                    };
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                thread.telemetry.first_token_at = None;
                thread.pending_approvals.clear();
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.kind == TraceKind::Thought
                                && step.status == TraceStatus::Running
                            {
                                step.finish(TraceStatus::Completed);
                            }
                        }
                    }
                }
                thread.telemetry.last_request_ms = elapsed_ms;
                thread.telemetry.last_first_token_ms = first_token_ms;
                let meta = match usage {
                    Some(u) => {
                        let inp = u.input_tokens.unwrap_or(0);
                        let out = u.output_tokens.unwrap_or(0);
                        let cache_r = u.cache_read_tokens.unwrap_or(0);
                        let cache_w = u.cache_creation_tokens.unwrap_or(0);
                        let tel = &mut thread.telemetry;
                        tel.last_input_tokens = inp;
                        tel.last_output_tokens = out;
                        tel.last_cache_read = cache_r;
                        tel.last_cache_creation = cache_w;
                        tel.total_input_tokens = tel.total_input_tokens.saturating_add(inp);
                        tel.total_output_tokens = tel.total_output_tokens.saturating_add(out);
                        tel.total_cache_read = tel.total_cache_read.saturating_add(cache_r);
                        tel.total_cache_creation = tel.total_cache_creation.saturating_add(cache_w);
                        if let Some(win) = u.context_window.filter(|w| *w > 0) {
                            tel.context_window = Some(win);
                        }
                        if let Some(cost) = u.total_cost_microusd {
                            tel.total_cost_microusd = Some(cost);
                        }
                        if inp + out + cache_r + cache_w > 0 {
                            tel.recent_requests.insert(
                                0,
                                arcpi_contract::RequestMetric {
                                    request_id: format!("live-{}", tel.session_speed_requests + 1),
                                    model: tel.live_model.clone(),
                                    timestamp: Some("刚刚".to_owned()),
                                    input_tokens: inp,
                                    output_tokens: out,
                                    cache_read_tokens: cache_r,
                                    cache_creation_tokens: cache_w,
                                    duration_ms: (elapsed_ms > 0).then_some(elapsed_ms),
                                    first_token_ms,
                                },
                            );
                            tel.recent_requests.truncate(50);
                        }
                        // 对齐 Kettu `SPEED_BASIS = 'overall'`：仅采样 >= 50 tokens 且 >= 500ms 的请求
                        if out >= 50 && elapsed_ms >= 500 {
                            tel.speed_readings.push((out, elapsed_ms));
                            if tel.speed_readings.len() > 12 {
                                let drop_n = tel.speed_readings.len() - 12;
                                tel.speed_readings.drain(0..drop_n);
                            }
                            tel.turn_speed_tokens = tel.turn_speed_tokens.saturating_add(out);
                            tel.turn_speed_ms = tel.turn_speed_ms.saturating_add(elapsed_ms);
                            tel.turn_speed_requests = tel.turn_speed_requests.saturating_add(1);
                            tel.session_speed_tokens = tel.session_speed_tokens.saturating_add(out);
                            tel.session_speed_ms = tel.session_speed_ms.saturating_add(elapsed_ms);
                            tel.session_speed_requests =
                                tel.session_speed_requests.saturating_add(1);
                            let rate =
                                (tel.turn_speed_tokens as f64 * 1000.0) / tel.turn_speed_ms as f64;
                            thread.tok_per_sec = rate.round() as u32;
                            let rates: Vec<f64> = tel
                                .speed_readings
                                .iter()
                                .map(|(t, ms)| (*t as f64 * 1000.0) / (*ms as f64).max(1.0))
                                .collect();
                            let max_r = rates.iter().copied().fold(1.0_f64, f64::max);
                            thread.speed_bars = rates
                                .into_iter()
                                .map(|r| ((r / max_r) * 9.0).round().clamp(1.0, 9.0) as u8)
                                .collect();
                        }
                        let used_ctx = inp.saturating_add(cache_r).saturating_add(cache_w);
                        if let Some(win) = tel.context_window {
                            thread.context_pct =
                                ((used_ctx.saturating_mul(100)) / win).min(100) as u8;
                            thread.context_used_label = format!(
                                "{} / {}",
                                format_compact_tokens(used_ctx),
                                format_compact_tokens(win)
                            );
                        } else {
                            let total = used_ctx.saturating_add(out);
                            thread.context_used_label = format!("本轮 {total} token");
                        }
                        format!("刚刚 · 输入 {inp} / 输出 {out} token")
                    }
                    None => "刚刚 · 已完成".to_owned(),
                };
                if let Some(ChatMessageItem::Assistant { meta: m, .. }) = thread.items.last_mut() {
                    *m = meta;
                }
                sync_tel = Some(thread.telemetry.clone());
            }
            AgentEvent::PromptSuggestion { text } => {
                let trimmed = text.trim();
                if !trimmed.is_empty()
                    && !thread.is_streaming
                    && thread.pending_approvals.is_empty()
                {
                    thread.prompt_suggestion = Some(trimmed.to_owned());
                }
            }
            AgentEvent::SessionConfig {
                models,
                current_model,
                permission_mode,
                fast_mode_state,
                claude_code_version,
                commands,
            } => {
                if !commands.is_empty() {
                    thread.commands = commands.clone();
                }
                if !models.is_empty() {
                    thread.model_catalog = models.clone();
                    let agent_key = match thread.agent_label.to_ascii_lowercase().as_str() {
                        label if label.contains("codex") => "codex",
                        label if label.contains("pi") => "pi",
                        _ => "claude",
                    };
                    cached_models = Some((agent_key.to_owned(), models.clone()));
                }
                if let Some(model) = current_model
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    thread.config_model = Some(model.to_owned());
                    thread.telemetry.live_model = Some(model.to_owned());
                    sync_tel = Some(thread.telemetry.clone());
                }
                if let Some(mode) = permission_mode {
                    thread.config_permission = Some(*mode);
                    thread.launch_permission = Some(*mode);
                }
                thread.fast_mode_state = fast_mode_state.clone();
                if let Some(version) = claude_code_version
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    thread.claude_code_version = Some(version.to_owned());
                }
            }
            AgentEvent::TurnFailed { reason } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                thread.telemetry.first_token_at = None;
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.status == TraceStatus::Running {
                                step.finish(TraceStatus::Cancelled);
                            }
                        }
                    }
                }
                thread.pending_approvals.clear();
                let reason = if reason.trim().is_empty() {
                    "回合失败".to_owned()
                } else {
                    reason.trim().to_owned()
                };
                thread.last_error = Some(summarize_inline(&reason));
                thread.items.push(ChatMessageItem::Assistant {
                    parts: vec![(false, reason)],
                    meta: format!("{} · 回合失败", thread.agent_label),
                    changes: None,
                });
            }
            AgentEvent::ProtocolWarning { reason, .. } => {
                thread.last_error = Some(summarize_inline(reason));
                if !matches!(thread.items.last(), Some(ChatMessageItem::Assistant { .. })) {
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, format!("提示：{reason}"))],
                        meta: format!("{} · 警告", thread.agent_label),
                        changes: None,
                    });
                }
            }
            AgentEvent::ProcessExited {
                exit_code,
                stderr_summary,
            } => {
                thread.is_streaming = false;
                thread.live_phase = LivePhase::Idle;
                thread.live_status_hint.clear();
                thread.stream_started_at = None;
                for item in thread.items.iter_mut() {
                    if let ChatMessageItem::Trace(group) = item {
                        for step in group.steps.iter_mut() {
                            if step.status == TraceStatus::Running {
                                step.finish(TraceStatus::Cancelled);
                            }
                        }
                    }
                }
                // 遵守 C4：进程退出时只清理未决审批，严禁自动放行
                thread.pending_approvals.clear();
                let resume_failed = thread.pending_resume;
                thread.pending_resume = false;
                if resume_failed {
                    thread.external_session_id = None;
                    thread.launch_fork_session = false;
                    resume_handoff_label = Some(thread.agent_label.clone());
                    reset_fork_snapshot = true;
                }
                let raw_err = stderr_summary.as_deref().unwrap_or("").trim();
                let needs_auth_hint = {
                    let lower = raw_err.to_ascii_lowercase();
                    lower.contains("not logged in")
                        || lower.contains("auth")
                        || lower.contains("login")
                        || lower.contains("401")
                        || lower.contains("api key")
                };
                if !raw_err.is_empty() || exit_code.is_some_and(|c| c != 0) || resume_failed {
                    let agent = thread.agent_label.clone();
                    let cli = thread.agent_cli_executable();
                    let mut msg = if needs_auth_hint {
                        if agent.to_ascii_lowercase().contains("claude") {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 登录或设置 `ANTHROPIC_API_KEY` 后重试。")
                        } else {
                            format!("{agent} 尚未登录或鉴权失效（{raw_err}）。请先在终端运行 `{cli}` 完成登录后重试。")
                        }
                    } else if !raw_err.is_empty() {
                        format!("{agent} 进程已退出：{raw_err}")
                    } else {
                        format!("{agent} 进程异常退出（退出码：{exit_code:?}）")
                    };
                    if resume_failed {
                        msg.push_str("；已清除失效的恢复点，下次发送将继承历史重新开始");
                    }
                    thread.last_error = Some(msg.clone());
                    thread.items.push(ChatMessageItem::Assistant {
                        parts: vec![(false, msg)],
                        meta: format!(
                            "{} · {}",
                            thread.agent_label,
                            if resume_failed {
                                "恢复失败"
                            } else {
                                "进程已退出"
                            }
                        ),
                        changes: None,
                    });
                }
            }
        }
        thread.touch_view();
        if let Some(label) = resume_handoff_label {
            self.pending_agent_handoff.insert(key.to_owned(), label);
        }
        if reset_fork_snapshot {
            if let Some(snapshot) = self.launch_snapshots.get_mut(key) {
                snapshot.fork_session = false;
            }
        }
        if let Some(tel) = sync_tel {
            self.telemetry_snapshots.insert(key.to_owned(), tel);
        }
        if let Some((agent_key, models)) = cached_models {
            match agent_key.as_str() {
                "codex" => self.codex_models = models,
                "pi" => self.pi_models = models,
                _ => self.claude_models = models,
            }
        }
    }

    /// 切换某条未决审批的详情展开状态。
    pub fn toggle_pending_approval_details(&mut self, key: &str, external_request_id: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if let Some(req) = thread
                .pending_approvals
                .iter_mut()
                .find(|p| p.external_request_id == external_request_id)
            {
                req.expanded = !req.expanded;
            }
        }
    }

    /// 原子移除一条未决审批，防止双击重复回传决策（遵守 C3）。
    pub fn resolve_pending_approval(
        &mut self,
        key: &str,
        external_request_id: &str,
    ) -> Option<PendingApproval> {
        let thread = self.chat_threads.get_mut(key)?;
        let pos = thread
            .pending_approvals
            .iter()
            .position(|p| p.external_request_id == external_request_id)?;
        Some(thread.pending_approvals.remove(pos))
    }

    /// 判断本机是否至少有一个已检测到版本的 Agent Profile。
    pub fn has_any_verified_local_agent(&self) -> bool {
        self.profiles.iter().any(|p| p.detected_version.is_some())
    }

    /// 新建对话页是否应展示新用户 Agent 安装引导卡。
    pub fn should_show_new_chat_install_guide(&self) -> bool {
        self.initial_probe_done
            && !self.install_guide_dismissed
            && !self.has_any_verified_local_agent()
    }

    /// 打开指定 Agent 的安装确认弹窗，自动选中推荐路线。
    pub fn open_agent_install_modal(
        &mut self,
        kind: AgentKind,
        profile_id: Option<ProfileId>,
        wsl_distro: Option<String>,
    ) {
        let env = if wsl_distro.is_some() {
            arcpi_contract::AgentInstallEnv::Wsl
        } else {
            arcpi_contract::AgentInstallEnv::Windows
        };
        let guide = arcpi_contract::agent_install_guide(kind, env);
        let default_route = guide
            .routes
            .iter()
            .find(|r| r.recommended)
            .or_else(|| guide.routes.first())
            .map(|r| r.id.to_owned())
            .unwrap_or_default();
        self.overlay = Some(FmOverlay::AgentInstallModal(AgentInstallModalState {
            kind,
            profile_id,
            wsl_distro,
            selected_route_id: default_route,
        }));
    }

    pub fn record_live_error(&mut self, key: &str, message: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::live_for(""));
        thread.is_streaming = false;
        thread.live_phase = LivePhase::Idle;
        thread.live_status_hint.clear();
        thread.stream_started_at = None;
        thread.pending_approvals.clear();
        thread.last_error = Some(message.clone());
        thread.items.push(ChatMessageItem::Assistant {
            parts: vec![(false, message)],
            meta: format!("{} · 启动失败", thread.agent_label),
            changes: None,
        });
        thread.touch_view();
    }

    /// 零拷贝读取左侧导航条所需的标量指标，避免在 `render()` 每帧深拷贝整条对话。
    pub fn chat_nav_metrics(&self, key: &str) -> (usize, usize, Option<usize>, bool) {
        if let Some(t) = self.chat_threads.get(key) {
            (
                t.nav_active_idx,
                t.nav_items.len(),
                t.nav_hover_tick,
                t.nav_open,
            )
        } else {
            (0, 1, None, false)
        }
    }

    /// 若会话关联的项目尚未探测过本地 Git，则返回 `(thread_key, project_path)` 供异步后台探测。
    pub fn pending_git_probe_for_active(&self) -> Option<(String, String)> {
        let tab = self.active_tab();
        if tab.kind != TabKind::Workspace || tab.agent.is_none() {
            return None;
        }
        let key = tab.chat_key().to_owned();
        let already_probed = self.chat_threads.get(&key).is_some_and(|t| t.git_probed);
        if already_probed {
            return None;
        }
        let proj_name = tab.path.split('/').next()?;
        let proj = self.host_projects.iter().find(|p| p.name == proj_name)?;
        Some((key, proj.path.clone()))
    }

    pub fn toggle_trace_group(&mut self, key: &str, trace_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == trace_id {
                    group.expanded = !group.expanded;
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_trace_step(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.expanded = !step.expanded;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn set_trace_step_translation(
        &mut self,
        key: &str,
        group_id: u64,
        step_id: u64,
        translated: bool,
    ) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.show_translation = translated;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_trace_step_body(&mut self, key: &str, group_id: u64, step_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        for item in &mut thread.items {
            if let ChatMessageItem::Trace(group) = item {
                if group.id == group_id {
                    if let Some(step) = group.steps.iter_mut().find(|s| s.id == step_id) {
                        step.body_expanded = !step.body_expanded;
                    }
                }
            }
        }
        thread.touch_view();
    }

    pub fn toggle_chat_nav(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_open = !thread.nav_open;
        if !thread.nav_open {
            thread.nav_hover_tick = None;
        }
    }

    pub fn set_chat_nav_hover(&mut self, key: &str, tick: Option<usize>, open: bool) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_hover_tick = tick;
        thread.nav_open = open;
    }

    pub fn select_chat_nav_item(&mut self, key: &str, idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.nav_active_idx = idx;
        thread.nav_open = false;
        thread.nav_hover_tick = None;
    }

    pub fn set_session_launch_snapshot(&mut self, key: &str, snapshot: SessionLaunchSnapshot) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.launch_profile_id = snapshot.profile_id.clone();
            thread.launch_model = snapshot.model.clone();
            thread.launch_permission = snapshot.permission;
            thread.launch_effort = snapshot.effort.clone();
            thread.launch_fast_mode = snapshot.fast_mode;
            thread.launch_ultracode = snapshot.ultracode;
            thread.launch_fork_session = snapshot.fork_session;
        }
        self.launch_snapshots.insert(key.to_owned(), snapshot);
    }

    pub fn apply_launch_snapshot_to_thread(&mut self, key: &str) {
        let Some(snapshot) = self.launch_snapshots.get(key).cloned() else {
            return;
        };
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.launch_profile_id = snapshot.profile_id;
            thread.launch_model = snapshot.model;
            thread.launch_permission = snapshot.permission;
            thread.launch_effort = snapshot.effort;
            thread.launch_fast_mode = snapshot.fast_mode;
            thread.launch_ultracode = snapshot.ultracode;
            thread.launch_fork_session = snapshot.fork_session;
        }
    }

    pub fn apply_telemetry_snapshot_to_thread(&mut self, key: &str) {
        let Some(tel) = self.telemetry_snapshots.get(key).cloned() else {
            return;
        };
        if let Some(thread) = self.chat_threads.get_mut(key) {
            tel.apply_to_thread(thread);
        }
    }

    pub fn toggle_chat_requests_drawer(&mut self, key: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.telemetry.requests_drawer_open = !thread.telemetry.requests_drawer_open;
        }
    }

    pub fn hydrate_thread_from_transcript(
        &mut self,
        key: &str,
        src: &arcpi_contract::TranscriptTelemetry,
    ) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.telemetry.hydrate_from_transcript(src);
            let snap = thread.telemetry.clone();
            snap.apply_to_thread(thread);
            self.telemetry_snapshots.insert(key.to_owned(), snap);
        }
    }

    /// 取得并同步线程级渲染缓存（版本未变时增量应用真实高度测量）。
    pub fn ensure_chat_view_index(
        &self,
        key: &str,
    ) -> Rc<RefCell<crate::chat_window::ChatWindowIndex>> {
        let cache = self
            .chat_view_caches
            .borrow_mut()
            .entry(key.to_owned())
            .or_default()
            .clone();
        if let Some(thread) = self.chat_threads.get(key) {
            let probe = self.chat_height_probe(key);
            let measured = probe.borrow();
            cache.borrow_mut().sync(thread, &measured);
        }
        cache
    }

    /// 取得（或创建）正文文本块的布局探针。
    pub fn text_block_probe(&self, block_id: &str) -> crate::chat_window::ChatTextBlockProbe {
        let mut map = self.chat_text_block_probes.borrow_mut();
        map.entry(block_id.to_owned()).or_default().clone()
    }

    /// 取得（或创建）指定会话的真实高度探针表。
    pub fn chat_height_probe(&self, key: &str) -> crate::chat_window::ChatHeightProbe {
        let mut map = self.chat_item_heights.borrow_mut();
        map.entry(key.to_owned()).or_default().clone()
    }

    pub fn grow_chat_render_limit(&mut self, key: &str, add: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.render_limit.saturating_add(add).max(80);
        }
    }

    pub fn expand_chat_render_all(&mut self, key: &str) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            thread.render_limit = thread.items.len().saturating_add(8);
        }
    }

    pub fn toggle_long_message(&mut self, key: &str, item_idx: usize) {
        if let Some(thread) = self.chat_threads.get_mut(key) {
            if !thread.expanded_long_messages.remove(&item_idx) {
                thread.expanded_long_messages.insert(item_idx);
            }
            thread.touch_view();
        }
    }

    pub fn set_chat_git_branch(&mut self, key: &str, branch: String) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.git_branch = Some(branch);
        thread.git_search.clear();
        thread.git_search_focused = false;
    }

    pub fn toggle_chat_context_detail(&mut self, key: &str) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        thread.context_detail_open = !thread.context_detail_open;
    }

    pub fn toggle_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.expanded = !set.expanded;
            thread.touch_view();
        }
    }

    pub fn toggle_changed_file(&mut self, key: &str, msg_idx: usize, file_id: u64) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            if let Some(file) = set.files.iter_mut().find(|f| f.id == file_id) {
                file.expanded = !file.expanded;
            }
            thread.touch_view();
        }
    }

    pub fn expand_all_changed_files(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            let all_open = set.expanded && set.files.iter().all(|f| f.expanded);
            if all_open {
                for f in &mut set.files {
                    f.expanded = false;
                }
            } else {
                set.expanded = true;
                for f in &mut set.files {
                    f.expanded = true;
                }
            }
            thread.touch_view();
        }
    }

    pub fn toggle_revert_change_set(&mut self, key: &str, msg_idx: usize) {
        let thread = self
            .chat_threads
            .entry(key.to_owned())
            .or_insert_with(|| ChatThread::sample_for("开始实现吧"));
        if let Some(ChatMessageItem::Assistant {
            changes: Some(set), ..
        }) = thread.items.get_mut(msg_idx)
        {
            set.reverted = !set.reverted;
            thread.touch_view();
        }
    }
}
