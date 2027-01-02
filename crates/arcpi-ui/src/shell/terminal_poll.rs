//! 终端轮询辅助：搜索增量刷新、命令块完成提醒与后台标签未读状态。

use std::time::{Duration, Instant};

use crate::fm_files::RightPanelTab;
use crate::fm_state::RightPanelMode;
use crate::right_panel::terminal_pty::{
    compute_terminal_grid_size_with_cell, find_history_matches, search_regex_invalid,
};
use crate::runtime::{SessionRuntime, SystemNotification};
use crate::shell::{terminal_runtime_id, ArcPiShell};
use crate::terminal_text::normalize_terminal_output;
use gpui::{ClipboardItem, Context};

type FinishedBlock = (u32, bool, Option<i32>, Option<u32>, String);

const SEARCH_REFRESH_INTERVAL: Duration = Duration::from_millis(250);
const LONG_COMMAND_MS: u32 = 10_000;

fn short_command(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return "命令".to_owned();
    }
    let short: String = trimmed.chars().take(40).collect();
    if short.chars().count() < trimmed.chars().count() {
        format!("「{short}…」")
    } else {
        format!("「{short}」")
    }
}

fn format_duration(ms: u32) -> String {
    let secs = ms / 1000;
    if secs < 60 {
        format!("{:.1}s", f64::from(ms) / 1000.0)
    } else if secs < 3600 {
        format!("{}m{}s", secs / 60, secs % 60)
    } else {
        format!("{}h{}m", secs / 3600, (secs / 60) % 60)
    }
}

/// 终端查找增量同步：查询/选项变化时立即重算；新输出到来时按 250ms 节流重算并尽量保持当前匹配。
pub(crate) fn sync_terminal_search(
    tab: &mut RightPanelTab,
    runtime: &mut dyn SessionRuntime,
    term_id: &str,
) -> bool {
    let query = tab.term_search.value.trim();
    if query.is_empty() {
        if tab.term_search_history.is_some()
            || !tab.term_search_matches.is_empty()
            || !tab.term_history_key.is_empty()
            || tab.term_search_invalid
        {
            tab.term_search_history = None;
            tab.term_search_matches.clear();
            tab.term_history_key.clear();
            tab.term_search_match_idx = 0;
            tab.term_search_invalid = false;
            tab.term_search_snapshot_revision = 0;
            return true;
        }
        return false;
    }
    let query = query.to_owned();
    let history_key = format!(
        "{query}\u{1}{}\u{1}{}\u{1}{}",
        tab.term_search_case_sensitive, tab.term_search_whole_word, tab.term_search_regex
    );
    let invalid = search_regex_invalid(
        &query,
        tab.term_search_case_sensitive,
        tab.term_search_regex,
    );
    let mut updated = false;
    if tab.term_search_invalid != invalid {
        tab.term_search_invalid = invalid;
        updated = true;
    }
    if invalid {
        if !tab.term_search_matches.is_empty() || tab.term_search_history.is_some() {
            tab.term_search_matches.clear();
            tab.term_search_history = None;
            tab.term_search_match_idx = 0;
            updated = true;
        }
        tab.term_history_key = history_key;
        return updated;
    }
    let revision = tab
        .term_snapshot
        .as_ref()
        .map(|snap| snap.revision)
        .unwrap_or(0);
    let query_changed = tab.term_history_key != history_key || tab.term_search_history.is_none();
    let output_changed = revision != 0 && revision != tab.term_search_snapshot_revision;
    let due = tab
        .term_search_refreshed_at
        .is_none_or(|at| at.elapsed() >= SEARCH_REFRESH_INTERVAL);
    if !query_changed && !(output_changed && due) {
        return updated;
    }
    let previous = tab
        .term_search_matches
        .get(tab.term_search_match_idx)
        .cloned();
    tab.term_search_history = runtime.terminal_history_text(term_id, 5000);
    let matches = tab
        .term_search_history
        .as_ref()
        .map(|history| {
            find_history_matches(
                history,
                &query,
                tab.term_search_case_sensitive,
                tab.term_search_whole_word,
                tab.term_search_regex,
            )
        })
        .unwrap_or_default();
    if query_changed {
        tab.term_search_match_idx = 0;
    } else if let Some(prev) = previous {
        if matches.is_empty() {
            tab.term_search_match_idx = 0;
        } else if let Some(pos) = matches.iter().position(|m| *m == prev) {
            tab.term_search_match_idx = pos;
        } else if let Some(pos) = matches.iter().position(|m| m.line >= prev.line) {
            tab.term_search_match_idx = pos;
        } else {
            tab.term_search_match_idx = matches.len() - 1;
        }
    }
    tab.term_search_matches = matches;
    tab.term_history_key = history_key;
    tab.term_search_invalid = false;
    tab.term_search_snapshot_revision = revision;
    tab.term_search_refreshed_at = Some(Instant::now());
    updated = true;
    updated
}

