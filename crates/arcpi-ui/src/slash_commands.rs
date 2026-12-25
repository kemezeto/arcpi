//! `/` 斜杠命令自动补全与输入框情境提示语 / `Tab` 建议（参考 Kettu composer slash & suggestion）。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::components::keycap;
use crate::fm_state::{ChatThread, LivePhase};
use crate::settings_extras::RunningSendMode;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, UiFont as _, FS_11, FS_12, FS_13, FW_STRONG, R_12, R_8, S_12, S_2, S_4, S_6, S_8,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommandSpec {
    pub command: &'static str,
    pub description: &'static str,
    pub argument_hint: Option<&'static str>,
}

pub const SLASH_COMMANDS: &[SlashCommandSpec] = &[
    SlashCommandSpec {
        command: "/compact",
        description: "压缩当前上下文以释放窗口",
        argument_hint: Some("[关注点]"),
    },
    SlashCommandSpec {
        command: "/model",
        description: "切换当前会话使用的模型",
        argument_hint: Some("[模型名]"),
    },
    SlashCommandSpec {
        command: "/permissions",
        description: "查看或调整工具执行权限",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/context",
        description: "查看当前上下文 Token 分布",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/cost",
        description: "查看本会话 Token 与费用",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/status",
        description: "检查会话与工具连接状态",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/memory",
        description: "查看或更新项目记忆",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/mcp",
        description: "管理已连接的 MCP 服务",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/skills",
        description: "列出可用 Skills",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/resume",
        description: "恢复历史会话",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/rewind",
        description: "回退到上一检查点",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/clear",
        description: "清空当前上下文重新开始",
        argument_hint: None,
    },
    SlashCommandSpec {
        command: "/help",
        description: "显示可用斜杠命令帮助",
        argument_hint: None,
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlashMenuTarget {
    Chat,
    NewChat,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashTrigger {
    pub start: usize,
    pub end: usize,
    pub query: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashMenuEntry {
    pub command: String,
    pub description: String,
    pub argument_hint: Option<String>,
    pub source_label: &'static str,
}

fn clamp_char_boundary(text: &str, mut byte: usize) -> usize {
    byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    byte
}

fn starts_slash_word(text: &str, start_byte: usize) -> bool {
    if start_byte == 0 {
        return true;
    }
    text[..start_byte]
        .chars()
        .next_back()
        .is_some_and(|ch| ch.is_whitespace() || !ch.is_ascii())
}

fn source_badge_label(source: Option<&str>) -> &'static str {
    let lower = source.unwrap_or("").to_ascii_lowercase();
    if lower.contains("skill") {
        "Skill"
    } else if lower.contains("prompt") || lower.contains("template") {
        "模板"
    } else if lower == "builtin" {
        "内置"
    } else {
        "Agent"
    }
}

/// 仅对外部扩展来源展示标签，内置命令不显示冗余胶囊。
pub fn visible_source_badge(source_label: &'static str) -> Option<&'static str> {
    if source_label.is_empty() || source_label == "内置" {
        None
    } else {
        Some(source_label)
    }
}

/// 顶层悬浮 `/` 命令弹窗的窗口绝对定位几何。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SlashPopoverLayout {
    pub left: f32,
    pub bottom: f32,
    pub width: f32,
    pub max_list_height: f32,
}

/// 按输入框托盘 `[left, top, right, bottom]` 与视口尺寸计算悬浮锚定位置与高度上限。
pub fn compute_slash_popover_layout(
    tray: [f32; 4],
    viewport_w: f32,
    viewport_h: f32,
) -> SlashPopoverLayout {
    let tray_w = (tray[2] - tray[0]).max(0.0);
    let max_vp_w = (viewport_w - 16.0).max(240.0);
    let width = tray_w.clamp(280.0, 460.0).min(max_vp_w);
    let left = tray[0].clamp(8.0, (viewport_w - width - 8.0).max(8.0));
    let bottom = (viewport_h - tray[1] + 8.0).max(8.0);
    let max_list_height = (tray[1] - 48.0).clamp(112.0, 236.0);
    SlashPopoverLayout {
        left,
        bottom,
        width,
        max_list_height,
    }
}

/// 光标感知的 `/word` 触发识别：开头、空白或非 ASCII（如中文）后可触发，排除路径 `a/b`、`https://`、`/Users/...`。
pub fn slash_at(text: &str, caret_byte: usize) -> Option<SlashTrigger> {
    let caret = clamp_char_boundary(text, caret_byte);
    let prefix = &text[..caret];
    let mut slash_pos = None;
    for (idx, ch) in prefix.char_indices().rev() {
        if ch.is_whitespace() {
            break;
        }
        if ch == '/' && starts_slash_word(text, idx) {
            slash_pos = Some(idx);
            break;
        }
    }
    let start = slash_pos?;
    let mut end = caret;
    for (rel, ch) in text[caret..].char_indices() {
        if ch.is_whitespace() {
            break;
        }
        end = caret + rel + ch.len_utf8();
    }
    let word = &text[start + 1..end];
    if word.contains('/') || word.contains('\\') {
        return None;
    }
    Some(SlashTrigger {
        start,
        end,
        query: word.to_owned(),
    })
}

/// 返回当前应展开弹窗的触发词（已被用户 Esc 或选定关闭的同一位置不重复弹出）。
pub fn active_slash_trigger(
    text: &str,
    caret_byte: usize,
    dismissed_start: Option<usize>,
) -> Option<SlashTrigger> {
    let trigger = slash_at(text, caret_byte)?;
    if dismissed_start == Some(trigger.start) {
        return None;
    }
    Some(trigger)
}

/// 当输入以单个 `/` 开头且不含后续路径分隔符时，返回匹配的内置命令补全列表。
pub fn matching_slash_commands(input: &str) -> Vec<&'static SlashCommandSpec> {
    let trimmed = input.trim_start();
    if !trimmed.starts_with('/') || trimmed.contains(' ') {
        return Vec::new();
    }
    if trimmed[1..].contains('/') || trimmed[1..].contains('\\') {
        return Vec::new();
    }
    let lower = trimmed.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .filter(|spec| spec.command.starts_with(&lower))
        .collect()
}

/// 按斜杠查询词（不含前导 `/`）合并内置命令与 Agent 实时命令，前缀命中优先、子串命中次之并去重。
pub fn matching_slash_entries_for_query(
    query: &str,
    live_commands: &[arcpi_contract::AgentCommandInfo],
) -> Vec<SlashMenuEntry> {
    let needle = query.trim().trim_start_matches('/').to_ascii_lowercase();
    let mut all: Vec<SlashMenuEntry> = SLASH_COMMANDS
        .iter()
        .map(|spec| SlashMenuEntry {
            command: spec.command.to_owned(),
            description: spec.description.to_owned(),
            argument_hint: spec.argument_hint.map(str::to_owned),
            source_label: "内置",
        })
        .collect();
    for command in live_commands {
        let name = command.name.trim().trim_start_matches('/');
        if name.is_empty() {
            continue;
        }
        let full = format!("/{name}");
        if all
            .iter()
            .any(|entry| entry.command.eq_ignore_ascii_case(&full))
        {
            continue;
        }
        let description = if command.description.trim().is_empty() {
            command.source.clone().unwrap_or_default()
        } else {
            command.description.clone()
        };
        all.push(SlashMenuEntry {
            command: full,
            description,
            argument_hint: command.argument_hint.clone(),
            source_label: source_badge_label(command.source.as_deref()),
        });
    }
    if needle.is_empty() {
        return all;
    }
    let mut starts = Vec::new();
    let mut contains = Vec::new();
    for entry in all {
        let bare = entry.command.trim_start_matches('/').to_ascii_lowercase();
        if bare.starts_with(&needle) {
            starts.push(entry);
        } else if bare.contains(&needle) {
            contains.push(entry);
        }
    }
    starts.extend(contains);
    starts
}

/// 兼容旧签名：从整行输入提取 `/` 触发词并返回合并补全项。
pub fn matching_slash_entries(
    input: &str,
    live_commands: &[arcpi_contract::AgentCommandInfo],
) -> Vec<SlashMenuEntry> {
    let trimmed = input.trim_start();
    if !trimmed.starts_with('/') || trimmed.contains(' ') {
        return Vec::new();
    }
    if trimmed[1..].contains('/') || trimmed[1..].contains('\\') {
        return Vec::new();
    }
    matching_slash_entries_for_query(&trimmed[1..], live_commands)
}

/// 就地替换触发词 `text[trigger.start..trigger.end]` 为 `command`，保留前后正文并返回新光标字节位置。
pub fn apply_slash_choice(text: &str, trigger: &SlashTrigger, command: &str) -> (String, usize) {
    let start = clamp_char_boundary(text, trigger.start);
    let end = clamp_char_boundary(text, trigger.end).max(start);
    let normalized = format!("/{}", command.trim().trim_start_matches('/'));
    let before = &text[..start];
    let after = &text[end..];
    let needs_space = !after.starts_with(char::is_whitespace);
    let mut next = String::with_capacity(
        before.len() + normalized.len() + usize::from(needs_space) + after.len(),
    );
    next.push_str(before);
    next.push_str(&normalized);
    if needs_space {
        next.push(' ');
    }
    let new_caret = next.len();
    next.push_str(after);
    (next, new_caret)
}

/// 回复输入框空态展示内容：纯情境占位或带 `Tab` 键帽的预测建议语。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplyPlaceholder {
    Plain(String),
    Suggestion { preview: String, full: String },
}

/// 规范化建议语预览文本：折叠换行与多余空白，并按字符安全截断至 ≤ 120 字符。
pub fn normalize_suggestion_preview(raw: &str) -> String {
    let collapsed = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = collapsed.chars();
    let preview: String = chars.by_ref().take(120).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

/// 根据会话实时状态计算空输入框占位文案或下一条 `Tab` 建议语。
pub fn resolve_reply_placeholder(
    thread: &ChatThread,
    agent_label: &str,
    running_mode: RunningSendMode,
    suggestions_enabled: bool,
) -> ReplyPlaceholder {
    if thread.live_phase == LivePhase::StartingSession {
        return ReplyPlaceholder::Plain(format!("正在启动 {agent_label}…"));
    }
    if !thread.pending_approvals.is_empty() {
        let has_user_input = thread
            .pending_approvals
            .iter()
            .any(|p| p.kind_label == "用户输入");
        return ReplyPlaceholder::Plain(if has_user_input {
            "等待你的回答".to_owned()
        } else {
            "等待你的审批".to_owned()
        });
    }
    if thread.is_streaming {
        return ReplyPlaceholder::Plain(match running_mode {
            RunningSendMode::Queue => "排队一条消息 · Esc 停止".to_owned(),
            RunningSendMode::Interrupt => "立即发送一条消息 · Esc 停止".to_owned(),
        });
    }
    if suggestions_enabled {
        if let Some(full) = thread
            .prompt_suggestion
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return ReplyPlaceholder::Suggestion {
                preview: normalize_suggestion_preview(full),
                full: full.to_owned(),
            };
        }
    }
    ReplyPlaceholder::Plain("回复…（/ 命令，@ 文件）".to_owned())
}

/// 渲染悬浮于输入框上方的紧凑 `/` 斜杠命令补全菜单（无触发或无匹配时返回 `None`）。
#[allow(clippy::too_many_arguments)]
pub fn render_slash_menu(
    target: SlashMenuTarget,
    text: &str,
    caret: usize,
    live_commands: &[arcpi_contract::AgentCommandInfo],
    selected_idx: usize,
    dismissed_start: Option<usize>,
    width: f32,
    max_list_height: f32,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> Option<AnyElement> {
    let trigger = active_slash_trigger(text, caret, dismissed_start)?;
    let items = matching_slash_entries_for_query(&trigger.query, live_commands);
    if items.is_empty() {
        return None;
    }
    let total_count = items.len();
    let active_idx = selected_idx.min(total_count - 1);
    let prefix = match target {
        SlashMenuTarget::Chat => "ac",
        SlashMenuTarget::NewChat => "nc",
    };
    let footer_hint = |keys: Vec<AnyElement>, label: &'static str, palette: &FmPalette| {
        div()
            .flex()
            .items_center()
            .gap(px(S_4))
            .children(keys)
            .child(
                div()
                    .text_size(px(FS_11))
                    .text_color(palette.text_disabled())
                    .child(label),
            )
    };
    Some(
        div()
            .id(SharedString::from(format!("{prefix}-slash-menu")))
            .w(px(width))
            .rounded(px(R_12))
            .bg(palette.overlay())
            .border_1()
            .border_color(palette.line_strong())
            .shadow(palette.elev_menu())
            .overflow_hidden()
            .flex()
            .flex_col()
            .child(
                div()
                    .id(SharedString::from(format!("{prefix}-slash-list")))
                    .w_full()
                    .max_h(px(max_list_height))
                    .overflow_y_scroll()
                    .px(px(S_6))
                    .py(px(S_6))
                    .flex()
                    .flex_col()
                    .gap(px(S_2))
                    .children(items.into_iter().enumerate().map(|(idx, spec)| {
                        let is_selected = idx == active_idx;
                        let trigger_click = trigger.clone();
                        let cmd_click = spec.command.clone();
                        let arg_hint = spec.argument_hint.clone();
                        let ext_badge = visible_source_badge(spec.source_label);
                        div()
                            .id(SharedString::from(format!(
                                "{prefix}-slash-opt-{}-{}",
                                idx, spec.command
                            )))
                            .flex_none()
                            .h(px(34.0))
                            .px(px(S_8))
                            .rounded(px(R_8))
                            .bg(if is_selected {
                                palette.selection()
                            } else {
                                palette.clear().into()
                            })
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(S_12))
                            .cursor_pointer()
                            .hover(|s| s.bg(palette.wash_strong()))
                            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                                if *hovered && this.fm.slash_menu_selected != idx {
                                    this.fm.slash_menu_selected = idx;
                                    cx.notify();
                                }
                            }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                let field = match target {
                                    SlashMenuTarget::Chat => &mut this.fm.chat_reply_input,
                                    SlashMenuTarget::NewChat => &mut this.fm.new_chat.input,
                                };
                                let (next, new_caret) =
                                    apply_slash_choice(&field.value, &trigger_click, &cmd_click);
                                field.set_value(next);
                                field.set_caret_byte(new_caret, false);
                                match target {
                                    SlashMenuTarget::Chat => this.fm.chat_reply_focused = true,
                                    SlashMenuTarget::NewChat => this.fm.new_chat.focused = true,
                                }
                                this.fm.slash_menu_selected = 0;
                                this.fm.slash_menu_dismissed_start = Some(trigger_click.start);
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap(px(S_6))
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(2.0))
                                            .h(px(16.0))
                                            .rounded(px(2.0))
                                            .bg(if is_selected {
                                                palette.signal()
                                            } else {
                                                palette.clear().into()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .mono_font()
                                            .text_size(px(FS_13))
                                            .when(is_selected, |el| el.font_weight(FW_STRONG))
                                            .text_color(if is_selected {
                                                palette.text()
                                            } else {
                                                palette.text_muted()
                                            })
                                            .child(SharedString::from(spec.command)),
                                    )
                                    .when_some(arg_hint, |el, hint| {
                                        el.child(
                                            div()
                                                .mono_font()
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_disabled())
                                                .child(hint),
                                        )
                                    }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .justify_end()
                                    .gap(px(S_8))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_size(px(FS_12))
                                            .text_color(if is_selected {
                                                palette.text_muted()
                                            } else {
                                                palette.text_subtle()
                                            })
                                            .truncate()
                                            .child(SharedString::from(spec.description)),
                                    )
                                    .when_some(ext_badge, |el, badge| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .px(px(S_4))
                                                .rounded(px(4.0))
                                                .bg(palette.wash())
                                                .text_size(px(FS_11))
                                                .text_color(palette.text_subtle())
                                                .child(badge),
                                        )
                                    })
                                    .when(ext_badge.is_none() && is_selected, |el| {
                                        el.child(
                                            div()
                                                .flex_none()
                                                .text_size(px(FS_12))
                                                .text_color(palette.text_disabled())
                                                .child("↵"),
                                        )
                                    }),
                            )
                    })),
            )
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .h(px(28.0))
                    .px(px(S_8))
                    .bg(palette.wash())
                    .border_t_1()
                    .border_color(palette.line())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(S_8))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(S_8))
                            .child(footer_hint(
                                vec![keycap("↑↓", palette).into_any_element()],
                                "选择",
                                palette,
                            ))
                            .child(footer_hint(
                                vec![
                                    keycap("Tab", palette).into_any_element(),
                                    keycap("↵", palette).into_any_element(),
                                ],
                                "填入",
                                palette,
                            ))
                            .child(footer_hint(
                                vec![keycap("Esc", palette).into_any_element()],
                                "关闭",
                                palette,
                            )),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(FS_11))
                            .text_color(palette.text_disabled())
                            .child(format!("{total_count} 项")),
                    ),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slash_command_matcher_filters_prefix_and_ignores_paths() {
        let all = matching_slash_commands("/");
        assert_eq!(all.len(), SLASH_COMMANDS.len());

        let co = matching_slash_commands("/co");
        assert!(co.iter().any(|s| s.command == "/compact"));
        assert!(co.iter().any(|s| s.command == "/context"));
        assert!(co.iter().any(|s| s.command == "/cost"));

        assert!(matching_slash_commands("/Users/dev/file.rs").is_empty());
        assert!(matching_slash_commands("/compact now").is_empty());
        assert!(matching_slash_commands("hello").is_empty());

        let live = vec![arcpi_contract::AgentCommandInfo {
            name: "fix-tests".to_owned(),
            description: "Fix failing tests".to_owned(),
            source: Some("prompt".to_owned()),
            argument_hint: Some("[filter]".to_owned()),
        }];
        let entries = matching_slash_entries("/fix", &live);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, "/fix-tests");
        assert_eq!(entries[0].description, "Fix failing tests");
        assert_eq!(entries[0].argument_hint.as_deref(), Some("[filter]"));
        assert_eq!(entries[0].source_label, "模板");
        assert!(matching_slash_entries("/co", &live)
            .iter()
            .any(|entry| entry.command == "/compact"));
    }

    #[test]
    fn slash_at_handles_boundaries_cjk_and_excludes_paths_and_urls() {
        let start = slash_at("/co", 3).expect("leading slash");
        assert_eq!((start.start, start.end, start.query.as_str()), (0, 3, "co"));

        let after_space = slash_at("先检查 /re 后继续", "先检查 /re".len()).expect("after space");
        assert_eq!(after_space.query, "re");

        let after_cjk = slash_at("请执行/sk", "请执行/sk".len()).expect("after CJK");
        assert_eq!(after_cjk.query, "sk");

        assert!(slash_at("foo/bar", 7).is_none());
        assert!(slash_at("https://example.com", 10).is_none());
        assert!(slash_at("/Users/dev/file.rs", 18).is_none());
        assert!(active_slash_trigger("/co", 3, Some(0)).is_none());
        assert!(active_slash_trigger("/co", 3, Some(5)).is_some());
    }

    #[test]
    fn apply_slash_choice_replaces_in_place_and_keeps_surrounding_text() {
        let text = "请先 /co 一下上下文";
        let trigger = slash_at(text, "请先 /co".len()).expect("trigger");
        let (next, caret) = apply_slash_choice(text, &trigger, "/compact");
        assert_eq!(next, "请先 /compact 一下上下文");
        assert_eq!(&next[..caret], "请先 /compact");

        let end_text = "/mo";
        let end_trigger = slash_at(end_text, 3).expect("end trigger");
        let (end_next, end_caret) = apply_slash_choice(end_text, &end_trigger, "/model");
        assert_eq!(end_next, "/model ");
        assert_eq!(end_caret, "/model ".len());
    }

    #[test]
    fn slash_entries_rank_prefix_before_substring() {
        let live = vec![
            arcpi_contract::AgentCommandInfo {
                name: "x-compact-all".to_owned(),
                description: "substring hit".to_owned(),
                source: Some("skill".to_owned()),
                argument_hint: None,
            },
            arcpi_contract::AgentCommandInfo {
                name: "com-check".to_owned(),
                description: "prefix hit".to_owned(),
                source: Some("agent".to_owned()),
                argument_hint: None,
            },
        ];
        let entries = matching_slash_entries_for_query("com", &live);
        assert_eq!(entries[0].command, "/compact");
        assert_eq!(entries[1].command, "/com-check");
        assert_eq!(entries.last().expect("last").command, "/x-compact-all");
    }

    #[test]
    fn placeholder_and_suggestion_preview_follow_session_state() {
        let collapsed = normalize_suggestion_preview("  先跑单测\n\t再看   diff ");
        assert_eq!(collapsed, "先跑单测 再看 diff");
        let long = "测".repeat(130);
        let truncated = normalize_suggestion_preview(&long);
        assert!(truncated.ends_with('…'));
        assert_eq!(truncated.chars().count(), 121);

        let mut thread = ChatThread::live_for("hi");
        thread.live_phase = LivePhase::StartingSession;
        assert_eq!(
            resolve_reply_placeholder(&thread, "Claude Code", RunningSendMode::Queue, true),
            ReplyPlaceholder::Plain("正在启动 Claude Code…".to_owned())
        );

        thread.live_phase = LivePhase::Processing;
        thread.is_streaming = true;
        assert_eq!(
            resolve_reply_placeholder(&thread, "Claude Code", RunningSendMode::Queue, true),
            ReplyPlaceholder::Plain("排队一条消息 · Esc 停止".to_owned())
        );
        assert_eq!(
            resolve_reply_placeholder(&thread, "Claude Code", RunningSendMode::Interrupt, true),
            ReplyPlaceholder::Plain("立即发送一条消息 · Esc 停止".to_owned())
        );

        thread.is_streaming = false;
        thread.live_phase = LivePhase::Idle;
        thread.prompt_suggestion = Some("继续补充集成测试\n并提交".to_owned());
        assert_eq!(
            resolve_reply_placeholder(&thread, "Claude Code", RunningSendMode::Queue, true),
            ReplyPlaceholder::Suggestion {
                preview: "继续补充集成测试 并提交".to_owned(),
                full: "继续补充集成测试\n并提交".to_owned(),
            }
        );
        assert_eq!(
            resolve_reply_placeholder(&thread, "Claude Code", RunningSendMode::Queue, false),
            ReplyPlaceholder::Plain("回复…（/ 命令，@ 文件）".to_owned())
        );
    }

    #[test]
    fn visible_source_badge_hides_builtin_and_keeps_external() {
        assert_eq!(visible_source_badge("内置"), None);
        assert_eq!(visible_source_badge(""), None);
        assert_eq!(visible_source_badge("Skill"), Some("Skill"));
        assert_eq!(visible_source_badge("模板"), Some("模板"));
        assert_eq!(visible_source_badge("Agent"), Some("Agent"));
    }

    #[test]
    fn slash_popover_layout_clamps_width_and_viewport_bounds() {
        let normal = compute_slash_popover_layout([260.0, 620.0, 980.0, 740.0], 1280.0, 800.0);
        assert_eq!(normal.width, 460.0);
        assert_eq!(normal.left, 260.0);
        assert_eq!(normal.bottom, 188.0);
        assert_eq!(normal.max_list_height, 236.0);

        let narrow_low = compute_slash_popover_layout([4.0, 120.0, 220.0, 200.0], 320.0, 260.0);
        assert_eq!(narrow_low.width, 280.0);
        assert_eq!(narrow_low.left, 8.0);
        assert_eq!(narrow_low.bottom, 148.0);
        assert_eq!(narrow_low.max_list_height, 112.0);
    }
}
