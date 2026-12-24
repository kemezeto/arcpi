//! 活跃对话页的运行中后台任务 Dock（首版展示运行中的子 Agent 及最近活动）。

use gpui::{div, prelude::*, px, AnyElement, Context};

use crate::components::{animated_pulse_dot, icon, icon_button, IconButtonSize};
use crate::fm_state::{format_elapsed, ChatMessageItem, ChatThread, TraceKind, TraceStatus};
use crate::icons::LucideIcon;
use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, FS_11, FS_12, FW_STRONG, R_12, R_FULL, S_12, S_24, S_4, S_6, S_8};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ActiveSubagent {
    pub task_id: String,
    pub description: String,
    pub activity: Option<String>,
    pub elapsed_label: Option<String>,
}

fn task_id_from_step(command_text: Option<&str>) -> Option<String> {
    let text = command_text?;
    let rest = text.strip_prefix("[subagent:")?;
    let end = rest.find(']')?;
    let id = rest[..end].trim();
    (!id.is_empty()).then(|| id.to_owned())
}

pub(crate) fn collect_active_subagents(thread: &ChatThread) -> Vec<ActiveSubagent> {
    let mut out = Vec::new();
    for item in &thread.items {
        let ChatMessageItem::Trace(group) = item else {
            continue;
        };
        for step in &group.steps {
            if step.kind != TraceKind::Subagent || step.status != TraceStatus::Running {
                continue;
            }
            let Some(task_id) = task_id_from_step(step.command_text.as_deref()) else {
                continue;
            };
            let activity = step
                .output_text
                .as_deref()
                .and_then(|text| text.lines().rev().find(|line| !line.trim().is_empty()))
                .map(|line| line.trim().chars().take(80).collect::<String>());
            let elapsed_label = step
                .started_at
                .map(|started| format_elapsed(started.elapsed().as_secs_f32()));
            out.push(ActiveSubagent {
                task_id,
                description: step.detail.clone(),
                activity,
                elapsed_label,
            });
        }
    }
    out
}

pub(crate) fn render_background_dock(
    tab_key: &str,
    thread: &ChatThread,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> Option<AnyElement> {
    let active = collect_active_subagents(thread);
    if active.is_empty() {
        return None;
    }
    let can_stop = arcpi_contract::AgentKind::from_label(&thread.agent_label)
        .capabilities()
        .supports_subagent_stop;
    let rows = active.into_iter().map(|task| {
        let stop_key = tab_key.to_owned();
        let stop_task = task.task_id.clone();
        div()
            .flex()
            .items_center()
            .gap(px(S_6))
            .min_w_0()
            .child(icon(LucideIcon::Bot, 12.0, palette.text_subtle()))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .text_size(px(FS_12))
                    .font_weight(FW_STRONG)
                    .text_color(palette.text())
                    .child(task.description),
            )
            .when_some(task.activity, |el, activity| {
                el.child(
                    div()
                        .min_w_0()
                        .max_w(px(260.0))
                        .truncate()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(activity),
                )
            })
            .when_some(task.elapsed_label, |el, elapsed| {
                el.child(
                    div()
                        .flex_none()
                        .px(px(S_6))
                        .py(px(1.0))
                        .rounded(px(R_FULL))
                        .bg(palette.wash())
                        .text_size(px(FS_11))
                        .text_color(palette.text_muted())
                        .child(elapsed),
                )
            })
            .when(can_stop, |el| {
                el.child(
                    icon_button(
                        format!("bg-stop-{}", task.task_id),
                        LucideIcon::Square,
                        IconButtonSize::Small,
                        false,
                        true,
                        palette,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.stop_subagent(&stop_key, &stop_task, cx);
                    })),
                )
            })
    });
    Some(
        div()
            .w_full()
            .flex_none()
            .px(px(S_24))
            .pb(px(S_8))
            .child(
                div()
                    .w_full()
                    .px(px(S_12))
                    .py(px(S_8))
                    .rounded(px(R_12))
                    .bg(palette.card())
                    .border_1()
                    .border_color(palette.line())
                    .flex()
                    .flex_col()
                    .gap(px(S_4))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_6))
                            .text_size(px(FS_12))
                            .font_weight(FW_STRONG)
                            .text_color(palette.text_muted())
                            .child(animated_pulse_dot(
                                "background-dock-pulse",
                                6.0,
                                palette.signal(),
                            ))
                            .child("运行中的后台任务")
                            .child(
                                div()
                                    .px(px(S_6))
                                    .py(px(1.0))
                                    .rounded(px(R_FULL))
                                    .bg(palette.wash())
                                    .text_size(px(FS_11))
                                    .text_color(palette.text_subtle())
                                    .child(format!("{}", rows.len())),
                            ),
                    )
                    .children(rows),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm_state::{ChatThread, TraceGroup, TraceStep};

    #[test]
    fn collects_only_running_subagent_steps() {
        let mut thread = ChatThread::sample_for("hi");
        let mut running = TraceStep::simple(1, TraceKind::Subagent, "子 Agent", "Explore", None);
        running.mark_running();
        running.command_text = Some("[subagent:task-1] Explore".to_owned());
        running.output_text = Some("step one\nstep two".to_owned());
        let mut done = TraceStep::simple(2, TraceKind::Subagent, "子 Agent", "Done", None);
        done.command_text = Some("[subagent:task-2] Done".to_owned());
        thread.items.push(ChatMessageItem::Trace(TraceGroup {
            id: 9,
            summary: "执行过程".to_owned(),
            expanded: true,
            steps: vec![running, done],
        }));
        let active = collect_active_subagents(&thread);
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].task_id, "task-1");
        assert_eq!(active[0].activity.as_deref(), Some("step two"));
        assert!(active[0].elapsed_label.is_some());
    }
}