/// 终端命令块完成检测：后台标签记录未读点；窗口不在前台且长命令结束时发送系统通知。
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_terminal_blocks(
    tab: &mut RightPanelTab,
    runtime: &mut dyn SessionRuntime,
    term_id: &str,
    tab_visible: bool,
    window_active: bool,
    notify_on_complete: bool,
) -> bool {
    let mut updated = false;
    let finished: Vec<FinishedBlock> = tab
        .term_snapshot
        .as_ref()
        .map(|snap| {
            snap.blocks
                .iter()
                .filter(|block| {
                    block.end.is_some()
                        && block.exit.is_some()
                        && !tab.term_finished_blocks.contains(&block.id)
                })
                .map(|block| {
                    let failed = block.exit.is_some_and(|exit| exit != 0)
                        && block
                            .output
                            .is_some_and(|output| block.end.is_some_and(|end| end > output));
                    (
                        block.id,
                        failed,
                        block.exit,
                        block.duration_ms,
                        block.text.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    for (id, failed, exit, duration_ms, text) in finished {
        tab.term_finished_blocks.insert(id);
        updated = true;
        if failed && !tab_visible {
            tab.term_unseen = true;
        }
        let long = duration_ms.is_some_and(|ms| ms >= LONG_COMMAND_MS);
        if long && !window_active && notify_on_complete {
            let name = short_command(&text);
            let duration = format_duration(duration_ms.unwrap_or(0));
            let (title, body) = match exit {
                Some(code) if code != 0 => (
                    "ArcPi · 终端命令失败".to_owned(),
                    format!("{name} 退出码 {code} · 用时 {duration}"),
                ),
                _ => (
                    "ArcPi · 终端命令完成".to_owned(),
                    format!("{name} 已完成 · 用时 {duration}"),
                ),
            };
            runtime.show_system_notification(&SystemNotification {
                title,
                body,
                session_key: format!("terminal:{term_id}"),
            });
            if !tab_visible {
                tab.term_unseen = true;
            }
        }
    }
    if tab_visible && tab.term_unseen {
        tab.term_unseen = false;
        updated = true;
    }
    updated
}

fn cap_terminal_output(output: &mut String) {
    if output.len() > 200_000 {
        let mut cut = output.len() - 200_000;
        while cut < output.len() && !output.is_char_boundary(cut) {
            cut += 1;
        }
        output.drain(..cut);
    }
}

fn apply_terminal_events(
    runtime: &mut dyn SessionRuntime,
    term_id: &str,
    cwd: &mut Option<String>,
    images: &mut crate::right_panel::terminal_images::TerminalImages,
    clipboard: &mut Option<String>,
    toast: &mut Option<String>,
) -> bool {
    let mut updated = false;
    for event in runtime.terminal_take_events(term_id) {
        match event {
            arcpi_contract::TerminalRuntimeEvent::Cwd(path) => {
                if cwd.as_deref() != Some(path.as_str()) {
                    *cwd = Some(path);
                    updated = true;
                }
            }
            arcpi_contract::TerminalRuntimeEvent::Bell => {
                *toast = Some("终端响铃".to_owned());
            }
            arcpi_contract::TerminalRuntimeEvent::Notify { title, body } => {
                let message = if title.is_empty() {
                    body
                } else if body.is_empty() {
                    title
                } else {
                    format!("{title}：{body}")
                };
                if !message.is_empty() {
                    *toast = Some(message);
                }
            }
            arcpi_contract::TerminalRuntimeEvent::Clipboard(text) => {
                *clipboard = Some(text);
            }
            arcpi_contract::TerminalRuntimeEvent::Link { .. } => {}
            arcpi_contract::TerminalRuntimeEvent::Graphics(graphics) => {
                images.apply(graphics);
                updated = true;
            }
        }
    }
    updated
}

fn update_pane_snapshot(
    runtime: &mut dyn SessionRuntime,
    term_id: &str,
    prev: Option<&arcpi_contract::TerminalScreenSnapshot>,
    folded: &std::collections::HashSet<u32>,
    images: &mut crate::right_panel::terminal_images::TerminalImages,
) -> Option<arcpi_contract::TerminalScreenSnapshot> {
    let extra_lines = prev
        .map(|snap| crate::right_panel::terminal_canvas::folded_extra_lines_needed(snap, folded))
        .unwrap_or(0);
    let snap = runtime.terminal_snapshot_with_extra(term_id, extra_lines)?;
    let changed = prev.is_none_or(|prev| {
        prev.revision != snap.revision
            || prev.scroll_offset != snap.scroll_offset
            || prev.cols != snap.cols
            || prev.rows != snap.rows
            || prev.lines.len() != snap.lines.len()
    });
    if changed {
        let oldest = snap.first_line.saturating_sub(snap.scrollback_len as u64);
        images.prune_history(oldest);
        Some(snap)
    } else {
        None
    }
}

/// 轮询所有右侧终端的激活窗格与拆分窗格：尺寸同步、快照、输出、事件、搜索与命令块状态。
pub(crate) fn poll_right_terminals(
    shell: &mut ArcPiShell,
    cx: &mut Context<ArcPiShell>,
    now: Instant,
) -> bool {
    let active_rp_tab_id = if shell.fm.right_panel.open {
        shell
            .fm
            .right_panel
            .active_tab()
            .filter(|t| t.mode == RightPanelMode::Terminal)
            .map(|t| t.id)
    } else {
        None
    };
    let can_resize_term =
        !shell.right_panel_spring.is_animating() && shell.right_panel_drag.is_none();
    let window_active = shell.window_active;
    let notify_complete = shell.fm.settings.notify_on_complete;
    let mut terminal_updated = false;

    for tab in &mut shell.fm.right_panel.tabs {
        if tab.mode != RightPanelMode::Terminal {
            continue;
        }
        let any_started =
            tab.term_started || tab.term_extra_panes.iter().any(|pane| pane.term_started);
        if !any_started {
            continue;
        }
        let is_visible = Some(tab.id) == active_rp_tab_id;
        if is_visible && tab.term_started {
            let blink_on = (now.duration_since(shell.terminal_blink_epoch).as_millis() / 530)
                .is_multiple_of(2);
            if shell.terminal_blink_on != blink_on {
                shell.terminal_blink_on = blink_on;
                terminal_updated = true;
            }
        }
        let active_pane_id = tab.term_pane_id;
        if tab.term_started {
            let term_id = terminal_runtime_id(tab.id, active_pane_id);
            if is_visible && can_resize_term {
                let vp = shell
                    .right_terminal_viewports
                    .borrow()
                    .get(&term_id)
                    .map(|c| c.get())
                    .unwrap_or((0.0, 0.0));
                if vp.0 > 32.0 && vp.1 > 32.0 {
                    let (cell_w, cell_h) = shell
                        .right_terminal_cells
                        .borrow()
                        .get(&term_id)
                        .map(|c| c.get())
                        .unwrap_or((
                            crate::right_panel::terminal_pty::CELL_W,
                            crate::right_panel::terminal_pty::CELL_H,
                        ));
                    let (cols, rows) =
                        compute_terminal_grid_size_with_cell(vp.0, vp.1, cell_w, cell_h);
                    if (cols, rows) != tab.term_viewport_cells
                        && shell.runtime.terminal_resize(&term_id, cols, rows).is_ok()
                    {
                        tab.term_viewport_cells = (cols, rows);
                    }
                }
            }
            if let Some(snap) = update_pane_snapshot(
                &mut *shell.runtime,
                &term_id,
                tab.term_snapshot.as_ref(),
                &tab.term_folded_blocks,
                &mut tab.term_images,
            ) {
                tab.term_snapshot = Some(snap);
                terminal_updated = true;
            }
            let chunk = shell.runtime.terminal_drain(&term_id);
            if !chunk.is_empty() {
                tab.term_output.push_str(&normalize_terminal_output(&chunk));
                cap_terminal_output(&mut tab.term_output);
                terminal_updated = true;
            }
            let mut clipboard = None;
            let mut toast = None;
            if apply_terminal_events(
                &mut *shell.runtime,
                &term_id,
                &mut tab.term_cwd,
                &mut tab.term_images,
                &mut clipboard,
                &mut toast,
            ) {
                terminal_updated = true;
            }
            if let Some(text) = clipboard {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            if let Some(message) = toast {
                shell.fm.toast = Some(crate::fm_state::ToastNotice {
                    message,
                    can_undo: false,
                });
            }
            if sync_terminal_search(tab, &mut *shell.runtime, &term_id) {
                terminal_updated = true;
            }
            if sync_terminal_blocks(
                tab,
                &mut *shell.runtime,
                &term_id,
                is_visible,
                window_active,
                notify_complete,
            ) {
                terminal_updated = true;
            }
            let running = shell.runtime.terminal_is_running(&term_id);
            if tab.term_running && !running {
                if let Some(bytes) = shell.runtime.terminal_recent_output(&term_id) {
                    if !bytes.is_empty() {
                        tab.term_recent_output = Some(String::from_utf8_lossy(&bytes).into_owned());
                    }
                }
            }
            if tab.term_running != running {
                tab.term_running = running;
                terminal_updated = true;
            }
            let exit_code = if running {
                None
            } else {
                shell.runtime.terminal_exit_code(&term_id)
            };
            if tab.term_exit_code != exit_code {
                tab.term_exit_code = exit_code;
                terminal_updated = true;
            }
            if !running && !tab.term_running && tab.term_started {
                tab.term_started = false;
                terminal_updated = true;
            }
        }
        for extra in &mut tab.term_extra_panes {
            if !extra.term_started {
                continue;
            }
            let term_id = terminal_runtime_id(tab.id, extra.pane_id);
            if let Some(snap) = update_pane_snapshot(
                &mut *shell.runtime,
                &term_id,
                extra.term_snapshot.as_ref(),
                &extra.term_folded_blocks,
                &mut extra.term_images,
            ) {
                extra.term_snapshot = Some(snap);
                terminal_updated = true;
            }
            let chunk = shell.runtime.terminal_drain(&term_id);
            if !chunk.is_empty() {
                extra
                    .term_output
                    .push_str(&normalize_terminal_output(&chunk));
                cap_terminal_output(&mut extra.term_output);
                terminal_updated = true;
            }
            let mut clipboard = None;
            let mut toast = None;
            if apply_terminal_events(
                &mut *shell.runtime,
                &term_id,
                &mut extra.term_cwd,
                &mut extra.term_images,
                &mut clipboard,
                &mut toast,
            ) {
                terminal_updated = true;
            }
            if let Some(text) = clipboard {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            if let Some(message) = toast {
                shell.fm.toast = Some(crate::fm_state::ToastNotice {
                    message,
                    can_undo: false,
                });
            }
            let running = shell.runtime.terminal_is_running(&term_id);
            if extra.term_running && !running {
                if let Some(bytes) = shell.runtime.terminal_recent_output(&term_id) {
                    if !bytes.is_empty() {
                        extra.term_recent_output =
                            Some(String::from_utf8_lossy(&bytes).into_owned());
                    }
                }
            }
            if extra.term_running != running {
                extra.term_running = running;
                terminal_updated = true;
            }
            let exit_code = if running {
                None
            } else {
                shell.runtime.terminal_exit_code(&term_id)
            };
            if extra.term_exit_code != exit_code {
                extra.term_exit_code = exit_code;
                terminal_updated = true;
            }
            if !running && !extra.term_running && extra.term_started {
                extra.term_started = false;
                terminal_updated = true;
            }
            // 后台窗格也检测命令块完成，用于未读红点与长命令通知。
            if let Some(snap) = extra.term_snapshot.as_ref() {
                let mut finished: Vec<FinishedBlock> = snap
                    .blocks
                    .iter()
                    .filter(|block| {
                        block.end.is_some()
                            && block.exit.is_some()
                            && !extra.term_finished_blocks.contains(&block.id)
                    })
                    .map(|block| {
                        let failed = block.exit.is_some_and(|exit| exit != 0)
                            && block
                                .output
                                .is_some_and(|output| block.end.is_some_and(|end| end > output));
                        (
                            block.id,
                            failed,
                            block.exit,
                            block.duration_ms,
                            block.text.clone(),
                        )
                    })
                    .collect();
                for (id, failed, exit, duration_ms, text) in finished.drain(..) {
                    extra.term_finished_blocks.insert(id);
                    if failed {
                        tab.term_unseen = true;
                    }
                    let long = duration_ms.is_some_and(|ms| ms >= LONG_COMMAND_MS);
                    if long && !window_active && notify_complete {
                        let name = short_command(&text);
                        let duration = format_duration(duration_ms.unwrap_or(0));
                        let (title, body) = match exit {
                            Some(code) if code != 0 => (
                                "ArcPi · 终端命令失败".to_owned(),
                                format!("{name} 退出码 {code} · 用时 {duration}"),
                            ),
                            _ => (
                                "ArcPi · 终端命令完成".to_owned(),
                                format!("{name} 已完成 · 用时 {duration}"),
                            ),
                        };
                        shell.runtime.show_system_notification(&SystemNotification {
                            title,
                            body,
                            session_key: format!("terminal:{term_id}"),
                        });
                        tab.term_unseen = true;
                    }
                    terminal_updated = true;
                }
            }
        }
    }

    if terminal_updated {
        cx.notify();
    }
    if let Some((drag_id, dir)) = shell.term_drag_autoscroll {
        let still = shell
            .fm
            .right_panel
            .tabs
            .iter()
            .any(|tab| tab.id == drag_id && tab.term_selecting);
        if still {
            shell.scroll_right_terminal(drag_id, dir, cx);
        } else {
            shell.term_drag_autoscroll = None;
        }
    }
    terminal_updated
}
