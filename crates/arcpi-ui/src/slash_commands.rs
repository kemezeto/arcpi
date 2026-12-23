//! `/` 斜杠命令自动补全菜单（借鉴 Kettu composer slash menu，复用 `prompt_queue::is_slash_control_command`）。

use gpui::{div, prelude::*, px, AnyElement, Context, SharedString};

use crate::shell::ArcPiShell;
use crate::theme::{FmPalette, UiFont as _, FS_12, FS_13, R_8, S_12, S_2, S_6, S_8};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SlashCommandSpec {
    pub command: &'static str,
    pub description: &'static str,
}

pub const SLASH_COMMANDS: &[SlashCommandSpec] = &[
    SlashCommandSpec {
        command: "/compact",
        description: "压缩当前上下文以释放窗口",
    },
    SlashCommandSpec {
        command: "/model",
        description: "切换当前会话使用的模型",
    },
    SlashCommandSpec {
        command: "/permissions",
        description: "查看或调整工具执行权限",
    },
    SlashCommandSpec {
        command: "/context",
        description: "查看当前上下文 Token 分布",
    },
    SlashCommandSpec {
        command: "/cost",
        description: "查看本会话 Token 与费用",
    },
    SlashCommandSpec {
        command: "/status",
        description: "检查会话与工具连接状态",
    },
    SlashCommandSpec {
        command: "/memory",
        description: "查看或更新项目记忆",
    },
    SlashCommandSpec {
        command: "/mcp",
        description: "管理已连接的 MCP 服务",
    },
    SlashCommandSpec {
        command: "/skills",
        description: "列出可用 Skills",
    },
    SlashCommandSpec {
        command: "/resume",
        description: "恢复历史会话",
    },
    SlashCommandSpec {
        command: "/rewind",
        description: "回退到上一检查点",
    },
    SlashCommandSpec {
        command: "/clear",
        description: "清空当前上下文重新开始",
    },
    SlashCommandSpec {
        command: "/help",
        description: "显示可用斜杠命令帮助",
    },
];

/// 当输入以单个 `/` 开头且不含后续路径分隔符时，返回匹配的命令补全列表。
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

/// 渲染输入框上方紧凑的 `/` 斜杠命令补全菜单。
pub fn render_slash_menu(
    input: &str,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let items = matching_slash_commands(input);
    if items.is_empty() {
        return div().into_any_element();
    }
    div()
        .id("ac-slash-menu")
        .w_full()
        .max_h(px(210.0))
        .overflow_y_scroll()
        .p(px(S_6))
        .rounded(px(10.0))
        .bg(palette.overlay())
        .border_1()
        .border_color(palette.line_strong())
        .shadow(palette.elev_menu())
        .flex()
        .flex_col()
        .gap(px(S_2))
        .children(items.into_iter().map(|spec| {
            let fill_cmd = format!("{} ", spec.command);
            div()
                .id(SharedString::from(format!("slash-opt-{}", spec.command)))
                .h(px(28.0))
                .px(px(S_8))
                .rounded(px(R_8))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(S_12))
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash_strong()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.chat_reply_input.set_value(fill_cmd.clone());
                    this.fm.chat_reply_focused = true;
                    cx.notify();
                }))
                .child(
                    div()
                        .mono_font()
                        .text_size(px(FS_13))
                        .text_color(palette.text())
                        .child(spec.command),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(FS_12))
                        .text_color(palette.text_subtle())
                        .truncate()
                        .child(spec.description),
                )
        }))
        .into_any_element()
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
    }
}
