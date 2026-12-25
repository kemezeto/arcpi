//! 流式消息排队（Prompt Queue）：生成期间允许继续输入排队，回合完成后自动按顺序出队发送。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::icon;
use crate::fm_state::{ChatMessageItem, FmState};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_12, R_4, R_8, S_12, S_4, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedPrompt {
    pub id: u64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueAnchor {
    pub index: usize,
    pub before_id: Option<u64>,
    pub after_id: Option<u64>,
}

/// 撤销出队时的锚点恢复：优先插在原后继前，其次插在原前驱后，最后夹紧到原下标。
pub fn restore_queue_index(queue: &[QueuedPrompt], anchor: &QueueAnchor) -> usize {
    if let Some(before_id) = anchor.before_id {
        if let Some(pos) = queue.iter().position(|item| item.id == before_id) {
            return pos;
        }
    }
    if let Some(after_id) = anchor.after_id {
        if let Some(pos) = queue.iter().position(|item| item.id == after_id) {
            return pos + 1;
        }
    }
    anchor.index.min(queue.len())
}

/// 判断是否应按斜杠控制命令跳过前置钩子（排除 `/Users/...` 等路径文本）。
pub fn is_slash_control_command(text: &str) -> bool {
    let trimmed = text.trim_start();
    let Some(rest) = trimmed.strip_prefix('/') else {
        return false;
    };
    let name = rest.split_whitespace().next().unwrap_or("");
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return false;
    }
    matches!(
        name.to_ascii_lowercase().as_str(),
        "clear"
            | "compact"
            | "login"
            | "logout"
            | "model"
            | "permission"
            | "permissions"
            | "cost"
            | "status"
            | "help"
            | "config"
            | "doctor"
            | "context"
            | "memory"
            | "usage"
            | "mcp"
            | "skills"
            | "resume"
            | "rewind"
    )
}

/// 是否可使用原生 fork 上下文：父会话存在外部 ID，且所选助手回复是当前对话末尾。
pub fn fork_can_use_native_context(
    items: &[ChatMessageItem],
    asst_idx: usize,
    has_parent_external_id: bool,
) -> bool {
    if !has_parent_external_id || asst_idx >= items.len() {
        return false;
    }
    !items.iter().skip(asst_idx.saturating_add(1)).any(|item| {
        matches!(
            item,
            ChatMessageItem::User { .. } | ChatMessageItem::Assistant { .. }
        )
    })
}

impl FmState {
    /// 将待发送消息加入指定会话队列。
    pub fn enqueue_chat_prompt(&mut self, key: &str, text: &str) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        let id = self.next_id;
        self.next_id += 1;
        let Some(thread) = self.chat_threads.get_mut(key) else {
            return false;
        };
        if thread.queued_prompts.len() >= 16 {
            return false;
        }
        thread.queued_prompts.push(QueuedPrompt {
            id,
            text: trimmed.to_owned(),
        });
        true
    }

    /// 移除指定排队项并返回锚点（便于撤销恢复）。
    pub fn remove_queued_prompt(
        &mut self,
        key: &str,
        id: u64,
    ) -> Option<(QueuedPrompt, QueueAnchor)> {
        let thread = self.chat_threads.get_mut(key)?;
        let idx = thread.queued_prompts.iter().position(|q| q.id == id)?;
        let before_id = thread.queued_prompts.get(idx + 1).map(|q| q.id);
        let after_id = idx
            .checked_sub(1)
            .and_then(|i| thread.queued_prompts.get(i).map(|q| q.id));
        let item = thread.queued_prompts.remove(idx);
        Some((
            item,
            QueueAnchor {
                index: idx,
                before_id,
                after_id,
            },
        ))
    }

    /// 弹出队首待发送消息。
    pub fn pop_next_queued_prompt(&mut self, key: &str) -> Option<QueuedPrompt> {
        let thread = self.chat_threads.get_mut(key)?;
        if thread.queued_prompts.is_empty() {
            None
        } else {
            Some(thread.queued_prompts.remove(0))
        }
    }

    /// 将排队项上移一位（插队）。
    pub fn move_queued_prompt_up(&mut self, key: &str, id: u64) -> bool {
        let Some(thread) = self.chat_threads.get_mut(key) else {
            return false;
        };
        let Some(idx) = thread.queued_prompts.iter().position(|q| q.id == id) else {
            return false;
        };
        if idx == 0 {
            return false;
        }
        thread.queued_prompts.swap(idx - 1, idx);
        true
    }

    /// 从某条助手消息处分叉出一个新的只读历史副本标签页（不改动原会话）。
    pub fn fork_chat_at_message(
        &mut self,
        source_key: &str,
        asst_item_idx: usize,
    ) -> Option<String> {
        let source = self.chat_threads.get(source_key)?;
        if asst_item_idx >= source.items.len() {
            return None;
        }
        if !matches!(
            source.items[asst_item_idx],
            ChatMessageItem::Assistant { .. }
        ) {
            return None;
        }
        let cloned_items = source.items[..=asst_item_idx].to_vec();
        let agent_label = source.agent_label.clone();
        let source_tab = self.tabs.iter().find(|tab| tab.chat_key() == source_key)?;
        let agent_name = source_tab
            .agent
            .clone()
            .unwrap_or_else(|| agent_label.clone());
        let project_name = source_tab
            .path
            .split('/')
            .next()
            .unwrap_or("ArcPi")
            .to_owned();
        let base_title = source_tab
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&source_tab.path);
        let short_base: String = base_title.chars().take(18).collect();
        let new_title = format!("{short_base} (分叉)");

        let mut forked = source.clone();
        forked.items = cloned_items;
        forked.is_live = false;
        forked.is_streaming = false;
        forked.live_phase = crate::fm_state::LivePhase::Idle;
        forked.live_status_hint.clear();
        forked.stream_started_at = None;
        forked.external_session_id = None;
        forked.pending_resume = false;
        forked.pending_approvals.clear();
        forked.queued_prompts.clear();
        forked.last_error = None;
        forked.missing_cli = None;
        forked.prompt_suggestion = None;
        forked.db_session_id = None;
        forked.sync_nav_items();

        self.open_session_tab(&project_name, &new_title, &agent_name);
        let new_key = self.active_tab().chat_key().to_owned();
        self.chat_threads.insert(new_key.clone(), forked);
        Some(new_key)
    }
}

