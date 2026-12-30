use super::*;

#[test]
fn fm_state_remembers_view_and_sort_per_folder() {
    let mut state = FmState::new();
    state.prefs_mut("D:\\").view = ViewMode::Grid;
    state.prefs_mut("D:\\").sort_field = SortField::Size;
    state.prefs_mut("D:\\").sort_dir = SortDir::Desc;

    assert_eq!(state.prefs_for("D:\\").view, ViewMode::Grid);
    assert_eq!(state.prefs_for("D:\\").sort_field, SortField::Size);
    assert_eq!(state.prefs_for("项目1").view, ViewMode::Details);
    assert_eq!(state.prefs_for("项目1").sort_field, SortField::Name);
}
#[test]
fn fm_state_real_directory_listing_hidden_filter_and_create_folder() {
    let tmp = std::env::temp_dir().join(format!("arcpi-fm-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create temp dir");
    std::fs::write(tmp.join("visible.txt"), b"hello").expect("write visible");
    std::fs::write(tmp.join(".hidden"), b"secret").expect("write hidden");
    let path = tmp.to_string_lossy().to_string();

    let mut state = FmState::new();
    state.open_new_tab(path.clone());
    let without_hidden = state.visible_entries_for(&path).len();
    assert_eq!(without_hidden, 1);
    assert_eq!(state.hidden_count_for(&path), 1);
    state.show_hidden = true;
    assert_eq!(state.visible_entries_for(&path).len(), 2);
    state.show_hidden = false;

    state.create_folder(Some("test-dir".to_owned()));
    assert!(tmp.join("test-dir").is_dir());
    assert!(state
        .visible_entries_for(&path)
        .iter()
        .any(|e| e.name == "test-dir" && e.is_dir));
    state.create_folder(Some("test-dir".to_owned()));
    assert!(state
        .toast
        .as_ref()
        .is_some_and(|toast| toast.message.contains("已存在同名项目")));

    // 只读浏览下删除不会触碰真实文件
    state.active_tab_mut().selected = Some("visible.txt".to_owned());
    state.delete_selected_to_recycle();
    assert!(tmp.join("visible.txt").exists());
    let _ = std::fs::remove_dir_all(&tmp);
}
#[test]
fn fm_state_sidebar_sections_reorder_and_tabs_manage() {
    let mut state = FmState::new();
    let first = state.sidebar_sections[0].id;
    let second = state.sidebar_sections[1].id;
    state.move_sidebar_section(0, 1);
    assert_eq!(state.sidebar_sections[0].id, second);
    assert_eq!(state.sidebar_sections[1].id, first);

    state.open_new_tab("项目1");
    assert_eq!(state.tabs.len(), 2);
    assert_eq!(state.current_path(), "项目1");
    state.close_tab(1);
    assert_eq!(state.tabs.len(), 1);
}
#[test]
fn palette_candidates_include_real_projects_sessions_and_actions() {
    let state = FmState::new();
    let sessions = state.palette_candidates("Arke");
    assert!(sessions
        .iter()
        .any(|c| matches!(c.target, PaletteTarget::OpenSession { .. })));
    let project = state.palette_candidates("demo-web");
    assert!(project
        .iter()
        .any(|c| matches!(c.target, PaletteTarget::NewChatInProject { .. })));
    let actions = state.palette_candidates("打开设置");
    assert!(actions
        .iter()
        .any(|c| matches!(c.target, PaletteTarget::Command("open_settings"))));
    let waiting = state.palette_candidates("复刻");
    assert_eq!(waiting[0].hint, "会话");
}
#[test]
fn pending_approval_details_toggle() {
    let mut state = FmState::new();
    let key = "palette/approval".to_owned();
    state.apply_agent_event(
        &key,
        &AgentEvent::ApprovalRequested {
            external_request_id: "req-toggle".to_owned(),
            kind: ApprovalKind::CommandExec,
            summary: "请求运行命令".to_owned(),
            details_json: r#"{"command":"cargo test"}"#.to_owned(),
            options: vec![],
        },
    );
    assert!(!state.ensure_chat_thread(&key).pending_approvals[0].expanded);
    state.toggle_pending_approval_details(&key, "req-toggle");
    assert!(state.ensure_chat_thread(&key).pending_approvals[0].expanded);
}
#[test]
fn palette_candidates_switch_between_places_and_commands() {
    let state = FmState::new();
    let places = state.palette_candidates("项目");
    assert_eq!(places.len(), 4);
    assert!(places
        .iter()
        .all(|c| matches!(c.target, PaletteTarget::NewChatInProject { .. })));
    let home = state.palette_candidates("主页");
    assert!(home
        .iter()
        .any(|c| matches!(&c.target, PaletteTarget::Navigate(p) if p == "主页")));

    let cmds = state.palette_candidates(">主题");
    assert_eq!(cmds.len(), 6);
    assert!(matches!(cmds[0].target, PaletteTarget::Command(_)));
    assert!(cmds
        .iter()
        .any(|c| { matches!(c.target, PaletteTarget::Command("theme_jade")) }));
    assert!(cmds
        .iter()
        .any(|c| { matches!(c.target, PaletteTarget::Command("theme_paper")) }));
    assert!(cmds
        .iter()
        .any(|c| { matches!(c.target, PaletteTarget::Command("theme_mist")) }));
    assert!(state
        .palette_candidates(">终端")
        .iter()
        .any(|c| matches!(c.target, PaletteTarget::Command("open_terminal"))));
    assert!(state
        .palette_candidates(">快捷键")
        .iter()
        .any(|c| matches!(c.target, PaletteTarget::Command("show_shortcuts"))));
}
#[test]
fn wsl_project_paths_canonicalize_host_and_duplicate_detection() {
    assert_eq!(
        HostKind::for_project_path(r"\\wsl.localhost\Ubuntu\home\u\proj"),
        HostKind::Wsl
    );
    assert_eq!(HostKind::for_project_path(r"E:\proj"), HostKind::ThisPc);
    assert!(crate::fm_mock::same_host_path(
        r"\\wsl$\Ubuntu\home\u\proj",
        r"\\wsl.localhost\Ubuntu\home\u\proj"
    ));
    assert!(!crate::fm_mock::same_host_path(
        r"\\wsl.localhost\Ubuntu\home\u\Proj",
        r"\\wsl.localhost\Ubuntu\home\u\proj"
    ));

    let mut state = FmState::new();
    let first = state
        .add_host_project(
            HostKind::Wsl,
            r"\\wsl.localhost\Ubuntu\home\u\proj".to_owned(),
        )
        .expect("add wsl project");
    let dup = state
        .add_host_project(HostKind::Wsl, r"\\wsl$\Ubuntu\home\u\proj".to_owned())
        .expect("dedupe wsl project");
    assert_eq!(first, dup);
    assert_eq!(
        state
            .host_projects
            .iter()
            .filter(|p| p.path.contains("home\\u\\proj"))
            .count(),
        1
    );
}
#[test]
fn host_project_expand_toggle_works() {
    let mut state = FmState::new();
    let initial = state.visible_host_projects(HostKind::ThisPc);
    assert_eq!(initial.len(), 3);
    let id = initial[0].id;
    assert!(!state.host_project_by_id(id).unwrap().expanded);
    state.toggle_host_project_expand(id);
    assert!(state.host_project_by_id(id).unwrap().expanded);
    state.toggle_host_project_expand(id);
    assert!(!state.host_project_by_id(id).unwrap().expanded);
}
#[test]
fn host_project_sort_pin_add_rename_archive_delete_and_undo() {
    let mut state = FmState::new();

    // 打开新项目（WSL）
    let new_id = state
        .add_host_project(HostKind::Wsl, "/home/dev/rust-lab".to_owned())
        .expect("should add wsl project");
    assert_eq!(state.visible_host_projects(HostKind::Wsl).len(), 2);
    assert_eq!(state.host_project_by_id(new_id).unwrap().name, "rust-lab");

    // 重命名
    assert!(state.rename_host_project(new_id, "rust-lab-v2".to_owned()));
    assert_eq!(
        state.host_project_by_id(new_id).unwrap().name,
        "rust-lab-v2"
    );

    // 本地置顶排最前 & 全局置顶进常用
    state.toggle_project_pin_local(103);
    assert_eq!(state.visible_host_projects(HostKind::ThisPc)[0].id, 103);
    state.toggle_project_pin_global(102);
    assert_eq!(state.global_pinned_projects().len(), 1);
    assert_eq!(state.global_pinned_projects()[0].id, 102);

    // 拖动排序 & 按时间排序
    state.reorder_host_project(HostKind::ThisPc, 102, 101);
    assert_eq!(
        state.host_sort_mode(HostKind::ThisPc),
        ProjectSortMode::Manual
    );
    state.set_host_sort_mode(HostKind::ThisPc, ProjectSortMode::Recent);
    assert_eq!(
        state.host_sort_mode(HostKind::ThisPc),
        ProjectSortMode::Recent
    );

    // 归档与撤销
    state.archive_host_project(101);
    assert!(state.host_project_by_id(101).unwrap().archived);
    assert!(state.undo_last().is_some());
    assert!(!state.host_project_by_id(101).unwrap().archived);

    // 删除与撤销
    state.delete_host_project(new_id);
    assert!(state.host_project_by_id(new_id).is_none());
    assert!(state.undo_last().is_some());
    assert!(state.host_project_by_id(new_id).is_some());
}
#[test]
fn clamp_menu_pos_keeps_popover_inside_viewport() {
    // 正常区域：就在按钮右下方弹出
    assert_eq!(
        clamp_menu_pos((180.0, 220.0), (224.0, 190.0), (1240.0, 780.0)),
        (184.0, 230.0)
    );
    // 靠近右侧和底部边缘：自动翻向左侧 / 上方，避免裁切
    let (x, y) = clamp_menu_pos((1180.0, 720.0), (224.0, 190.0), (1240.0, 780.0));
    assert!(x + 224.0 <= 1240.0 - 8.0);
    assert!(y + 190.0 <= 780.0 - 8.0);
    assert!(x >= 8.0 && y >= 8.0);
}
#[test]
fn project_sessions_create_sort_pin_archive_delete_and_undo() {
    let mut state = FmState::new();
    let pid = 101;
    let sid = state
        .create_session_in_project(pid, "Codex")
        .expect("should create session");
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        3
    );

    // 置顶会话排在最前
    state.toggle_session_pin(pid, 5002);
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap())[0].id,
        5002
    );

    // 切换 4 种排序方式
    for mode in SessionSortMode::ALL {
        state.set_project_session_sort(pid, mode);
        assert_eq!(state.host_project_by_id(pid).unwrap().session_sort, mode);
    }
    // 重命名、归档 + 显示已归档、撤销归档
    assert!(state.rename_session(pid, sid, "重构会话菜单".to_owned()));
    state.toggle_session_archive(pid, sid);
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        2
    );
    state.toggle_project_show_archived(pid);
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        3
    );
    assert!(state.undo_last().is_some());
    state.toggle_project_show_archived(pid);
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        3
    );

    // 删除会话与撤销
    state.delete_session(pid, sid);
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        2
    );
    assert!(state.undo_last().is_some());
    assert_eq!(
        FmState::visible_sessions_for(state.host_project_by_id(pid).unwrap()).len(),
        3
    );
}
#[test]
fn settings_categories_groups_search_and_reset_work() {
    assert_eq!(SettingsCategory::all().len(), 19);
    assert_eq!(SettingsCategory::GROUPS[0].len(), 7);
    assert_eq!(SettingsCategory::GROUPS[1].len(), 10);
    assert_eq!(SettingsCategory::GROUPS[2].len(), 2);

    let mut state = FmState::new();
    state.open_settings_page();
    assert!(state.settings_open);

    state.settings.search.value = "模型".to_owned();
    let groups = state.settings.filtered_groups();
    assert_eq!(groups, vec![vec![SettingsCategory::ModelApi]]);

    state.settings.search.value.clear();
    assert_eq!(state.settings.general_modified_count(), 1);
    state.settings.reset_category(SettingsCategory::General);
    assert_eq!(state.settings.general_modified_count(), 0);

    state.navigate_current("主页");
    assert!(!state.settings_open);
}
#[test]
fn settings_placeholder_categories_are_marked() {
    assert!(SettingsCategory::Memory.is_placeholder());
    assert!(SettingsCategory::Bots.is_placeholder());
    assert!(!SettingsCategory::Agents.is_placeholder());
    assert!(!SettingsCategory::General.is_placeholder());
    assert!(!SettingsCategory::Remote.is_placeholder());
}
#[test]
fn tab_strip_place_and_unified_tabs_work() {
    let mut state = FmState::new();
    assert_eq!(state.settings.tab_strip_place, TabStripPlace::TitleBar);
    assert_eq!(state.settings.appearance_modified_count(), 0);

    state.set_tab_strip_place(TabStripPlace::OwnRow);
    assert_eq!(state.settings.tab_strip_place, TabStripPlace::OwnRow);
    assert_eq!(state.settings.appearance_modified_count(), 1);

    state.settings.reset_category(SettingsCategory::Appearance);
    assert_eq!(state.settings.tab_strip_place, TabStripPlace::TitleBar);
    assert_eq!(state.settings.appearance_modified_count(), 0);

    // 设置页作为统一标签页打开与复用
    state.open_settings_page();
    assert!(state.settings_open);
    assert_eq!(state.tabs.len(), 2);
    let settings_idx = state.active_tab_idx;
    assert_eq!(state.active_tab().kind, TabKind::Settings);
    assert_eq!(state.active_tab().display_title(), "设置");

    // 再次打开设置页不会重复创建标签
    state.open_settings_page();
    assert_eq!(state.tabs.len(), 2);

    // 会话打开为独立标签页并展示会话标题与 Agent 标识
    state.open_session_tab("arcpi-core", "实现会话菜单", "Claude");
    assert!(!state.settings_open);
    assert_eq!(state.tabs.len(), 3);
    assert_eq!(state.active_tab().display_title(), "实现会话菜单");
    assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));

    // 再次打开同一会话复用标签
    state.open_session_tab("arcpi-core", "实现会话菜单", "Claude");
    assert_eq!(state.tabs.len(), 3);

    // 切回设置标签后同步 settings_open；在设置页导航会切回工作区标签而保留设置标签
    state.select_tab(settings_idx);
    assert!(state.settings_open);
    state.navigate_current("主页");
    assert!(!state.settings_open);
    assert!(state.tabs.iter().any(|t| t.kind == TabKind::Settings));
    assert_eq!(state.active_tab().path, "主页");

    // 关闭设置标签后同步状态
    let s_idx = state
        .tabs
        .iter()
        .position(|t| t.kind == TabKind::Settings)
        .unwrap();
    state.close_tab(s_idx);
    assert!(!state.settings_open);
}
#[test]
fn new_chat_draft_defaults_manual_and_submits_into_session_tab() {
    let mut state = FmState::new();
    assert_eq!(state.new_chat.approval, ApprovalMode::AskBeforeEdit);
    assert_eq!(state.new_chat.host, HostKind::ThisPc);
    assert_eq!(state.new_chat.project_id, None);
    assert_eq!(state.new_chat.model_name, "default");
    assert_eq!(state.new_chat.model_button_label(), "默认模型 Medium");
    assert_eq!(
        state.new_chat.approval.next_safe(),
        ApprovalMode::AcceptEdits
    );
    assert!(ApprovalMode::FullAccess.is_dangerous());
    // 未选择项目时不能提交
    state.new_chat.input.value = "未选项目不应提交".to_owned();
    assert!(state.submit_new_chat_draft().is_none());
    state.new_chat.input.value.clear();

    // 无对话标签时，show_last_chat_or_new 会创建「本地 + 未选项目」的新对话
    state.show_last_chat_or_new();
    assert_eq!(state.active_tab().kind, TabKind::NewChat);
    assert_eq!(state.new_chat.host, HostKind::ThisPc);
    assert_eq!(state.new_chat.project_id, None);
    assert!(!state.new_chat.focused);

    state.open_new_chat_tab(Some(101));
    assert_eq!(state.active_tab().kind, TabKind::NewChat);
    assert_eq!(state.active_tab().display_title(), "新对话");
    assert_eq!(state.new_chat.project_id, Some(101));
    assert!(state.new_chat.focused);

    state.new_chat.input.value = "分析 ArcPi 启动流程".to_owned();
    let created = state.submit_new_chat_draft();
    assert!(created.is_some());
    assert_eq!(state.active_tab().kind, TabKind::Workspace);
    assert_eq!(state.active_tab().display_title(), "分析 ArcPi 启动流程");
    assert_eq!(state.active_tab().agent.as_deref(), Some("Claude"));
    assert!(state.new_chat.input.value.is_empty());

    // 切到设置页后调用 show_last_chat_or_new 回到上一个会话标签
    let last_chat_id = state.active_tab().id;
    state.open_settings_page();
    assert!(state.settings_open);
    state.show_last_chat_or_new();
    assert!(!state.settings_open);
    assert_eq!(state.active_tab().id, last_chat_id);

    let (x, y) = clamp_menu_pos_above((300.0, 500.0), (360.0, 240.0), (1240.0, 780.0));
    assert!(y < 500.0);
    assert!(x >= 8.0);
}
#[test]
fn active_chat_trace_toggle_and_reply_append_work() {
    let mut state = FmState::new();
    state.open_session_tab("arcpi-core", "实现会话流", "Claude");
    let key = state.active_tab().chat_key().to_owned();

    let initial = state.ensure_chat_thread(&key);
    assert_eq!(initial.items.len(), 3);
    if let ChatMessageItem::Trace(g) = &initial.items[1] {
        assert!(g.expanded);
        let gid = g.id;
        state.toggle_trace_group(&key, gid);
    } else {
        panic!("expected trace group");
    }
    if let ChatMessageItem::Trace(g) = &state.ensure_chat_thread(&key).items[1] {
        assert!(!g.expanded);
    }

    state.chat_reply_input.value = "继续补充单测".to_owned();
    assert!(state.submit_chat_reply());
    assert!(state.chat_reply_input.value.is_empty());
    assert_eq!(state.ensure_chat_thread(&key).items.len(), 6);

    // 思考卡片译文与导航抽屉、Git 分支 Mock 切换
    state.set_trace_step_translation(&key, 1, 1, true);
    if let ChatMessageItem::Trace(g) = &state.ensure_chat_thread(&key).items[1] {
        assert!(g.steps[0].show_translation);
    }
    state.toggle_chat_nav(&key);
    assert!(state.ensure_chat_thread(&key).nav_open);
    state.set_chat_nav_hover(&key, Some(1), true);
    assert_eq!(state.ensure_chat_thread(&key).nav_hover_tick, Some(1));
    state.select_chat_nav_item(&key, 1);
    assert!(!state.ensure_chat_thread(&key).nav_open);
    assert_eq!(state.ensure_chat_thread(&key).nav_active_idx, 1);
    assert_eq!(state.ensure_chat_thread(&key).nav_items.len(), 2);
    state.set_chat_git_branch(&key, "main".to_owned());
    assert_eq!(
        state.ensure_chat_thread(&key).git_branch.as_deref(),
        Some("main")
    );
    assert!(!state.ensure_chat_thread(&key).context_detail_open);
    state.toggle_chat_context_detail(&key);
    assert!(state.ensure_chat_thread(&key).context_detail_open);

    let (rx, ry) = clamp_menu_pos_above_right((1120.0, 680.0), (344.0, 296.0), (1240.0, 780.0));
    assert!(ry < 680.0);
    assert!(rx + 344.0 <= 1230.0);

    // 基于输入框真实边界的 bottom 锚定：
    // - 内部按钮锚在对应按钮行顶边上方 6px；
    // - 托盘底栏按钮锚在输入框下边框上方 6px。
    let comp = [300.0, 560.0, 1120.0, 700.0];
    let inner_bar_top = 616.0;
    let card_bottom = 656.0;
    let (lx, lb) = composer_popover_pos(
        comp,
        inner_bar_top,
        320.0,
        356.0,
        (1280.0, 760.0),
        PopoverAlign::Left,
    );
    assert_eq!(lx, 300.0);
    assert_eq!(lb, 760.0 - inner_bar_top + 6.0);

    let (rx2, rb2) = composer_popover_pos(
        comp,
        card_bottom,
        1080.0,
        348.0,
        (1280.0, 760.0),
        PopoverAlign::Right,
    );
    assert_eq!(rx2, 1120.0 - 348.0);
    assert_eq!(rb2, 760.0 - card_bottom + 6.0);

    let (cx, cb) = composer_popover_pos(
        comp,
        card_bottom,
        520.0,
        300.0,
        (1280.0, 760.0),
        PopoverAlign::AnchorClamped,
    );
    assert!(cx >= comp[0] && cx + 300.0 <= comp[2]);
    assert_eq!(cb, rb2);

    // 文件修改区三级展开、全展开、撤销/恢复状态流转
    if let ChatMessageItem::Assistant {
        changes: Some(set), ..
    } = &state.ensure_chat_thread(&key).items[2]
    {
        assert!(!set.expanded);
        assert_eq!(set.total_additions(), 5);
        assert_eq!(set.total_deletions(), 1);
        assert!(!set.files[0].expanded);
    } else {
        panic!("expected sample file change set");
    }
    state.toggle_change_set(&key, 2);
    if let ChatMessageItem::Assistant {
        changes: Some(set), ..
    } = &state.ensure_chat_thread(&key).items[2]
    {
        assert!(set.expanded);
    }
    state.toggle_changed_file(&key, 2, 101);
    if let ChatMessageItem::Assistant {
        changes: Some(set), ..
    } = &state.ensure_chat_thread(&key).items[2]
    {
        assert!(set.files[0].expanded);
        assert!(!set.files[1].expanded);
    }
    state.expand_all_changed_files(&key, 2);
    if let ChatMessageItem::Assistant {
        changes: Some(set), ..
    } = &state.ensure_chat_thread(&key).items[2]
    {
        assert!(set.files.iter().all(|f| f.expanded));
    }
    state.toggle_revert_change_set(&key, 2);
    if let ChatMessageItem::Assistant {
        changes: Some(set), ..
    } = &state.ensure_chat_thread(&key).items[2]
    {
        assert!(set.reverted);
    }

    // 右侧拓展面板模式切换与真实目录只读读取
    let tmp = std::env::temp_dir().join(format!("arcpi-rp-test-{}", std::process::id()));
    let sub = tmp.join("alpha_dir");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&sub).expect("create temp sub dir");
    std::fs::write(tmp.join("z_file.txt"), b"hello").expect("write temp file");
    let entries = read_local_dir(&tmp).expect("read temp dir");
    assert_eq!(entries.len(), 2);
    assert!(entries[0].is_dir);
    assert_eq!(entries[0].name, "alpha_dir");
    assert!(!entries[1].is_dir);
    assert_eq!(entries[1].name, "z_file.txt");
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(read_local_dir(std::path::Path::new("__arcpi_missing_dir__")).is_err());

    state.toggle_right_panel_mode(RightPanelMode::Launcher);
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);
    state.toggle_right_panel_mode(RightPanelMode::Launcher);
    assert!(!state.right_panel.open);

    // 启动页原地替换为 Git，再点 + 复开空启动页，点非多开模式（Git）复用并移除多余启动页
    state.toggle_right_panel_mode(RightPanelMode::Launcher);
    state.set_right_panel_mode(RightPanelMode::Git);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);
    state.open_right_panel_launcher();
    assert_eq!(state.right_panel.tabs.len(), 2);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);
    // 连点 + 复用现有 Launcher，不堆积空页
    state.open_right_panel_launcher();
    assert_eq!(state.right_panel.tabs.len(), 2);
    state.set_right_panel_mode(RightPanelMode::Git);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);

    // 终端与文件支持多开并独立记住目录
    state.open_right_panel_launcher();
    state.set_right_panel_mode(RightPanelMode::Terminal);
    state.open_right_panel_launcher();
    state.set_right_panel_mode(RightPanelMode::Terminal);
    assert_eq!(state.right_panel.tabs.len(), 3);
    state.select_right_panel_tab(1);
    assert_eq!(state.right_panel.active_tab_idx, 1);

    // 关闭非激活标签修正激活索引；关闭最后一个标签自动收起面板
    state.close_right_panel_tab(0);
    assert_eq!(state.right_panel.tabs.len(), 2);
    assert_eq!(state.right_panel.active_tab_idx, 0);
    state.close_right_panel_tab(0);
    state.close_right_panel_tab(0);
    assert!(!state.right_panel.open);
    assert!(state.right_panel.tabs.is_empty());

    // 关闭全部后再次打开看板，自动恢复并创建看板标签
    state.toggle_right_panel_mode(RightPanelMode::Apps);
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Apps);
    state.right_panel.custom_width = Some(412.0);
    state.toggle_right_panel_expand();
    assert!(state.right_panel.expanded);
    assert_eq!(state.right_panel.custom_width, None);
}

