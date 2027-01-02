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
            sidebar_host_filter: crate::host_registry::HostFilter::All,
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
            persisted_remote_peers: Vec::new(),
            remote_peers: Vec::new(),
            collapsed_remote_peers: std::collections::HashSet::new(),
            pending_remote_first_prompts: HashMap::new(),
            claude_models: Vec::new(),
            codex_models: Vec::new(),
            pi_models: Vec::new(),
            extra_agent_models: std::collections::BTreeMap::new(),
            claude_commands: Vec::new(),
            codex_commands: Vec::new(),
            pi_commands: Vec::new(),
            extra_agent_commands: std::collections::BTreeMap::new(),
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
            onboarding: crate::onboarding_ui::OnboardingState::default(),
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
            floating_ball_pos: None,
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

    /// 按键借用已有会话线程，缺失时才构造样例线程（避免渲染热路径整结构体克隆）。
    pub fn chat_thread_or_sample(&self, key: &str) -> std::borrow::Cow<'_, ChatThread> {
        match self.chat_threads.get(key) {
            Some(thread) => std::borrow::Cow::Borrowed(thread),
            None => std::borrow::Cow::Owned(ChatThread::sample_for("开始实现吧")),
        }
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
        if let Some(idx) = self.tabs.iter().position(|t| {
            t.kind == TabKind::Workspace && t.agent.is_some() && t.chat_key() == thread_key
        }) {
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
                        remote_host_id: None,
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
                let agent = record.agent_kind.display_label().to_owned();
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

    /// 展开当前会话的输入建议占位符并聚焦回复输入框。
    pub fn accept_prompt_suggestion(&mut self, chat_key: &str) -> bool {
        if !self.settings.ext.prompt_suggestions || !self.chat_reply_input.value.is_empty() {
            return false;
        }
        let suggestion = self
            .chat_threads
            .get_mut(chat_key)
            .filter(|t| {
                t.live_phase != LivePhase::StartingSession
                    && !t.is_streaming
                    && t.pending_approvals.is_empty()
            })
            .and_then(|t| {
                let valid = t
                    .prompt_suggestion
                    .as_deref()
                    .map(str::trim)
                    .is_some_and(|s| !s.is_empty());
                if valid {
                    t.prompt_suggestion.take().map(|s| s.trim().to_owned())
                } else {
                    None
                }
            });
        let Some(text) = suggestion else {
            return false;
        };
        self.chat_reply_input.set_value(text);
        self.chat_reply_focused = true;
        self.new_chat.focused = false;
        true
    }

    /// 返回指定 Agent 的缓存模型目录（原生 3 家走旧字段，其余 ACP Agent 走 `extra_agent_models`）。
    pub fn models_for_agent(&self, kind: AgentKind) -> &[arcpi_contract::AgentModelInfo] {
        match kind {
            AgentKind::Claude => &self.claude_models,
            AgentKind::Codex => &self.codex_models,
            AgentKind::Pi => &self.pi_models,
            other => self
                .extra_agent_models
                .get(other.as_str())
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        }
    }

    /// 更新指定 Agent 的缓存模型目录。
    pub fn set_models_for_agent(
        &mut self,
        kind: AgentKind,
        models: Vec<arcpi_contract::AgentModelInfo>,
    ) {
        match kind {
            AgentKind::Claude => self.claude_models = models,
            AgentKind::Codex => self.codex_models = models,
            AgentKind::Pi => self.pi_models = models,
            other => {
                self.extra_agent_models
                    .insert(other.as_str().to_owned(), models);
            }
        }
    }

    /// 返回指定 Agent 的缓存斜杠命令目录。
    pub fn commands_for_agent(&self, kind: AgentKind) -> &[arcpi_contract::AgentCommandInfo] {
        match kind {
            AgentKind::Claude => &self.claude_commands,
            AgentKind::Codex => &self.codex_commands,
            AgentKind::Pi => &self.pi_commands,
            other => self
                .extra_agent_commands
                .get(other.as_str())
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        }
    }

    /// 更新指定 Agent 的缓存斜杠命令目录。
    pub fn set_commands_for_agent(
        &mut self,
        kind: AgentKind,
        commands: Vec<arcpi_contract::AgentCommandInfo>,
    ) {
        match kind {
            AgentKind::Claude => self.claude_commands = commands,
            AgentKind::Codex => self.codex_commands = commands,
            AgentKind::Pi => self.pi_commands = commands,
            other => {
                self.extra_agent_commands
                    .insert(other.as_str().to_owned(), commands);
            }
        }
    }

    /// Kettu 风格动态 Agent 侧轨列表：固定核心 3 家 + 已配置模板的 ACP Agent + 当前活跃 Agent（去重）。
    pub fn visible_agent_kinds(&self, active_kind: AgentKind) -> Vec<AgentKind> {
        let mut out: Vec<AgentKind> = AgentKind::CORE_KINDS.to_vec();
        for kind in AgentKind::ALL {
            if out.contains(&kind) {
                continue;
            }
            let configured = self.profiles.iter().any(|p| p.kind == kind);
            if configured || kind == active_kind {
                out.push(kind);
            }
        }
        out
    }

    /// 以指定 `AgentKind` 预填充打开新增模板编辑器（供「+ 自定义 ACP Agent」等入口使用）。
    pub fn open_profile_editor_for_kind(&mut self, kind: AgentKind) {
        let mut name = TextFieldState::new("模板名称");
        let mut executable = TextFieldState::new("可执行文件（如 gemini / goose）");
        let model = TextFieldState::new("默认模型（可选）");
        let extra_args = TextFieldState::new(if kind == AgentKind::Acp {
            "启动参数（例如 acp 或 --acp）"
        } else {
            "附加参数（空格分隔，可选）"
        });
        if kind != AgentKind::Acp {
            name.set_value(kind.display_label().to_owned());
            executable.set_value(kind.default_executable().to_owned());
        }
        self.overlay = Some(FmOverlay::ProfileEditorModal(Box::new(
            ProfileEditorState {
                profile_id: None,
                kind,
                name,
                executable,
                model,
                extra_args,
                permission_mode: PermissionMode::Manual,
                focus: 0,
                error: None,
            },
        )));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_agent_kinds_includes_core_configured_and_active_without_duplicates() {
        let mut state = FmState::new();
        assert_eq!(
            state.visible_agent_kinds(AgentKind::Claude),
            vec![AgentKind::Claude, AgentKind::Codex, AgentKind::Pi]
        );
        // Unconfigured active ACP kind is shown temporarily.
        assert_eq!(
            state.visible_agent_kinds(AgentKind::Gemini),
            vec![
                AgentKind::Claude,
                AgentKind::Codex,
                AgentKind::Pi,
                AgentKind::Gemini
            ]
        );
        state.profiles.push(AgentProfileRecord {
            id: arcpi_contract::ProfileId::from_raw("p-oc"),
            kind: AgentKind::OpenCode,
            name: "OpenCode".to_owned(),
            executable: "opencode".to_owned(),
            default_model: None,
            permission_mode: PermissionMode::Manual,
            extra_args: vec![],
            detected_version: None,
            last_verified_at: None,
            created_at: 0,
            updated_at: 0,
        });
        assert_eq!(
            state.visible_agent_kinds(AgentKind::OpenCode),
            vec![
                AgentKind::Claude,
                AgentKind::Codex,
                AgentKind::Pi,
                AgentKind::OpenCode
            ]
        );
    }

    #[test]
    fn accept_prompt_suggestion_expands_and_guards_state() {
        let mut state = FmState::new();
        let key = "sid-tab-test";
        state.settings.ext.prompt_suggestions = true;
        state.chat_reply_focused = false;
        state.chat_reply_input.set_value("");
        let mut thread = ChatThread::sample_for("开始实现吧");
        thread.prompt_suggestion = Some("  继续优化测试  ".to_owned());
        state.chat_threads.insert(key.to_owned(), thread);

        // 未聚焦输入框时也能直接按 Tab 展开并聚焦
        assert!(state.accept_prompt_suggestion(key));
        assert_eq!(state.chat_reply_input.value, "继续优化测试");
        assert!(state.chat_reply_focused);
        assert!(state
            .chat_threads
            .get(key)
            .unwrap()
            .prompt_suggestion
            .is_none());

        // 输入非空时不误覆盖
        state.chat_threads.get_mut(key).unwrap().prompt_suggestion = Some("下一条".to_owned());
        assert!(!state.accept_prompt_suggestion(key));
        assert_eq!(state.chat_reply_input.value, "继续优化测试");

        // 启动中 / 流式运行中不触发
        state.chat_reply_input.set_value("");
        state.chat_threads.get_mut(key).unwrap().live_phase = LivePhase::StartingSession;
        assert!(!state.accept_prompt_suggestion(key));
        state.chat_threads.get_mut(key).unwrap().live_phase = LivePhase::Idle;
        state.chat_threads.get_mut(key).unwrap().is_streaming = true;
        assert!(!state.accept_prompt_suggestion(key));

        // 关闭设置时不触发
        state.chat_threads.get_mut(key).unwrap().is_streaming = false;
        state.settings.ext.prompt_suggestions = false;
        assert!(!state.accept_prompt_suggestion(key));
    }
}
