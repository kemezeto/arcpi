//! `ArcPiShell` 构造入口与 UI 快照键（自 `shell.rs` 拆分）。

use super::*;

fn ui_snapshot_key(fm: &FmState, sidebar_width: f32) -> String {
    let ui = ui_store::snapshot_ui_state(fm, sidebar_width);
    let layout = ui_store::build_layout_record(fm, sidebar_width);
    let ui_json = serde_json::to_string(&ui).unwrap_or_default();
    let layout_json = serde_json::to_string(&layout).unwrap_or_default();
    format!("{ui_json}|{layout_json}")
}

impl ArcPiShell {
    pub fn new(
        core: AppCore,
        runtime: Box<dyn SessionRuntime>,
        focus_handle: FocusHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mode = core.get_theme().unwrap_or(ThemeMode::Dark);
        let mut fm = FmState::new();
        fm.restore_sessions_from_core(&core);
        let restored_ui = ui_store::restore_ui_state(&core, &mut fm);
        ui_store::finalize_startup_tabs(&mut fm);
        crate::onboarding_ui::apply_veteran_skip_if_needed(&mut fm);
        if crate::onboarding_ui::should_auto_open_welcome(&fm) {
            fm.overlay = Some(FmOverlay::OnboardingWelcome { step: 0 });
        }
        let sidebar_width = restored_ui
            .sidebar_width
            .unwrap_or(SIDEBAR_W)
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
        let last_persisted_snapshot = ui_snapshot_key(&fm, sidebar_width);
        let mut shell = Self {
            core,
            runtime,
            live_store: ClaudeLiveStore::new(),
            remote: None,
            remote_controller: None,
            remote_peers: None,
            live_sessions: HashMap::new(),
            session_to_tab: HashMap::new(),
            runtime_poll_active: false,
            focus_handle,
            theme: match mode {
                ThemeMode::Dark => ArkeTheme::Dark,
                ThemeMode::Gray => ArkeTheme::Gray,
                ThemeMode::Light => ArkeTheme::Light,
                ThemeMode::Jade => ArkeTheme::Jade,
                ThemeMode::Paper => ArkeTheme::Paper,
                ThemeMode::Mist => ArkeTheme::Mist,
            },
            fm,
            chat_scroll: ScrollHandle::new(),
            chat_scroll_spring: SpringValue::new(0.0, SpringSpec::SCROLL),
            chat_scroll_tab_key: String::new(),
            chat_stick_to_bottom: true,
            chat_scroll_bottom_frames: 0,
            chat_snap_bottom_frames: 3,
            pane_scroll_handles: HashMap::new(),
            chat_window_anchors: HashMap::new(),
            pane_scroll_springs: HashMap::new(),
            nav_wave_spring: SpringValue::new(0.0, SpringSpec::SNAPPY),
            nav_open_spring: SpringValue::new(0.0, SpringSpec::SMOOTH),
            changes_springs: HashMap::new(),
            trace_springs: HashMap::new(),
            right_panel_spring: SpringValue::new(0.0, SpringSpec::SMOOTH),
            right_panel_drag: None,
            pane_drag: None,
            sidebar_width,
            sidebar_drag: None,
            composer_probes: ComposerProbes::default(),
            settings_glide: crate::glide_fill::GlideFillState::new(),
            sidebar_glide: crate::glide_fill::GlideFillState::new(),
            fav_tile_glide: crate::glide_fill::FocusGlide::new(),
            fav_tile_reorder: crate::reorder::Reorder::default(),
            sidebar_root_probe: Rc::new(Cell::new(None)),
            sidebar_row_probes: RefCell::new(HashMap::new()),
            right_panel_glide: crate::glide_fill::GlideFillState::new(),
            right_panel_glide_frame: Cell::new((0.0, 0.0, 0.0)),
            right_panel_root_probe: Rc::new(Cell::new(None)),
            right_panel_row_probes: RefCell::new(HashMap::new()),
            right_terminal_scrolls: RefCell::new(HashMap::new()),
            right_terminal_viewports: RefCell::new(HashMap::new()),
            right_terminal_origins: RefCell::new(HashMap::new()),
            right_terminal_cells: RefCell::new(HashMap::new()),
            right_terminal_row_caches: RefCell::new(HashMap::new()),
            terminal_blink_epoch: std::time::Instant::now(),
            terminal_blink_on: true,
            workspace_primary_scroll: ScrollHandle::new(),
            workspace_secondary_scroll: ScrollHandle::new(),
            workspace_scroll_paths: RefCell::new((String::new(), String::new())),
            workspace_pane_widths: [Rc::new(Cell::new(640.0)), Rc::new(Cell::new(640.0))],
            workspace_glides: [
                crate::glide_fill::GlideFillState::new(),
                crate::glide_fill::GlideFillState::new(),
            ],
            workspace_glide_frames: [Cell::new((0.0, 0.0, 0.0)), Cell::new((0.0, 0.0, 0.0))],
            workspace_root_probes: [Rc::new(Cell::new(None)), Rc::new(Cell::new(None))],
            workspace_row_probes: [RefCell::new(HashMap::new()), RefCell::new(HashMap::new())],
            column_drag: None,
            ops_filter: TextFieldState::new("筛选操作记录…"),
            ops_filter_focused: false,
            window_active: false,
            preview_target_line: None,
            term_drag_autoscroll: None,
            term_split_probe: Rc::new(Cell::new(None)),
            term_split_drag: None,
            architecture_cache: RefCell::new(HashMap::new()),
            architecture_pending: RefCell::new(HashSet::new()),
            architecture_tab: 0,
            outline_rail: crate::outline_rail::OutlineRailState::new(),
            idle_compact: crate::idle_compact::IdleCompactTracker::default(),
            session_find: crate::session_find::SessionFindState::default(),
            decision_selections: HashMap::new(),
            git_diff_view: None,
            git_diff_state: None,
            git_diff_req_seq: 0,
            git_diff_cache: HashMap::new(),
            git_diff_prefetch_key: None,
            quick_preview_editor: None,
            quick_preview_editable: false,
            git_worktrees: HashMap::new(),
            git_commit_files_cache: HashMap::new(),
            transcript_hydrate_in_flight: HashSet::new(),
            git_flat_cache: RefCell::new(None),
            git_probe_in_flight: false,
            git_probe_pending: false,
            last_right_panel_session_key: String::new(),
            usage_state: crate::usage_dashboard::UsageDashboardState::default(),
            last_persisted_snapshot,
            mention_req_seq: 0,
            silent_probe_ids: HashSet::new(),
            text_menu: None,
            close_hook_registered: false,
            floating_ball_state: Rc::new(RefCell::new(
                crate::floating_ball::FloatingBallState::new(ArkeTheme::Dark),
            )),
            floating_ball_window: None,
            floating_ball_popup: None,
            floating_ball_popup_epoch: 0,
            floating_ball_main_window: None,
            floating_ball_dismissed_until_restore: false,
            floating_ball_opening: None,
            floating_ball_generation: 0,
            floating_ball_visible: false,
            floating_ball_visibility_hook_registered: false,
            _floating_ball_visibility_subscription: None,
            activate_requested: false,
        };
        shell.sync_platform_settings();
        shell.hydrate_all_restored_transcripts();
        shell.probe_unverified_profiles_silently();
        shell.ensure_runtime_poller(cx);
        shell
    }
}
