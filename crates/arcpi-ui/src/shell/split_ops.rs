//! `shell.rs` 拆分模块：split_ops（由 ADR-012 记录）。

use super::DraggedSession;
use crate::fm_state::{FmState, ToastNotice};
use crate::shell::ArcPiShell;
use gpui::Context;

impl ArcPiShell {
    pub(crate) fn focus_split_slot(&mut self, slot: usize, cx: &mut Context<Self>) {
        if self.fm.focus_pane_slot(slot) {
            self.fm.chat_reply_focused = self.fm.active_tab().agent.is_some();
            cx.notify();
        }
    }

    pub(crate) fn drop_session_into_split(
        &mut self,
        dragged: DraggedSession,
        cx: &mut Context<Self>,
    ) {
        let key = dragged
            .db_session_id
            .as_ref()
            .map(|id| id.as_str().to_owned())
            .unwrap_or_else(|| {
                FmState::session_chat_key(&dragged.project_name, &dragged.title, None)
            });
        let before_active = self.fm.active_tab().id;
        if let Some(db_id) = dragged.db_session_id.clone() {
            self.open_persisted_session(
                &dragged.project_name,
                &dragged.title,
                &dragged.agent,
                &db_id,
                cx,
            );
        } else {
            self.fm
                .open_session_tab(&dragged.project_name, &dragged.title, &dragged.agent);
            self.fm.chat_threads.entry(key.clone()).or_insert_with(|| {
                let mut thread = crate::fm_state::ChatThread::sample_for("开始实现吧");
                thread.set_agent_label(&dragged.agent);
                thread.sync_nav_items();
                thread
            });
        }
        let new_tab_id = self
            .fm
            .tabs
            .iter()
            .find(|tab| tab.chat_key() == key || tab.path == key)
            .map(|tab| tab.id);
        if let Some(new_id) = new_tab_id {
            if self.fm.is_split_active() {
                self.fm.add_pane_tab(new_id);
            } else if before_active != new_id {
                self.fm.start_split_with(before_active, new_id);
            }
            if let Some(thread) = self.fm.chat_threads.get_mut(&key) {
                thread.sync_nav_items();
            }
            self.fm.toast = Some(ToastNotice {
                message: "已将会话拖入分屏".to_owned(),
                can_undo: false,
            });
        }
        cx.notify();
    }
}