/// 渲染输入框上方的待发送排队列表。
pub fn render_prompt_queue_bar(
    tab_key: &str,
    items: &[QueuedPrompt],
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    if items.is_empty() {
        return div().into_any_element();
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_4))
        .children(items.iter().enumerate().map(|(idx, q)| {
            let key_steer = tab_key.to_owned();
            let key_up = tab_key.to_owned();
            let key_rm = tab_key.to_owned();
            let qid = q.id;
            let text_preview = q.text.replace('\n', " ");
            div()
                .id(SharedString::from(format!("ac-queue-item-{qid}")))
                .w_full()
                .px(px(S_12))
                .py(px(S_4))
                .rounded(px(R_8))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .child(format!("排队 #{}", idx + 1)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_12))
                        .text_color(palette.text())
                        .truncate()
                        .child(text_preview),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("ac-queue-steer-{qid}")))
                        .px(px(S_6))
                        .py(px(2.0))
                        .rounded(px(R_4))
                        .text_size(px(FS_12))
                        .text_color(palette.signal())
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.steer_queued_prompt(&key_steer, qid, cx);
                        }))
                        .child("引导"),
                )
                .when(idx > 0, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("ac-queue-up-{qid}")))
                            .px(px(S_6))
                            .py(px(2.0))
                            .rounded(px(R_4))
                            .text_size(px(FS_12))
                            .text_color(palette.text_muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()).text_color(palette.text()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.fm.move_queued_prompt_up(&key_up, qid);
                                cx.notify();
                            }))
                            .child("上移"),
                    )
                })
                .child(
                    div()
                        .id(SharedString::from(format!("ac-queue-rm-{qid}")))
                        .p(px(2.0))
                        .rounded(px(R_4))
                        .cursor_pointer()
                        .hover(|s| s.bg(palette.wash_strong()))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.fm.remove_queued_prompt(&key_rm, qid);
                            cx.notify();
                        }))
                        .child(icon(LucideIcon::X, 12.0, palette.text_subtle())),
                )
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restore_queue_index_prefers_successor_then_predecessor() {
        let q = vec![
            QueuedPrompt {
                id: 1,
                text: "a".to_owned(),
            },
            QueuedPrompt {
                id: 3,
                text: "c".to_owned(),
            },
        ];
        assert_eq!(
            restore_queue_index(
                &q,
                &QueueAnchor {
                    index: 1,
                    before_id: Some(3),
                    after_id: Some(1),
                }
            ),
            1
        );
        assert_eq!(
            restore_queue_index(
                &q,
                &QueueAnchor {
                    index: 2,
                    before_id: Some(99),
                    after_id: Some(1),
                }
            ),
            1
        );
    }

    #[test]
    fn slash_command_classifier_ignores_paths() {
        assert!(is_slash_control_command("/compact"));
        assert!(is_slash_control_command("/model sonnet"));
        assert!(!is_slash_control_command("/Users/me/file.rs"));
        assert!(!is_slash_control_command("hello /compact"));
    }

    #[test]
    fn queue_enqueue_move_pop_and_fork_work() {
        let mut state = FmState::new();
        state.open_session_tab("arcpi", "主会话", "Claude");
        let key = state.active_tab().chat_key().to_owned();
        let _ = state.ensure_chat_thread(&key);

        assert!(state.enqueue_chat_prompt(&key, "第一步"));
        assert!(state.enqueue_chat_prompt(&key, "第二步"));
        let second_id = state.chat_threads[&key].queued_prompts[1].id;
        assert!(state.move_queued_prompt_up(&key, second_id));
        assert_eq!(state.pop_next_queued_prompt(&key).unwrap().text, "第二步");

        let asst_idx = state.chat_threads[&key]
            .items
            .iter()
            .position(|i| matches!(i, ChatMessageItem::Assistant { .. }))
            .unwrap();
        let fork_key = state.fork_chat_at_message(&key, asst_idx).unwrap();
        assert_ne!(fork_key, key);
        assert_eq!(state.chat_threads[&fork_key].items.len(), asst_idx + 1);
        assert!(state.chat_threads[&fork_key].queued_prompts.is_empty());
    }

    #[test]
    fn fork_native_context_requires_latest_assistant_and_parent_external_id() {
        let user = |text: &str| ChatMessageItem::User {
            text: text.to_owned(),
            source: "本机".to_owned(),
            timestamp: "刚刚".to_owned(),
        };
        let assistant = || ChatMessageItem::Assistant {
            parts: vec![(false, "回复".to_owned())],
            meta: String::new(),
            changes: None,
        };
        let items = vec![user("u1"), assistant(), user("u2"), assistant()];
        assert!(fork_can_use_native_context(&items, 3, true));
        assert!(!fork_can_use_native_context(&items, 1, true));
        assert!(!fork_can_use_native_context(&items, 3, false));
    }
}