#[test]
fn open_right_panel_preserves_existing_tabs_and_falls_back_to_launcher() {
    let mut state = FmState::new();
    // 1. 首次打开：默认仅有 Launcher（新建面板）
    state.open_right_panel();
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);

    // 2. 切到 Git 后收起再展开：恢复 Git，不新增新建面板标签
    state.set_right_panel_mode(RightPanelMode::Git);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);
    state.close_right_panel();
    assert!(!state.right_panel.open);
    state.open_right_panel();
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);

    // 3. 多标签收起再展开：保留原 active_tab_idx 与标签列表
    state.open_right_panel_launcher();
    state.set_right_panel_mode(RightPanelMode::Files);
    assert_eq!(state.right_panel.tabs.len(), 2);
    state.select_right_panel_tab(0);
    assert_eq!(state.right_panel.active_tab_idx, 0);
    state.close_right_panel();
    state.open_right_panel();
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.tabs.len(), 2);
    assert_eq!(state.right_panel.active_tab_idx, 0);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);

    // 4. 关闭全部标签后再展开：自动回退创建 Launcher（新建面板）
    while !state.right_panel.tabs.is_empty() {
        state.close_right_panel_tab(0);
    }
    assert!(!state.right_panel.open);
    assert!(state.right_panel.tabs.is_empty());
    state.open_right_panel();
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Launcher);
}

