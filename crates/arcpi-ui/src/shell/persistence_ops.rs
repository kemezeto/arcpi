//! `ArcPiShell` UI 状态持久化与项目/会话元数据落库辅助（自 `shell.rs` 拆分）。

use super::*;

impl ArcPiShell {
    pub(crate) fn persist_ui_state_if_dirty(&mut self) {
        if self.sidebar_drag.is_some() || self.right_panel_drag.is_some() {
            return;
        }
        let ui = ui_store::snapshot_ui_state(&self.fm, self.sidebar_width);
        let layout = ui_store::build_layout_record(&self.fm, self.sidebar_width);
        let Ok(ui_json) = serde_json::to_string(&ui) else {
            return;
        };
        let layout_json = serde_json::to_string(&layout).unwrap_or_default();
        let key = format!("{ui_json}|{layout_json}");
        if key == self.last_persisted_snapshot {
            return;
        }
        match ui_store::persist_ui_state_json(&mut self.core, &ui_json, &layout) {
            Ok(()) => self.last_persisted_snapshot = key,
            Err(err) => {
                tracing::warn!(error = %err.message, "persist ui state failed");
            }
        }
    }

    pub(crate) fn add_project_persisted(&mut self, host: HostKind, input: String) -> Option<u64> {
        ui_store::add_project(&mut self.core, &mut self.fm, host, input)
    }

    pub(crate) fn rename_project_persisted(&mut self, project_id: u64, new_name: String) -> bool {
        ui_store::rename_project(&mut self.core, &mut self.fm, project_id, new_name)
    }

    pub(crate) fn delete_project_persisted(&mut self, project_id: u64) {
        ui_store::delete_project(&mut self.core, &mut self.fm, project_id);
    }

    pub(crate) fn rename_session_persisted(
        &mut self,
        project_id: u64,
        session_id: u64,
        new_title: String,
    ) -> bool {
        let ok = ui_store::rename_session(
            &mut self.core,
            &mut self.fm,
            project_id,
            session_id,
            new_title,
        );
        if ok {
            self.persist_ui_state_if_dirty();
        }
        ok
    }

    pub(crate) fn toggle_session_pin_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::toggle_session_pin(&mut self.core, &mut self.fm, project_id, session_id);
    }

    pub(crate) fn toggle_session_archive_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::toggle_session_archive(&mut self.core, &mut self.fm, project_id, session_id);
    }

    pub(crate) fn delete_session_persisted(&mut self, project_id: u64, session_id: u64) {
        ui_store::delete_session(&mut self.core, &mut self.fm, project_id, session_id);
    }

    pub(crate) fn undo_last_persisted(&mut self) {
        if let Some(action) = self.fm.undo_last() {
            ui_store::apply_undo(&mut self.core, &self.fm, &action);
        }
    }
}
