//! 侧边栏项目/会话持久化变更与撤销（自 `ui_store.rs` 纯结构拆分）。

use super::*;

fn project_index(fm: &FmState, project_id: u64) -> Option<usize> {
    fm.host_projects.iter().position(|p| p.id == project_id)
}

/// 添加项目并同步 Space（此电脑真实目录与本机 WSL UNC 目录）。
pub fn add_project(
    core: &mut AppCore,
    fm: &mut FmState,
    host: HostKind,
    raw_input: String,
) -> Option<u64> {
    let id = fm.add_host_project(host, raw_input)?;
    let info = fm
        .host_projects
        .iter()
        .find(|p| p.id == id)
        .map(|p| (p.path.clone(), p.name.clone()));
    if let Some((path, name)) = info {
        let valid_dir = match host {
            HostKind::ThisPc => Path::new(&path).is_dir(),
            HostKind::Wsl => arcpi_contract::wsl_target_for_path(&path).is_some(),
        };
        if valid_dir {
            match ensure_space_and_profile(core, &path, &name) {
                Ok((space_id, _)) => {
                    if let Some(project) = fm.host_projects.iter_mut().find(|p| p.id == id) {
                        project.db_space_id = Some(space_id);
                    }
                }
                Err(err) => {
                    tracing::warn!(error = %err.message, "persist project space failed");
                }
            }
        }
    }
    Some(id)
}

pub fn rename_project(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    new_name: String,
) -> bool {
    let Some(idx) = project_index(fm, project_id) else {
        return false;
    };
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    let host = fm.host_projects[idx].host;
    let path = fm.host_projects[idx].path.clone();
    let mut space_id = fm.host_projects[idx].db_space_id.clone();
    let valid_dir = match host {
        HostKind::ThisPc => Path::new(&path).is_dir(),
        HostKind::Wsl => arcpi_contract::wsl_target_for_path(&path).is_some(),
    };
    if space_id.is_none() && valid_dir {
        match ensure_space_and_profile(core, &path, trimmed) {
            Ok((created, _)) => {
                space_id = Some(created.clone());
                fm.host_projects[idx].db_space_id = Some(created);
            }
            Err(err) => {
                tracing::warn!(error = %err.message, "ensure project space on rename failed");
            }
        }
    }
    if let Some(space_id) = &space_id {
        if let Err(err) = core.rename_space(space_id, trimmed) {
            tracing::warn!(error = %err.message, "persist project rename failed");
            return false;
        }
    }
    fm.rename_host_project(project_id, new_name)
}

pub fn delete_project(core: &mut AppCore, fm: &mut FmState, project_id: u64) {
    let Some(idx) = project_index(fm, project_id) else {
        return;
    };
    let space_id = fm.host_projects[idx].db_space_id.clone();
    if let Some(space_id) = &space_id {
        if let Err(err) = core.soft_delete_space(space_id) {
            tracing::warn!(error = %err.message, "persist project delete failed");
            return;
        }
    }
    fm.delete_host_project(project_id);
}

pub fn rename_session(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    session_id: u64,
    new_title: String,
) -> bool {
    let trimmed = new_title.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        if let Err(err) = core.rename_session(&db_id, trimmed) {
            tracing::warn!(error = %err.message, "persist session rename failed");
            return false;
        }
    }
    fm.rename_session(project_id, session_id, new_title)
}

pub fn toggle_session_pin(core: &mut AppCore, fm: &mut FmState, project_id: u64, session_id: u64) {
    let Some(current_pinned) = fm
        .host_projects
        .iter()
        .find(|p| p.id == project_id)
        .and_then(|p| p.sessions.iter().find(|s| s.id == session_id))
        .map(|s| s.pinned)
    else {
        return;
    };
    let next_pinned = !current_pinned;
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        let pin_state = if next_pinned {
            PinState::Pinned
        } else {
            PinState::Today
        };
        if let Err(err) = core.set_session_pin_state(&db_id, pin_state) {
            tracing::warn!(error = %err.message, "persist session pin failed");
            return;
        }
    }
    fm.toggle_session_pin(project_id, session_id);
}

pub fn toggle_session_archive(
    core: &mut AppCore,
    fm: &mut FmState,
    project_id: u64,
    session_id: u64,
) {
    let Some(current_archived) = fm
        .host_projects
        .iter()
        .find(|p| p.id == project_id)
        .and_then(|p| p.sessions.iter().find(|s| s.id == session_id))
        .map(|s| s.archived)
    else {
        return;
    };
    let next_archived = !current_archived;
    if let Some(db_id) = fm.session_db_id_in_project(project_id, session_id) {
        let result = if next_archived {
            core.archive_session(&db_id)
        } else {
            core.restore_session(&db_id)
        };
        if let Err(err) = result {
            tracing::warn!(error = %err.message, "persist session archive failed");
            return;
        }
    }
    fm.toggle_session_archive(project_id, session_id);
}

pub fn delete_session(core: &mut AppCore, fm: &mut FmState, project_id: u64, session_id: u64) {
    let db_id = fm.session_db_id_in_project(project_id, session_id);
    if let Some(db_id) = &db_id {
        if let Err(err) = core.soft_delete_session(db_id) {
            tracing::warn!(error = %err.message, "persist session delete failed");
            return;
        }
    }
    fm.delete_session(project_id, session_id);
}

/// 撤销后同步数据库状态（`fm.undo_last` 已完成内存回滚）。
pub fn apply_undo(core: &mut AppCore, fm: &FmState, action: &UndoAction) {
    match action {
        UndoAction::RestoreDeletedProject { project } => {
            if let Some(space_id) = &project.db_space_id {
                if let Err(err) = core.restore_space(space_id) {
                    tracing::warn!(error = %err.message, "restore project space failed");
                }
            }
        }
        UndoAction::RestoreArchivedSession {
            project_id,
            session_id,
        } => {
            if let Some(db_id) = fm.session_db_id_in_project(*project_id, *session_id) {
                if let Err(err) = core.restore_session(&db_id) {
                    tracing::warn!(error = %err.message, "restore archived session failed");
                }
            }
        }
        UndoAction::RestoreDeletedSession { session, .. } => {
            if let Some(db_id) = &session.db_session_id {
                if let Err(err) = core.restore_deleted_session(db_id) {
                    tracing::warn!(error = %err.message, "restore deleted session failed");
                }
            }
        }
        UndoAction::RestoreArchivedProject { .. } => {}
    }
}