#[test]
fn open_new_chat_tab_recovers_when_tabs_empty() {
    let mut state = FmState::new();
    state.tabs.clear();
    state.open_new_chat_tab(None);
    assert_eq!(state.tabs.len(), 1);
    assert_eq!(state.active_tab_idx, 0);
    assert_eq!(state.active_tab().kind, TabKind::NewChat);
}

#[test]
fn session_config_event_updates_model_catalog_permission_and_fast_state() {
    let mut state = FmState::new();
    let key = "cfg-test";
    state.apply_agent_event(
        key,
        &AgentEvent::SessionConfig {
            models: vec![arcpi_contract::AgentModelInfo {
                value: "sonnet".to_owned(),
                resolved_model: Some("claude-sonnet-5-5".to_owned()),
                display_name: "Sonnet".to_owned(),
                description: "Balanced".to_owned(),
                supports_effort: true,
                supported_effort_levels: vec!["low".to_owned(), "high".to_owned()],
                supports_fast_mode: true,
                supports_auto_mode: true,
            }],
            current_model: Some("sonnet".to_owned()),
            permission_mode: Some(PermissionMode::ReadOnly),
            fast_mode_state: Some("off".to_owned()),
            claude_code_version: Some("2.1.332".to_owned()),
            commands: vec![arcpi_contract::AgentCommandInfo {
                name: "compact".to_owned(),
                description: "压缩上下文".to_owned(),
                source: Some("builtin".to_owned()),
                argument_hint: None,
            }],
        },
    );
    assert_eq!(state.claude_models.len(), 1);
    let thread = state.chat_threads.get(key).expect("thread");
    assert_eq!(thread.model_catalog.len(), 1);
    assert_eq!(thread.config_model.as_deref(), Some("sonnet"));
    assert_eq!(thread.telemetry.live_model.as_deref(), Some("sonnet"));
    assert_eq!(thread.config_permission, Some(PermissionMode::ReadOnly));
    assert_eq!(thread.launch_permission, Some(PermissionMode::ReadOnly));
    assert_eq!(thread.fast_mode_state.as_deref(), Some("off"));
    assert_eq!(thread.claude_code_version.as_deref(), Some("2.1.332"));
    assert_eq!(thread.commands.len(), 1);
    assert_eq!(thread.commands[0].name, "compact");
}

#[test]
fn live_claude_events_stream_and_clear_approvals_on_exit() {
    use arcpi_contract::{ApprovalDecision, ApprovalOption, TurnUsage};

    let mut state = FmState::new();
    let created =
        state.create_live_chat_session(101, "Claude", "介绍当前仓库", SessionId::new_v7());
    let (_, _, key) = created.expect("should create live session");
    assert!(state.ensure_chat_thread(&key).is_live);
    assert!(state.ensure_chat_thread(&key).is_streaming);
    assert_eq!(
        state.ensure_chat_thread(&key).live_phase,
        LivePhase::StartingSession
    );

    state.apply_agent_event(
        &key,
        &AgentEvent::SessionStarted {
            external_session_id: "claude-ext-1".to_owned(),
            model: Some("sonnet".to_owned()),
        },
    );
    assert_eq!(
        state.ensure_chat_thread(&key).live_phase,
        LivePhase::Processing
    );

    state.apply_agent_event(
        &key,
        &AgentEvent::SessionStarted {
            external_session_id: "claude-ext-1".to_owned(),
            model: Some("sonnet".to_owned()),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ThinkingDelta {
            text: "先查看目录结构".to_owned(),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ToolCallStarted {
            call_id: "call-1".to_owned(),
            name: "Edit".to_owned(),
            input_json: r#"{"file_path":"src/lib.rs"}"#.to_owned(),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ApprovalRequested {
            external_request_id: "req-1".to_owned(),
            kind: ApprovalKind::FileChange,
            summary: "请求调用工具 Edit".to_owned(),
            details_json: r#"{"file_path":"src/lib.rs"}"#.to_owned(),
            options: vec![ApprovalOption {
                decision: ApprovalDecision::AllowOnce,
                label: "允许一次".to_owned(),
            }],
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::MessageDelta {
            text: "已完成".to_owned(),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::MessageDelta {
            text: "检查。".to_owned(),
        },
    );

    let thread = state.ensure_chat_thread(&key);
    assert_eq!(thread.live_phase, LivePhase::Replying);
    assert_eq!(thread.external_session_id.as_deref(), Some("claude-ext-1"));
    assert_eq!(thread.pending_approvals.len(), 1);
    assert!(matches!(
        thread.items.last(),
        Some(ChatMessageItem::Assistant { parts, .. })
        if parts == &[(false, "已完成检查。".to_owned())]
    ));

    // C3：同一审批只能消费一次
    assert!(state.resolve_pending_approval(&key, "req-1").is_some());
    assert!(state.resolve_pending_approval(&key, "req-1").is_none());

    state.apply_agent_event(
        &key,
        &AgentEvent::TurnCompleted {
            usage: Some(TurnUsage {
                input_tokens: Some(12),
                output_tokens: Some(34),
                ..TurnUsage::default()
            }),
        },
    );
    let done = state.ensure_chat_thread(&key);
    assert!(!done.is_streaming);
    assert_eq!(done.live_phase, LivePhase::Idle);
    assert!(done.context_used_label.contains("46 token"));

    // 继续对话直接进入 Processing（跳过 StartingSession）
    state.start_live_user_turn(&key, "继续补充细节");
    assert_eq!(
        state.ensure_chat_thread(&key).live_phase,
        LivePhase::Processing
    );

    // C4：进程退出必须清空未决审批，严禁自动放行
    state.apply_agent_event(
        &key,
        &AgentEvent::ApprovalRequested {
            external_request_id: "req-2".to_owned(),
            kind: ApprovalKind::CommandExec,
            summary: "请求调用工具 Bash".to_owned(),
            details_json: r#"{"command":"ls"}"#.to_owned(),
            options: vec![],
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ProcessExited {
            exit_code: Some(1),
            stderr_summary: Some("Not logged in".to_owned()),
        },
    );
    let exited = state.ensure_chat_thread(&key);
    assert!(!exited.is_streaming);
    assert!(exited.pending_approvals.is_empty());
    assert!(exited
        .last_error
        .as_deref()
        .is_some_and(|e| e.contains("登录")));
    assert!(exited.stream_started_at.is_none());
}

#[test]
fn switching_session_tabs_isolates_and_restores_right_panel_per_session() {
    let mut state = FmState::new();
    state.open_session_tab("NN_VIZ", "会话A", "Claude Code");
    let idx_a = state.active_tab_idx;
    state.right_panel.open = true;
    state.set_right_panel_mode(RightPanelMode::Terminal);
    let term_id_a = state.right_panel.active_tab().expect("tab a").id;
    state
        .right_panel
        .active_tab_mut()
        .expect("tab a mut")
        .term_cwd = Some(r"E:\bio_inf\NN_VIZ".to_owned());

    state.open_session_tab("tesr-ai", "会话B", "Claude Code");
    let idx_b = state.active_tab_idx;
    assert_ne!(idx_a, idx_b);
    // 新会话拥有独立且默认关闭的右侧边栏，且分配全局唯一 tab id
    assert!(!state.right_panel.open);
    let tab_id_b = state.right_panel.active_tab().expect("tab b").id;
    assert_ne!(term_id_a, tab_id_b);

    state.right_panel.open = true;
    state.set_right_panel_mode(RightPanelMode::Files);
    state
        .right_panel
        .active_tab_mut()
        .expect("tab b mut")
        .browse_path = Some("/home/u/tesr-ai".to_owned());

    // 切回会话 A：完整恢复会话 A 的终端右侧栏
    state.select_tab(idx_a);
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Terminal);
    assert_eq!(state.right_panel.active_tab().expect("tab a").id, term_id_a);
    assert_eq!(
        state
            .right_panel
            .active_tab()
            .expect("tab a")
            .term_cwd
            .as_deref(),
        Some(r"E:\bio_inf\NN_VIZ")
    );

    // 再切回会话 B：完整恢复会话 B 的文件右侧栏
    state.select_tab(idx_b);
    assert!(state.right_panel.open);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Files);
    assert_eq!(
        state
            .right_panel
            .active_tab()
            .expect("tab b")
            .browse_path
            .as_deref(),
        Some("/home/u/tesr-ai")
    );
}

#[test]
fn approval_cancelled_and_turn_completed_clear_stale_approvals() {
    let mut state = FmState::new();
    let key = "arcpi/approval-cancel".to_owned();
    state.start_live_user_turn(&key, "创建文件");
    for req_id in ["req-a", "req-b"] {
        state.apply_agent_event(
            &key,
            &AgentEvent::ApprovalRequested {
                external_request_id: req_id.to_owned(),
                kind: ApprovalKind::FileChange,
                summary: "请求调用工具 Write".to_owned(),
                details_json: "{}".to_owned(),
                options: vec![],
            },
        );
    }
    state.approval_text_answers.insert(
        "req-a".to_owned(),
        std::collections::HashMap::from([(0, "草稿".to_owned())]),
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ApprovalCancelled {
            external_request_id: "req-a".to_owned(),
        },
    );
    let thread = state.ensure_chat_thread(&key);
    assert_eq!(thread.pending_approvals.len(), 1);
    assert_eq!(thread.pending_approvals[0].external_request_id, "req-b");
    assert!(!state.approval_text_answers.contains_key("req-a"));

    state.apply_agent_event(&key, &AgentEvent::TurnCompleted { usage: None });
    assert!(state.ensure_chat_thread(&key).pending_approvals.is_empty());
}

#[test]
fn turn_failed_clears_streaming_and_appends_error_card() {
    let mut state = FmState::new();
    let key = "arcpi/turn-failed".to_owned();
    state.start_live_user_turn(&key, "跑一下");
    state.apply_agent_event(
        &key,
        &AgentEvent::MessageDelta {
            text: "半截输出".to_owned(),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ApprovalRequested {
            external_request_id: "req-turn-failed".to_owned(),
            kind: ApprovalKind::CommandExec,
            summary: "请求调用工具 Bash".to_owned(),
            details_json: r#"{"command":"ls"}"#.to_owned(),
            options: vec![],
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::TurnFailed {
            reason: "配额不足".to_owned(),
        },
    );
    let thread = state.ensure_chat_thread(&key);
    assert!(!thread.is_streaming);
    assert_eq!(thread.live_phase, LivePhase::Idle);
    assert!(thread.pending_approvals.is_empty());
    assert_eq!(thread.last_error.as_deref(), Some("配额不足"));
    assert!(matches!(
        thread.items.last(),
        Some(ChatMessageItem::Assistant { parts, meta, .. })
            if parts[0].1.contains("配额不足") && meta.contains("回合失败")
    ));
}

#[test]
fn resume_failure_clears_external_id_and_queues_handoff() {
    let mut state = FmState::new();
    let key = "arcpi/resume-fail".to_owned();
    state.start_live_user_turn(&key, "继续");
    {
        let thread = state.chat_threads.get_mut(&key).expect("thread");
        thread.external_session_id = Some("stale-ext".to_owned());
        thread.pending_resume = true;
        thread.launch_fork_session = true;
    }
    state.set_session_launch_snapshot(
        &key,
        SessionLaunchSnapshot {
            fork_session: true,
            ..SessionLaunchSnapshot::default()
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::ProcessExited {
            exit_code: Some(1),
            stderr_summary: Some("session not found".to_owned()),
        },
    );
    let thread = state.ensure_chat_thread(&key);
    assert!(thread.external_session_id.is_none());
    assert!(!thread.pending_resume);
    assert!(!thread.launch_fork_session);
    assert!(state
        .launch_snapshots
        .get(&key)
        .is_some_and(|snapshot| !snapshot.fork_session));
    assert!(thread
        .last_error
        .as_deref()
        .is_some_and(|err| err.contains("恢复点")));
    assert!(matches!(
        thread.items.last(),
        Some(ChatMessageItem::Assistant { meta, .. }) if meta.contains("恢复失败")
    ));
    assert_eq!(
        state.pending_agent_handoff.get(&key).map(String::as_str),
        Some("Claude Code")
    );
}

#[test]
fn session_started_clears_pending_resume() {
    let mut state = FmState::new();
    let key = "arcpi/resume-ok".to_owned();
    state.start_live_user_turn(&key, "继续");
    {
        let thread = state.chat_threads.get_mut(&key).expect("thread");
        thread.pending_resume = true;
    }
    state.apply_agent_event(
        &key,
        &AgentEvent::SessionStarted {
            external_session_id: "ext-new".to_owned(),
            model: None,
        },
    );
    let thread = state.ensure_chat_thread(&key);
    assert!(!thread.pending_resume);
    assert_eq!(thread.external_session_id.as_deref(), Some("ext-new"));
    assert!(!state.pending_agent_handoff.contains_key(&key));
}

#[test]
fn subagent_events_render_as_trace_step_with_status_and_summary() {
    let mut state = FmState::new();
    let key = "arcpi/subagent".to_owned();
    state.apply_agent_event(
        &key,
        &AgentEvent::SubagentStarted {
            task_id: "task-1".to_owned(),
            description: "Explore codebase".to_owned(),
            subagent_type: Some("Explore".to_owned()),
            background: false,
        },
    );
    let thread = state.ensure_chat_thread(&key);
    let step = thread
        .items
        .iter()
        .find_map(|item| match item {
            ChatMessageItem::Trace(group) => group.steps.first(),
            _ => None,
        })
        .expect("subagent step");
    assert_eq!(step.kind, TraceKind::Subagent);
    assert_eq!(step.status, TraceStatus::Running);
    assert_eq!(step.detail, "Explore codebase · Explore");

    state.apply_agent_event(
        &key,
        &AgentEvent::SubagentActivity {
            task_id: "task-1".to_owned(),
            summary: "运行工具 Bash".to_owned(),
        },
    );
    state.apply_agent_event(
        &key,
        &AgentEvent::SubagentFinished {
            task_id: "task-1".to_owned(),
            status: "completed".to_owned(),
            summary: Some("Found 3 files".to_owned()),
        },
    );
    let thread = state.ensure_chat_thread(&key);
    let step = thread
        .items
        .iter()
        .find_map(|item| match item {
            ChatMessageItem::Trace(group) => group.steps.first(),
            _ => None,
        })
        .expect("subagent step");
    assert_eq!(step.status, TraceStatus::Completed);
    assert_eq!(
        step.output_text.as_deref(),
        Some("运行工具 Bash\nFound 3 files")
    );
    assert!(step.duration.is_some());
}

#[test]
fn trace_tool_step_tracks_running_then_failed_status_and_duration() {
    let mut state = FmState::new();
    let key = "arcpi/trace-status".to_owned();
    state.apply_agent_event(
        &key,
        &AgentEvent::ToolCallStarted {
            call_id: "call-status".to_owned(),
            name: "Task".to_owned(),
            input_json: r#"{"description":"Explore codebase"}"#.to_owned(),
        },
    );
    let thread = state.ensure_chat_thread(&key);
    let step = thread
        .items
        .iter()
        .find_map(|item| match item {
            ChatMessageItem::Trace(group) => group.steps.first(),
            _ => None,
        })
        .expect("trace step");
    assert_eq!(step.status, TraceStatus::Running);
    assert_eq!(step.detail, "Explore codebase");

    state.apply_agent_event(
        &key,
        &AgentEvent::ToolCallFinished {
            call_id: "call-status".to_owned(),
            output_text: "failed".to_owned(),
            is_error: true,
            inline_diff: None,
        },
    );
    let thread = state.ensure_chat_thread(&key);
    let step = thread
        .items
        .iter()
        .find_map(|item| match item {
            ChatMessageItem::Trace(group) => group.steps.first(),
            _ => None,
        })
        .expect("trace step");
    assert_eq!(step.status, TraceStatus::Failed);
    assert!(step.duration.is_some());
}

#[test]
fn tool_output_over_50kb_keeps_full_text_and_marks_truncated() {
    let mut state = FmState::new();
    let key = "arcpi/large-output".to_owned();
    state.apply_agent_event(
        &key,
        &AgentEvent::ToolCallStarted {
            call_id: "call-big".to_owned(),
            name: "Bash".to_owned(),
            input_json: r#"{"command":"print"}"#.to_owned(),
        },
    );
    let large: String = (0..2000)
        .map(|i| {
            format!(
                "line {i:04} of large tool output
"
            )
        })
        .collect();
    assert!(large.len() > 50 * 1024);
    state.apply_agent_event(
        &key,
        &AgentEvent::ToolCallFinished {
            call_id: "call-big".to_owned(),
            output_text: large.clone(),
            is_error: false,
            inline_diff: None,
        },
    );
    let thread = state.ensure_chat_thread(&key);
    let step = thread
        .items
        .iter()
        .find_map(|item| match item {
            ChatMessageItem::Trace(group) => group.steps.first(),
            _ => None,
        })
        .expect("trace step");
    assert_eq!(step.output_text.as_deref().map(str::len), Some(large.len()));
    assert!(step.output_truncated);
    assert!(step
        .extra_lines_note
        .as_deref()
        .is_some_and(|note| note.contains("可复制完整输出")));
    assert_eq!(step.lines.len(), 12);
}

#[test]
fn split_pane_layout_limits_ratios_and_cleanup() {
    let mut state = FmState::new();
    let mut ids = Vec::new();
    for idx in 0..4 {
        state.open_session_tab("arcpi", &format!("会话{idx}"), "Claude Code");
        ids.push(state.active_tab().id);
    }
    state.start_split_with(ids[0], ids[1]);
    assert!(state.is_split_active());
    assert_eq!(state.tiled_panes, vec![ids[0], ids[1]]);
    assert_eq!(state.active_tab().id, ids[1]);
    state.add_pane_tab(ids[2]);
    state.add_pane_tab(ids[3]);
    assert_eq!(state.tiled_panes.len(), 4);
    assert_eq!(state.active_tab().id, ids[3]);
    let sum: f32 = state.pane_ratios.iter().sum();
    assert!((sum - 1.0).abs() < 0.001);

    // 第 5 栏：提示并替换当前聚焦栏，不产生第 5 栏
    state
        .tabs
        .push(PaneTab::new_session(990, "arcpi", "第5会话", "Claude Code"));
    state.active_tab_idx = state.tabs.len() - 1;
    assert!(!state.add_pane_tab(990));
    assert_eq!(state.tiled_panes.len(), 4);
    assert!(state.tiled_panes.contains(&990));
    assert!(state
        .toast
        .as_ref()
        .is_some_and(|toast| toast.message.contains("最多支持 4 栏并排")));

    // 最大化 / 还原
    state.toggle_maximized_pane(990);
    assert_eq!(state.maximized_pane, Some(990));
    state.toggle_maximized_pane(990);
    assert_eq!(state.maximized_pane, None);

    // 关闭栏位直至退出分屏
    state.close_pane_tab(990);
    assert_eq!(state.tiled_panes.len(), 3);
    state.close_pane_tab(ids[2]);
    state.close_pane_tab(ids[1]);
    assert!(!state.is_split_active());
    assert!(state.tiled_panes.is_empty());
    assert!(state.pane_ratios.is_empty());
}

#[test]
fn chat_drafts_are_preserved_when_switching_session_tabs() {
    let mut state = FmState::new();
    state.open_session_tab("arcpi", "会话A", "Claude Code");
    let tab_a = state.active_tab_idx;
    state.chat_reply_input.set_value("草稿 A");
    state.open_session_tab("arcpi", "会话B", "Claude Code");
    let tab_b = state.active_tab_idx;
    assert!(state.chat_reply_input.value.is_empty());
    state.chat_reply_input.set_value("草稿 B");
    state.select_tab(tab_a);
    assert_eq!(state.chat_reply_input.value, "草稿 A");
    state.select_tab(tab_b);
    assert_eq!(state.chat_reply_input.value, "草稿 B");
}

#[test]
fn text_preview_reads_small_utf8_and_rejects_binary_or_large() {
    let tmp = std::env::temp_dir().join(format!("arcpi-preview-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("dir");
    let text_path = tmp.join("note.txt");
    let bin_path = tmp.join("data.bin");
    let big_path = tmp.join("big.txt");
    std::fs::write(&text_path, "你好 ArcPi").expect("text");
    std::fs::write(&bin_path, [0u8, 1, 2, 3]).expect("bin");
    std::fs::write(&big_path, vec![b'a'; 2048]).expect("big");
    assert_eq!(
        read_text_preview(&text_path.to_string_lossy(), 64 * 1024).as_deref(),
        Some("你好 ArcPi")
    );
    assert!(read_text_preview(&bin_path.to_string_lossy(), 64 * 1024).is_none());
    assert!(read_text_preview(&big_path.to_string_lossy(), 1024).is_none());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn recursive_search_finds_nested_files_and_skips_heavy_dirs() {
    let tmp = std::env::temp_dir().join(format!("arcpi-recurse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("src").join("nested")).expect("dirs");
    std::fs::create_dir_all(tmp.join("node_modules")).expect("node_modules");
    std::fs::write(
        tmp.join("src").join("nested").join("needle.rs"),
        b"fn main() {}",
    )
    .expect("write nested");
    std::fs::write(tmp.join("node_modules").join("needle.js"), b"x").expect("write ignored");
    let path = tmp.to_string_lossy().to_string();

    let mut state = FmState::new();
    state.open_new_tab(path.clone());
    state.search_query.set_value("needle");
    state.search_include_subfolders = true;
    let hits = state.visible_entries_for(&path);
    assert!(hits.iter().any(|entry| entry.name == "needle.rs"));
    assert!(!hits.iter().any(|entry| entry.name == "needle.js"));
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn mention_candidates_list_project_files_and_directories() {
    let tmp = std::env::temp_dir().join(format!("arcpi-mention-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("src")).expect("create src");
    std::fs::write(tmp.join("Cargo.toml"), b"[package]").expect("write file");
    std::fs::write(tmp.join("src").join("main.rs"), b"fn main() {}").expect("write main");
    let path = tmp.to_string_lossy().to_string();

    let mut state = FmState::new();
    let pid = state
        .add_host_project(HostKind::ThisPc, path)
        .expect("add project");
    state.open_new_chat_tab(Some(pid));
    let all = state.mention_candidates("", 10);
    assert!(all.iter().any(|entry| entry == "src/"));
    assert!(all.iter().any(|entry| entry == "Cargo.toml"));
    let src = state.mention_candidates("src/", 10);
    assert!(src.iter().any(|entry| entry == "src/main.rs"));
    let filtered = state.mention_candidates("car", 10);
    assert_eq!(filtered, vec!["Cargo.toml".to_owned()]);
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn active_project_path_resolves_from_active_session_tab() {
    let mut state = FmState::new();
    state.open_new_chat_tab(None);
    assert_eq!(state.active_project_path(), None);

    // 不经过新建对话页选择项目，直接打开既有会话标签时也应解析到会话所属项目目录
    state.open_session_tab("arcpi", "实现会话流", "Claude Code");
    assert_eq!(state.new_chat.project_id, None);
    assert_eq!(
        state.active_project_path().as_deref(),
        Some("E:\\bio_inf\\arcpi")
    );

    // 新建对话页仍使用草稿所选项目
    state.open_new_chat_tab(None);
    let pid = state
        .host_projects
        .iter()
        .find(|p| p.name == "arcpi")
        .map(|p| p.id)
        .expect("mock project");
    state.new_chat.project_id = Some(pid);
    assert_eq!(
        state.active_project_path().as_deref(),
        Some("E:\\bio_inf\\arcpi")
    );
}

#[test]
fn format_elapsed_formats_seconds_and_minutes() {
    assert_eq!(format_elapsed(-1.0), "0.0s");
    assert_eq!(format_elapsed(0.42), "0.4s");
    assert_eq!(format_elapsed(12.34), "12.3s");
    assert_eq!(format_elapsed(65.9), "1m 05s");
    assert_eq!(format_elapsed(120.0), "2m 00s");
}

#[test]
fn agent_labels_are_used_for_stream_and_process_exit_messages() {
    let mut state = FmState::new();
    let key = "codex-thread-label";
    let mut thread = ChatThread::live_for("hello");
    thread.set_agent_label("Codex");
    state.chat_threads.insert(key.to_owned(), thread);
    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::MessageDelta {
            text: "reply".to_owned(),
        },
    );
    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::ProcessExited {
            exit_code: Some(2),
            stderr_summary: None,
        },
    );
    let thread = state.chat_threads.get(key).expect("thread");
    let combined: Vec<String> = thread
        .items
        .iter()
        .filter_map(|item| match item {
            ChatMessageItem::Assistant { parts, meta, .. } => Some(format!(
                "{meta}|{}",
                parts.iter().map(|(_, t)| t.as_str()).collect::<String>()
            )),
            _ => None,
        })
        .collect();
    assert!(combined
        .iter()
        .any(|line| line.contains("Codex · 流式生成中")));
    assert!(combined
        .iter()
        .any(|line| line.contains("Codex · 进程已退出")));
    assert!(combined
        .iter()
        .any(|line| line.contains("Codex 进程异常退出")));
    assert!(!combined.iter().any(|line| line.contains("Claude 进程")));
}

#[test]
fn git_info_applies_behind_and_working_tree_changes() {
    let mut thread = ChatThread::live_for("hi");
    let info = arcpi_core::GitRepoInfo {
        branch: "main".to_owned(),
        upstream: Some("origin/main".to_owned()),
        has_remote: true,
        ahead: 2,
        behind: 1,
        last_commit_subject: Some("init".to_owned()),
        changes: vec![arcpi_core::GitChangeEntry {
            path: "src/main.rs".to_owned(),
            status_code: " M".to_owned(),
            status_label: "修改".to_owned(),
            staged: false,
            additions: Some(3),
            deletions: Some(1),
            conflicted: false,
            untracked: false,
            short_code: 'M',
        }],
        branches: vec![arcpi_core::GitBranchEntry {
            name: "main".to_owned(),
            relative_time: "now".to_owned(),
        }],
        recent_commits: Vec::new(),
        stashes: Vec::new(),
    };
    thread.apply_git_info("E:\repo", Some(info));
    assert!(thread.git_probed);
    assert_eq!(thread.git_branch.as_deref(), Some("main"));
    assert_eq!(thread.git_ahead, 2);
    assert_eq!(thread.git_behind, 1);
    assert_eq!(thread.git_changes.len(), 1);
    assert_eq!(thread.git_changes[0].status_label, "修改");
    thread.apply_git_info("E:\repo", None);
    assert!(thread.git_repo_path.is_none());
    assert!(thread.git_changes.is_empty());
    assert_eq!(thread.git_behind, 0);
}

#[test]
fn pane_tab_history_back_and_forward_navigation_work() {
    let mut tab = PaneTab::new(1, r"C:\tmp\a");
    assert!(!tab.can_back());
    assert!(!tab.can_forward());
    tab.navigate(r"C:\tmp\b".to_owned());
    tab.navigate(r"C:\tmp\c".to_owned());
    assert!(tab.can_back());
    assert!(tab.go_back());
    assert_eq!(tab.path, r"C:\tmp\b");
    assert!(tab.go_back());
    assert_eq!(tab.path, r"C:\tmp\a");
    assert!(!tab.go_back());
    assert!(tab.go_forward());
    assert_eq!(tab.path, r"C:\tmp\b");
    tab.navigate(r"C:\tmp\d".to_owned());
    assert!(!tab.can_forward());
    assert_eq!(tab.path, r"C:\tmp\d");
}

#[test]
fn split_focus_slots_and_chat_render_window_helpers_work() {
    let mut state = FmState::new();
    state.open_session_tab("arcpi", "槽位A", "Claude Code");
    let a = state.active_tab().id;
    state.open_session_tab("arcpi", "槽位B", "Claude Code");
    let b = state.active_tab().id;
    assert!(!state.focus_pane_slot(0));
    state.start_split_with(a, b);
    assert!(state.focus_pane_slot(0));
    assert_eq!(state.active_tab().id, a);
    assert!(state.focus_pane_slot(1));
    assert_eq!(state.active_tab().id, b);
    assert!(!state.focus_pane_slot(4));

    let key = "render-window-thread";
    let mut thread = ChatThread::live_for("q");
    thread.render_limit = 80;
    thread.items = (0..200)
        .map(|i| ChatMessageItem::User {
            text: format!("m{i}"),
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        })
        .collect();
    state.chat_threads.insert(key.to_owned(), thread);
    state.grow_chat_render_limit(key, 40);
    assert_eq!(state.chat_threads.get(key).unwrap().render_limit, 120);
    state.expand_chat_render_all(key);
    assert!(state.chat_threads.get(key).unwrap().render_limit >= 200);
    state.toggle_long_message(key, 7);
    assert!(state
        .chat_threads
        .get(key)
        .unwrap()
        .expanded_long_messages
        .contains(&7));
    state.toggle_long_message(key, 7);
    assert!(!state
        .chat_threads
        .get(key)
        .unwrap()
        .expanded_long_messages
        .contains(&7));
}

#[test]
fn palette_candidates_filter_500_sessions_within_budget() {
    let mut state = FmState::new();
    for idx in 0..500 {
        let pid = if idx % 2 == 0 { 101 } else { 102 };
        if let Some(project) = state.host_projects.iter_mut().find(|p| p.id == pid) {
            project.sessions.push(ProjectSession {
                id: 900_000 + idx,
                title: format!("性能筛选会话 {idx}"),
                agent: "Claude Code".to_owned(),
                created_rank: idx,
                active_rank: idx,
                pinned: false,
                archived: false,
                db_session_id: None,
            });
        }
    }
    let started = Instant::now();
    let results = state.palette_candidates("性能筛选会话 499");
    let elapsed = started.elapsed();
    assert!(results.iter().any(|c| c.label.contains("性能筛选会话 499")));
    assert!(
        elapsed.as_millis() < 1500,
        "palette filtering 500 sessions took {elapsed:?}"
    );
}

#[test]
fn telemetry_computes_real_context_pct_model_and_filters_short_speed_samples() {
    use arcpi_contract::TurnUsage;
    let mut state = FmState::new();
    let db_id = SessionId::new_v7();
    state.host_projects.push(HostProject {
        id: 777,
        host: HostKind::Wsl,
        name: "NN_VIZ".to_owned(),
        path: r"\\wsl$\Ubuntu\home\u\NN_VIZ".to_owned(),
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
            id: 778,
            title: "查看目录".to_owned(),
            agent: "Claude Code".to_owned(),
            created_rank: 1,
            active_rank: 1,
            pinned: false,
            archived: false,
            db_session_id: Some(db_id.clone()),
        }],
    });
    let key = db_id.as_str().to_owned();
    assert_eq!(
        state.active_thread_project_host(&key),
        Some(("NN_VIZ".to_owned(), HostKind::Wsl))
    );

    state.start_live_user_turn(&key, "hello");
    state.apply_agent_event(
        &key,
        &AgentEvent::SessionStarted {
            external_session_id: "ext-1".to_owned(),
            model: Some("claude-sonnet-4-5".to_owned()),
        },
    );
    // 低于 50 token 的短请求不计入 tok/s 采样
    state.apply_agent_event(
        &key,
        &AgentEvent::TurnCompleted {
            usage: Some(TurnUsage {
                input_tokens: Some(1_000),
                output_tokens: Some(20),
                cache_read_tokens: Some(38_000),
                cache_creation_tokens: Some(1_000),
                context_window: Some(200_000),
                ..TurnUsage::default()
            }),
        },
    );
    let t1 = state.ensure_chat_thread(&key);
    assert_eq!(
        t1.telemetry.live_model.as_deref(),
        Some("claude-sonnet-4-5")
    );
    assert_eq!(t1.context_pct, 20);
    assert_eq!(t1.context_used_label, "4万 / 20万");
    assert!(t1.telemetry.speed_readings.is_empty());

    // 有效耗时 >= 500ms 且 output >= 50 时进入采样
    state.start_live_user_turn(&key, "write code");
    if let Some(t) = state.chat_threads.get_mut(&key) {
        t.stream_started_at = Some(Instant::now() - std::time::Duration::from_millis(2000));
    }
    state.apply_agent_event(
        &key,
        &AgentEvent::TurnCompleted {
            usage: Some(TurnUsage {
                input_tokens: Some(2_000),
                output_tokens: Some(100),
                cache_read_tokens: Some(48_000),
                cache_creation_tokens: Some(0),
                context_window: Some(200_000),
                ..TurnUsage::default()
            }),
        },
    );
    let t2 = state.ensure_chat_thread(&key);
    assert_eq!(t2.context_pct, 25);
    assert_eq!(t2.telemetry.speed_readings.len(), 1);
    assert!(t2.tok_per_sec > 0);
}

#[test]
fn right_panel_tab_reorder_and_close_helpers_preserve_active_tab() {
    let mut state = FmState::new();
    state.right_panel.open = true;
    state.right_panel.tabs = vec![
        RightPanelTab::new(1, RightPanelMode::Terminal),
        RightPanelTab::new(2, RightPanelMode::Files),
        RightPanelTab::new(3, RightPanelMode::Git),
    ];
    state.right_panel.active_tab_idx = 2;
    state.reorder_right_panel_tab(0, 2);
    let modes: Vec<RightPanelMode> = state.right_panel.tabs.iter().map(|t| t.mode).collect();
    assert_eq!(
        modes,
        vec![
            RightPanelMode::Files,
            RightPanelMode::Git,
            RightPanelMode::Terminal
        ]
    );
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);

    state.close_right_panel_tabs_to_right(0);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Files);

    state
        .right_panel
        .tabs
        .push(RightPanelTab::new(4, RightPanelMode::Git));
    state.close_right_panel_other_tabs(1);
    assert_eq!(state.right_panel.tabs.len(), 1);
    assert_eq!(state.right_panel.active_tab_idx, 0);
    assert_eq!(state.right_panel.active_mode(), RightPanelMode::Git);
}

#[test]
fn workspace_secondary_history_and_display_cache_behave() {
    let mut state = FmState::new();
    state.dual_pane_enabled = true;
    state.focused_secondary = true;
    state.navigate_current("C:\\alpha");
    state.navigate_current("C:\\beta");
    assert_eq!(state.secondary_path, "C:\\beta");
    assert!(state.workspace_go_back(true));
    assert_eq!(state.secondary_path, "C:\\alpha");
    assert!(state.workspace_go_forward(true));
    assert_eq!(state.secondary_path, "C:\\beta");
    assert!(state.workspace_go_up(true));
    assert_eq!(state.secondary_path, "C:\\");
    assert!(state.workspace_can_back(true));
    assert!(state.workspace_go_back(true));
    assert_eq!(state.secondary_path, "C:\\beta");

    let demo = std::env::temp_dir()
        .join(format!("arcpi-ws-test-{}", std::process::id()))
        .to_string_lossy()
        .into_owned();
    std::fs::create_dir_all(&demo).expect("create demo dir");
    let entry = |name: &str, is_dir: bool, size: u64| MockEntry {
        name: name.to_owned(),
        is_dir,
        modified: "刚刚".to_owned(),
        modified_rank: 10,
        kind_label: if is_dir { "文件夹" } else { "文件" }.to_owned(),
        size_bytes: size,
        size_label: format!("{size} B"),
        hidden: false,
        parent_path: demo.clone(),
        summary: String::new(),
    };
    state.finish_dir_load(
        &demo,
        Ok((
            vec![
                entry("zeta.txt", false, 20),
                entry("src", true, 0),
                entry("alpha.txt", false, 10),
            ],
            true,
        )),
    );
    assert!(state.dir_ui_state(&demo).truncated);
    let names =
        |entries: Vec<MockEntry>| -> Vec<String> { entries.into_iter().map(|e| e.name).collect() };
    assert_eq!(
        names(state.visible_entries_for_display(&demo, "", false)),
        vec!["src", "alpha.txt", "zeta.txt"]
    );
    let prefs = state.prefs_mut(&demo);
    prefs.sort_field = SortField::Size;
    prefs.sort_dir = SortDir::Desc;
    assert_eq!(
        names(state.visible_entries_for_display(&demo, "", false)),
        vec!["src", "zeta.txt", "alpha.txt"]
    );
    assert_eq!(
        names(state.visible_entries_for_display(&demo, "ALP", false)),
        vec!["alpha.txt"]
    );

    let key = FmState::workspace_search_key(&demo, "txt", true, false, false);
    assert!(state.begin_workspace_search(&key));
    assert!(state.workspace_search_pending(&key));
    assert!(state
        .visible_entries_for_display(&demo, "txt", true)
        .is_empty());
    state.finish_workspace_search(&demo, &key, vec![entry("nested.txt", false, 5)]);
    assert!(!state.workspace_search_pending(&key));
    assert_eq!(
        names(state.visible_entries_for_display(&demo, "txt", true)),
        vec!["nested.txt"]
    );

    state.finish_dir_load("C:\\missing", Err("目录不存在".to_owned()));
    assert_eq!(
        state.dir_ui_state("C:\\missing").error.as_deref(),
        Some("目录不存在")
    );
    assert!(state
        .visible_entries_for_display("C:\\missing", "", false)
        .is_empty());
    let _ = std::fs::remove_dir_all(&demo);
}

#[test]
fn new_chat_install_guide_visibility_lifecycle() {
    let mut state = FmState::new();
    // 启动探测未完成前不误闪引导卡
    assert!(!state.should_show_new_chat_install_guide());

    // 探测完成且无已验证 Agent 时展示引导卡
    state.initial_probe_done = true;
    assert!(state.should_show_new_chat_install_guide());

    // 点击「稍后再说」后隐藏
    state.install_guide_dismissed = true;
    assert!(!state.should_show_new_chat_install_guide());

    // 恢复未关闭标志，一旦任一 Agent 检测到版本即自动隐藏
    state.install_guide_dismissed = false;
    assert!(state.should_show_new_chat_install_guide());
    state.profiles.push(AgentProfileRecord {
        id: ProfileId::new_v7(),
        kind: AgentKind::Claude,
        name: "Claude Code".to_owned(),
        executable: "claude".to_owned(),
        default_model: None,
        permission_mode: PermissionMode::Manual,
        extra_args: Vec::new(),
        detected_version: Some("2.1.332".to_owned()),
        last_verified_at: Some(1),
        created_at: 1,
        updated_at: 1,
    });
    assert!(state.has_any_verified_local_agent());
    assert!(!state.should_show_new_chat_install_guide());
}

#[test]
fn open_agent_install_modal_selects_recommended_route_for_local_and_wsl() {
    let mut state = FmState::new();
    state.open_agent_install_modal(AgentKind::Claude, None, None);
    match &state.overlay {
        Some(FmOverlay::AgentInstallModal(modal)) => {
            assert_eq!(modal.kind, AgentKind::Claude);
            assert!(modal.wsl_distro.is_none());
            assert_eq!(modal.selected_route_id, "ps-script");
        }
        other => panic!("expected AgentInstallModal, got {other:?}"),
    }

    state.open_agent_install_modal(AgentKind::Codex, None, Some("Ubuntu".to_owned()));
    match &state.overlay {
        Some(FmOverlay::AgentInstallModal(modal)) => {
            assert_eq!(modal.kind, AgentKind::Codex);
            assert_eq!(modal.wsl_distro.as_deref(), Some("Ubuntu"));
            assert_eq!(modal.selected_route_id, "wsl-script");
        }
        other => panic!("expected AgentInstallModal, got {other:?}"),
    }

    state.open_agent_install_modal(AgentKind::Pi, None, None);
    match &state.overlay {
        Some(FmOverlay::AgentInstallModal(modal)) => {
            assert_eq!(modal.selected_route_id, "npm");
        }
        other => panic!("expected AgentInstallModal, got {other:?}"),
    }
}

#[test]
fn missing_cli_context_clears_on_recovery() {
    let mut state = FmState::new();
    let key = "proj/sess-1";
    let mut thread = ChatThread::live_for("hi");
    thread.missing_cli = Some(MissingCliContext {
        kind: AgentKind::Codex,
        profile_id: None,
        wsl_distro: None,
        error: "未找到可执行文件: codex".to_owned(),
    });
    state.chat_threads.insert(key.to_owned(), thread);
    assert!(state
        .chat_threads
        .get(key)
        .and_then(|t| t.missing_cli.as_ref())
        .is_some());

    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::SessionStarted {
            external_session_id: "ext-1".to_owned(),
            model: None,
        },
    );
    assert!(state
        .chat_threads
        .get(key)
        .and_then(|t| t.missing_cli.as_ref())
        .is_none());
}

#[test]
fn sidebar_defaults_expand_this_pc_and_hide_empty_favorites() {
    let mut state = FmState::new();
    let this_pc = state
        .sidebar_sections
        .iter()
        .find(|s| s.id == SidebarSectionId::ThisPc)
        .expect("ThisPc section");
    let wsl = state
        .sidebar_sections
        .iter()
        .find(|s| s.id == SidebarSectionId::Wsl)
        .expect("Wsl section");
    assert!(this_pc.expanded);
    assert!(!wsl.expanded);
    assert!(state.global_pinned_projects().is_empty());

    let project = state
        .host_projects
        .first()
        .expect("default test project")
        .clone();
    state.toggle_project_pin_global(project.id);
    let pinned = state.global_pinned_projects();
    assert_eq!(pinned.len(), 1);
    assert_eq!(pinned[0].name, project.name);
    assert_eq!(pinned[0].path, project.path);
}

#[test]
fn prompt_suggestion_only_stores_when_idle_and_clears_on_activity() {
    let mut state = FmState::new();
    let key = "proj/sess-suggest";
    let mut thread = ChatThread::live_for("hi");
    thread.is_streaming = true;
    state.chat_threads.insert(key.to_owned(), thread);

    // 流式进行中忽略延迟到达的建议语
    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::PromptSuggestion {
            text: "旧建议".to_owned(),
        },
    );
    assert!(state
        .chat_threads
        .get(key)
        .and_then(|t| t.prompt_suggestion.as_ref())
        .is_none());

    // 空闲后写入建议语
    if let Some(t) = state.chat_threads.get_mut(key) {
        t.is_streaming = false;
        t.live_phase = LivePhase::Idle;
    }
    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::PromptSuggestion {
            text: "运行 cargo test 验证改动".to_owned(),
        },
    );
    assert_eq!(
        state
            .chat_threads
            .get(key)
            .and_then(|t| t.prompt_suggestion.as_deref()),
        Some("运行 cargo test 验证改动")
    );

    // 新一轮输出开始自动清空
    state.apply_agent_event(
        key,
        &arcpi_contract::AgentEvent::MessageDelta {
            text: "好的".to_owned(),
        },
    );
    assert!(state
        .chat_threads
        .get(key)
        .and_then(|t| t.prompt_suggestion.as_ref())
        .is_none());
}

#[test]
fn create_live_chat_session_replaces_active_new_chat_tab_without_corrupting_other_tabs() {
    let mut state = FmState::new();
    let pid = state.host_projects[0].id;
    state.tabs = vec![
        PaneTab::new_session(10, "arcpi", "arcpi介绍", "Claude Code"),
        PaneTab::new_session(11, "arcpi", "你好", "Codex"),
        PaneTab::new_chat(12),
    ];
    state.active_tab_idx = 2;

    let created = state.create_live_chat_session(
        pid,
        "Codex",
        "今天洛杉矶的天气",
        arcpi_contract::SessionId::new_v7(),
    );
    assert!(created.is_some());
    assert_eq!(state.tabs.len(), 3);
    assert_eq!(state.active_tab_idx, 2);
    assert_eq!(state.tabs[0].path, "arcpi/arcpi介绍");
    assert_eq!(state.tabs[0].agent.as_deref(), Some("Claude Code"));
    assert_eq!(state.tabs[0].display_title(), "arcpi介绍");
    assert_eq!(state.tabs[1].path, "arcpi/你好");
    assert_eq!(state.tabs[1].agent.as_deref(), Some("Codex"));
    assert_eq!(state.tabs[1].display_title(), "你好");
    assert_eq!(state.tabs[2].kind, TabKind::Workspace);
    assert_eq!(state.tabs[2].agent.as_deref(), Some("Codex"));
    assert_eq!(state.tabs[2].display_title(), "今天洛杉矶的天气");
}
