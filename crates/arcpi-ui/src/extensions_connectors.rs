//! 「拓展 → 连接器」精选 MCP 目录视图与官方 MCP Registry 在线搜索结果。

use std::collections::HashSet;

use arcpi_contract::{
    filter_connectors, find_matching_managed_for_registry, find_matching_managed_mcp,
    ConnectorCategory, ConnectorFilterKind, ManagedMcpServer, McpConnectorPreset, McpOAuthState,
    RegistryMcpEntry,
};
use gpui::{
    canvas, div, img, prelude::*, px, rgba, svg, AnyElement, Context, MouseButton, Rgba,
    SharedString, Window,
};
use gpui_component::alert::Alert;
use gpui_component::tag::Tag;
use gpui_component::Sizable as _;

use crate::components::{blinking_caret, button, empty_state, icon, ButtonSize, ButtonVariant};
use crate::fm_state::FmState;
use crate::icons::{ConnectorBrandIcon, LucideIcon};
use crate::input::render_field_text_content;
use crate::shell::ArcPiShell;
use crate::theme::{
    FmPalette, FS_11, FS_12, FS_13, FS_14, FS_20, FW_STRONG, R_8, S_12, S_16, S_2, S_20, S_4, S_6,
    S_8,
};

const CARD_RADIUS: f32 = 12.0;

fn with_alpha(color: Rgba, alpha: f32) -> Rgba {
    Rgba {
        r: color.r,
        g: color.g,
        b: color.b,
        a: alpha,
    }
}

fn brand_badge_colors(rgb: u32) -> (Rgba, Rgba, Rgba) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let bg = rgba((rgb << 8) | 0xFF);
    let border = rgba((rgb << 8) | 0xAA);
    let fg = if luminance > 0.62 {
        rgba(0x111827FF)
    } else {
        rgba(0xFFFFFFFF)
    };
    (bg, border, fg)
}

/// 渲染连接器品牌图标徽章（多色 SVG 走 `img()`，单色 Simple Icons 走 `svg()`，其余回退首字母）。
pub(crate) fn render_connector_brand_badge(
    preset: &McpConnectorPreset,
    size: f32,
    palette: &FmPalette,
) -> AnyElement {
    let radius = (size * 0.26).round();
    if let Some(brand) = preset.brand_icon.and_then(ConnectorBrandIcon::from_key) {
        if brand.is_multicolor() {
            return div()
                .size(px(size))
                .flex_none()
                .rounded(px(radius))
                .bg(palette.wash())
                .border_1()
                .border_color(palette.line())
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(brand.asset_path())
                        .size(px((size * 0.64).round()))
                        .flex_none(),
                )
                .into_any_element();
        }
        let (bg, border, fg) = brand_badge_colors(preset.badge_bg_rgb);
        return div()
            .size(px(size))
            .flex_none()
            .rounded(px(radius))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .child(
                svg()
                    .path(brand.asset_path())
                    .size(px((size * 0.56).round()))
                    .text_color(fg),
            )
            .into_any_element();
    }

    let (bg, border, fg) = brand_badge_colors(preset.badge_bg_rgb);
    let font_size = if preset.badge_glyph.chars().count() == 1 {
        size * 0.44
    } else {
        size * 0.34
    };
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(radius))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(font_size))
        .font_weight(FW_STRONG)
        .text_color(fg)
        .child(preset.badge_glyph)
        .into_any_element()
}

/// 渲染官方 MCP Registry 社区条目的传输类型徽章。
pub(crate) fn render_registry_brand_badge(
    is_remote: bool,
    size: f32,
    palette: &FmPalette,
) -> AnyElement {
    let accent = if is_remote {
        palette.success
    } else {
        palette.warning
    };
    div()
        .size(px(size))
        .flex_none()
        .rounded(px((size * 0.26).round()))
        .bg(with_alpha(accent, 0.14))
        .border_1()
        .border_color(with_alpha(accent, 0.3))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(
            if is_remote {
                LucideIcon::Globe
            } else {
                LucideIcon::Terminal
            },
            (size * 0.46).round(),
            accent,
        ))
        .into_any_element()
}

pub(crate) fn render_connectors_body(
    fm: &FmState,
    viewport_w: f32,
    palette: &FmPalette,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext = &fm.settings.extensions;
    let active_category = ext.connector_category;
    let active_filter = ext.connector_filter;
    let query = &ext.connector_search.value;
    let managed = &ext.mcp.servers;
    let can_search_registry = query.trim().chars().count() >= 3;

    let filtered = filter_connectors(active_category, active_filter, query, managed);
    let curated_ids: HashSet<&str> = filtered.iter().map(|p| p.id).collect();
    let installed_count = filtered
        .iter()
        .filter(|p| find_matching_managed_mcp(p, managed).is_some())
        .count();

    let header_row = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_end()
        .justify_between()
        .gap(px(S_12))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(S_2))
                .child(
                    div()
                        .text_size(px(FS_20))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("MCP 连接器"),
                )
                .child(
                    div()
                        .text_size(px(FS_13))
                        .text_color(palette.text_subtle())
                        .child("连上你在用的服务，智能体就能直接读写里面的内容。"),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(render_search_box(fm, palette, window, cx))
                .child(
                    div()
                        .opacity(if can_search_registry || ext.registry_loading {
                            1.0
                        } else {
                            0.5
                        })
                        .child(
                            button(
                                "ext-conn-search-registry",
                                if ext.registry_loading {
                                    "搜索中…"
                                } else {
                                    "搜官方 Registry"
                                },
                                Some(LucideIcon::Globe),
                                ButtonVariant::Standard,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                if !this.fm.settings.extensions.registry_loading {
                                    this.search_mcp_registry_now(cx);
                                }
                            })),
                        ),
                ),
        );

    let category_pills = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_6))
        .child(render_category_pill(
            "ext-conn-cat-all",
            "全部",
            None,
            active_category.is_none(),
            palette,
            cx,
        ))
        .children(ConnectorCategory::ALL.into_iter().map(|cat| {
            render_category_pill(
                match cat {
                    ConnectorCategory::Development => "ext-conn-cat-dev",
                    ConnectorCategory::Cloud => "ext-conn-cat-cloud",
                    ConnectorCategory::Design => "ext-conn-cat-design",
                    ConnectorCategory::Data => "ext-conn-cat-data",
                    ConnectorCategory::Web => "ext-conn-cat-web",
                    ConnectorCategory::Productivity => "ext-conn-cat-prod",
                },
                cat.label(),
                Some(cat),
                active_category == Some(cat),
                palette,
                cx,
            )
        }));

    let type_pills = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(S_6))
        .children(ConnectorFilterKind::ALL.into_iter().map(|kind| {
            let active = active_filter == kind;
            let id = match kind {
                ConnectorFilterKind::All => "ext-conn-kind-all",
                ConnectorFilterKind::Remote => "ext-conn-kind-remote",
                ConnectorFilterKind::Local => "ext-conn-kind-local",
                ConnectorFilterKind::Installed => "ext-conn-kind-installed",
            };
            div()
                .id(id)
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(999.0))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(FS_12))
                .border_1()
                .border_color(if active {
                    palette.signal_line()
                } else {
                    palette.line()
                })
                .bg(if active {
                    palette.signal_wash()
                } else {
                    palette.card()
                })
                .text_color(if active {
                    palette.text()
                } else {
                    palette.text_muted()
                })
                .cursor_pointer()
                .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.fm.settings.extensions.connector_filter = kind;
                    cx.notify();
                }))
                .child(kind.label())
        }))
        .child(Tag::secondary().xsmall().child(if installed_count > 0 {
            format!("{} 项 · {} 已添加", filtered.len(), installed_count)
        } else {
            format!("{} 项", filtered.len())
        }));

    let filter_bar = div()
        .w_full()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(category_pills)
        .child(type_pills);

    let cols = if viewport_w >= 1120.0 {
        3
    } else if viewport_w >= 760.0 {
        2
    } else {
        1
    };

    let grid = if filtered.is_empty() {
        div()
            .w_full()
            .rounded(px(CARD_RADIUS))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .py(px(S_20))
            .px(px(S_16))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(S_12))
            .child(empty_state(
                Some(LucideIcon::Search),
                "本地精选目录没有匹配项",
                Some(
                    if can_search_registry {
                        "可点击「搜官方 Registry」在线检索社区 MCP，或重置筛选条件"
                    } else {
                        "尝试更换关键词（≥3 字符可搜索官方 MCP Registry）或重置筛选条件"
                    }
                    .into(),
                ),
                palette,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(S_8))
                    .when(can_search_registry, |el| {
                        el.child(
                            button(
                                "ext-conn-empty-search-reg",
                                "搜官方 Registry",
                                Some(LucideIcon::Globe),
                                ButtonVariant::Primary,
                                ButtonSize::Small,
                                palette,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search_mcp_registry_now(cx);
                            })),
                        )
                    })
                    .child(
                        button(
                            "ext-conn-reset-filters",
                            "重置筛选",
                            Some(LucideIcon::RefreshCw),
                            ButtonVariant::Standard,
                            ButtonSize::Small,
                            palette,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let ext = &mut this.fm.settings.extensions;
                            ext.connector_category = None;
                            ext.connector_filter = ConnectorFilterKind::All;
                            ext.connector_search.clear();
                            cx.notify();
                        })),
                    ),
            )
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = filtered
            .into_iter()
            .map(|preset| {
                let existing = find_matching_managed_mcp(preset, managed);
                let oauth = existing.and_then(|s| ext.mcp_oauth_states.get(&s.id));
                render_connector_card(preset, existing, oauth, palette, cx)
            })
            .collect();
        render_n_col_grid(cards, cols)
    };

    let show_registry =
        ext.registry_loading || !ext.registry_results.is_empty() || ext.registry_error.is_some();
    let registry_section = if show_registry {
        Some(render_registry_section(fm, &curated_ids, cols, palette, cx))
    } else {
        None
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_16))
        .child(header_row)
        .child(filter_bar)
        .child(grid)
        .when_some(registry_section, |el, sec| el.child(sec))
        .into_any_element()
}

fn render_registry_section(
    fm: &FmState,
    curated_ids: &HashSet<&str>,
    cols: usize,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext = &fm.settings.extensions;
    let managed = &ext.mcp.servers;
    let deduped: Vec<&RegistryMcpEntry> = ext
        .registry_results
        .iter()
        .filter(|entry| !curated_ids.contains(entry.id.as_str()))
        .collect();

    let header = div()
        .w_full()
        .pt(px(S_8))
        .border_t_1()
        .border_color(palette.line())
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(S_8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(S_8))
                .child(icon(LucideIcon::Globe, 14.0, palette.text_muted()))
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .child("来自官方 MCP Registry"),
                )
                .when(!ext.registry_last_query.is_empty(), |el| {
                    el.child(
                        Tag::secondary()
                            .xsmall()
                            .child(format!("「{}」", ext.registry_last_query)),
                    )
                })
                .when(ext.registry_from_cache, |el| {
                    el.child(Tag::secondary().xsmall().child("24h 缓存"))
                })
                .when(!ext.registry_loading && !deduped.is_empty(), |el| {
                    el.child(
                        Tag::secondary()
                            .xsmall()
                            .child(format!("{} 项", deduped.len())),
                    )
                }),
        )
        .child(
            div()
                .text_size(px(FS_11))
                .text_color(palette.text_subtle())
                .child("来自 registry.modelcontextprotocol.io · 社区发布"),
        );

    let body = if ext.registry_loading {
        div()
            .w_full()
            .rounded(px(CARD_RADIUS))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .py(px(S_16))
            .px(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("正在查询官方 MCP Registry…")
            .into_any_element()
    } else if deduped.is_empty() && ext.registry_error.is_none() {
        div()
            .w_full()
            .rounded(px(CARD_RADIUS))
            .bg(palette.card())
            .border_1()
            .border_color(palette.line())
            .py(px(S_16))
            .px(px(S_16))
            .text_size(px(FS_13))
            .text_color(palette.text_subtle())
            .child("官方 MCP Registry 未找到额外可运行的服务（精选目录中已有条目已自动去重）")
            .into_any_element()
    } else {
        let cards: Vec<AnyElement> = deduped
            .into_iter()
            .map(|entry| {
                let existing = find_matching_managed_for_registry(entry, managed);
                let oauth = existing.and_then(|s| ext.mcp_oauth_states.get(&s.id));
                render_registry_card(entry, existing, oauth, palette, cx)
            })
            .collect();
        render_n_col_grid(cards, cols)
    };

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .child(header)
        .when_some(ext.registry_error.clone(), |el, err| {
            el.child(Alert::error("ext-conn-reg-err", err))
        })
        .when(
            !ext.registry_results.is_empty()
                || ext.registry_loading
                || ext.registry_error.is_none(),
            |el| el.child(body),
        )
        .into_any_element()
}

fn render_search_box(
    fm: &FmState,
    palette: &FmPalette,
    window: &Window,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let ext = &fm.settings.extensions;
    let search_active = ext.connector_search_focused;
    let search_empty = ext.connector_search.value.is_empty();
    ext.connector_search.prepare_layout(13.0);
    let search_layout_paint = ext.connector_search.layout_cell();

    div()
        .id("ext-conn-search")
        .role(gpui::Role::TextInput)
        .aria_label("搜索连接器")
        .relative()
        .w(px(248.0))
        .h(px(32.0))
        .px(px(S_8))
        .rounded(px(R_8))
        .bg(palette.card())
        .border_1()
        .border_color(if search_active {
            palette.signal_line()
        } else {
            palette.line()
        })
        .flex()
        .flex_none()
        .items_center()
        .gap(px(S_6))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.fm.settings.extensions.connector_search_focused = true;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.fm.chat_reply_focused = false;
                this.fm.new_chat.focused = false;
                this.fm.overlay = None;
                this.text_menu = None;
                let byte = this
                    .fm
                    .settings
                    .extensions
                    .connector_search
                    .byte_at_point(window, f32::from(ev.position.x), f32::from(ev.position.y))
                    .unwrap_or(this.fm.settings.extensions.connector_search.value.len());
                if ev.click_count >= 3 {
                    this.fm.settings.extensions.connector_search.select_all();
                } else if ev.click_count == 2 {
                    this.fm
                        .settings
                        .extensions
                        .connector_search
                        .select_word_at_byte(byte);
                } else {
                    this.fm
                        .settings
                        .extensions
                        .connector_search
                        .set_caret_byte(byte, ev.modifiers.shift);
                }
                this.fm.settings.extensions.connector_search.dragging = true;
                cx.notify();
            }),
        )
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, ev: &gpui::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.fm.settings.extensions.connector_search_focused = true;
                this.fm.search_focused = false;
                this.fm.settings.search_focused = false;
                this.text_menu = Some((f32::from(ev.position.x), f32::from(ev.position.y)));
                cx.notify();
            }),
        )
        .child(
            canvas(
                move |bounds, _w, _cx| {
                    let l = f32::from(bounds.origin.x) + 24.0;
                    let t = f32::from(bounds.origin.y);
                    let w = (f32::from(bounds.size.width) - 48.0).max(0.0);
                    let h = f32::from(bounds.size.height);
                    let mut info = search_layout_paint.get().unwrap_or_default();
                    info.left = l;
                    info.top = t;
                    info.width = w;
                    info.height = h;
                    search_layout_paint.set(Some(info));
                },
                |_bounds, (), _w, _cx| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(icon(LucideIcon::Search, 13.0, palette.text_subtle()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(search_empty, |d| {
                    d.flex()
                        .items_center()
                        .gap(px(1.0))
                        .when(search_active, |d| {
                            d.child(blinking_caret(
                                "ext-conn-search-caret-empty",
                                14.0,
                                palette.signal(),
                            ))
                        })
                        .child(
                            div()
                                .text_size(px(FS_13))
                                .text_color(palette.text_subtle())
                                .truncate()
                                .child("搜索连接器（回车查 Registry）"),
                        )
                })
                .when(!search_empty, |d| {
                    d.child(render_field_text_content(
                        &ext.connector_search,
                        palette,
                        search_active,
                        "ext-conn-search-caret",
                        14.0,
                        13.0,
                        window,
                    ))
                }),
        )
        .when(!search_empty, |d| {
            d.child(
                div()
                    .id("ext-conn-search-clear")
                    .size(px(18.0))
                    .flex_none()
                    .rounded(px(4.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .hover(|s| s.bg(palette.wash()))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.fm.settings.extensions.connector_search.clear();
                        this.fm.settings.extensions.connector_search_focused = true;
                        cx.notify();
                    }))
                    .child(icon(LucideIcon::X, 12.0, palette.text_subtle())),
            )
        })
        .into_any_element()
}

fn render_category_pill(
    id: &'static str,
    label: &'static str,
    category: Option<ConnectorCategory>,
    active: bool,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .rounded(px(999.0))
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(FS_12))
        .font_weight(if active {
            FW_STRONG
        } else {
            gpui::FontWeight::NORMAL
        })
        .border_1()
        .border_color(if active {
            palette.signal_line()
        } else {
            palette.line()
        })
        .bg(if active {
            palette.signal_wash()
        } else {
            palette.card()
        })
        .text_color(if active {
            palette.text()
        } else {
            palette.text_muted()
        })
        .cursor_pointer()
        .hover(|s| s.bg(palette.wash()).text_color(palette.text()))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.fm.settings.extensions.connector_category = category;
            cx.notify();
        }))
        .child(label)
        .into_any_element()
}

fn render_n_col_grid(items: Vec<AnyElement>, cols: usize) -> AnyElement {
    let cols = cols.max(1);
    let mut rows = Vec::new();
    let mut iter = items.into_iter();
    loop {
        let mut row_items = Vec::with_capacity(cols);
        for _ in 0..cols {
            row_items.push(iter.next());
        }
        if row_items.iter().all(Option::is_none) {
            break;
        }
        let mut row = div().w_full().flex().items_stretch().gap(px(S_12));
        for slot in row_items {
            row = row.child(match slot {
                Some(el) => div().flex_1().min_w_0().flex().child(el),
                None => div().flex_1().min_w_0(),
            });
        }
        rows.push(row.into_any_element());
    }
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(S_12))
        .children(rows)
        .into_any_element()
}

fn render_installed_pill(
    id: SharedString,
    srv: &ManagedMcpServer,
    oauth_state: Option<&McpOAuthState>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let srv_edit = srv.clone();
    let (label, fg, bg, border) = match oauth_state {
        Some(McpOAuthState::Connected { is_open: false, .. }) => (
            "已连接",
            palette.success,
            with_alpha(palette.success, 0.14),
            with_alpha(palette.success, 0.34),
        ),
        Some(McpOAuthState::Authorizing { .. }) => (
            "登录中…",
            palette.warning,
            with_alpha(palette.warning, 0.14),
            with_alpha(palette.warning, 0.34),
        ),
        Some(McpOAuthState::NeedsReconnect { .. }) => (
            "需重连",
            palette.warning,
            with_alpha(palette.warning, 0.14),
            with_alpha(palette.warning, 0.34),
        ),
        _ => (
            "已添加",
            palette.text_muted(),
            palette.wash(),
            palette.line(),
        ),
    };
    div()
        .id(id)
        .h(px(28.0))
        .px(px(12.0))
        .flex_none()
        .rounded(px(999.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(FS_12))
        .font_weight(FW_STRONG)
        .text_color(fg)
        .cursor_pointer()
        .hover(|s| {
            s.bg(palette.wash_strong())
                .border_color(palette.signal_line())
                .text_color(palette.text())
        })
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_mcp_editor_modal(Some(srv_edit.clone()), cx);
        }))
        .child(label)
        .into_any_element()
}

fn render_action_pill_style(
    is_remote: bool,
    palette: &FmPalette,
) -> (Rgba, Rgba, Rgba, Rgba, Rgba) {
    let accent = if is_remote {
        palette.success
    } else {
        palette.warning
    };
    (
        accent,
        with_alpha(accent, 0.14),
        with_alpha(accent, 0.24),
        with_alpha(accent, 0.34),
        with_alpha(accent, 0.52),
    )
}

fn render_connector_card(
    preset: &'static McpConnectorPreset,
    existing: Option<&ManagedMcpServer>,
    oauth_state: Option<&McpOAuthState>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let action_el = if let Some(srv) = existing {
        render_installed_pill(
            SharedString::from(format!("ext-conn-act-{}", preset.id)),
            srv,
            oauth_state,
            palette,
            cx,
        )
    } else {
        let (accent, bg, bg_hover, border, border_hover) =
            render_action_pill_style(preset.auth_kind.is_remote(), palette);
        div()
            .id(SharedString::from(format!("ext-conn-act-{}", preset.id)))
            .h(px(28.0))
            .px(px(12.0))
            .flex_none()
            .rounded(px(999.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(FS_12))
            .font_weight(FW_STRONG)
            .text_color(accent)
            .cursor_pointer()
            .hover(move |s| s.bg(bg_hover).border_color(border_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_connector_install_modal(preset, cx);
            }))
            .child(preset.auth_kind.action_label())
            .into_any_element()
    };

    div()
        .id(SharedString::from(format!("ext-conn-card-{}", preset.id)))
        .w_full()
        .p(px(14.0))
        .rounded(px(CARD_RADIUS))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .hover(|s| s.border_color(palette.line_strong()))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(render_connector_brand_badge(preset, 38.0, palette))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .truncate()
                        .child(preset.title),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .line_clamp(2)
                        .child(preset.description),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .min_w_0()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(div().truncate().child(preset.publisher))
                        .when(preset.official, |el| {
                            el.child(icon(LucideIcon::SquareCheck, 11.0, palette.warning))
                        })
                        .child("·")
                        .child(div().truncate().child(preset.auth_kind.badge_label())),
                ),
        )
        .child(action_el)
        .into_any_element()
}

fn render_registry_card(
    entry: &RegistryMcpEntry,
    existing: Option<&ManagedMcpServer>,
    oauth_state: Option<&McpOAuthState>,
    palette: &FmPalette,
    cx: &mut Context<ArcPiShell>,
) -> AnyElement {
    let action_el = if let Some(srv) = existing {
        render_installed_pill(
            SharedString::from(format!("ext-reg-act-{}", entry.id)),
            srv,
            oauth_state,
            palette,
            cx,
        )
    } else {
        let entry_clone = entry.clone();
        let (accent, bg, bg_hover, border, border_hover) =
            render_action_pill_style(entry.auth_kind.is_remote(), palette);
        div()
            .id(SharedString::from(format!("ext-reg-act-{}", entry.id)))
            .h(px(28.0))
            .px(px(12.0))
            .flex_none()
            .rounded(px(999.0))
            .bg(bg)
            .border_1()
            .border_color(border)
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(FS_12))
            .font_weight(FW_STRONG)
            .text_color(accent)
            .cursor_pointer()
            .hover(move |s| s.bg(bg_hover).border_color(border_hover))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open_registry_install_modal(entry_clone.clone(), cx);
            }))
            .child(entry.auth_kind.action_label())
            .into_any_element()
    };

    div()
        .id(SharedString::from(format!("ext-reg-card-{}", entry.id)))
        .w_full()
        .p(px(14.0))
        .rounded(px(CARD_RADIUS))
        .bg(palette.card())
        .border_1()
        .border_color(palette.line())
        .hover(|s| s.border_color(palette.line_strong()))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(S_12))
        .child(render_registry_brand_badge(
            entry.auth_kind.is_remote(),
            38.0,
            palette,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(S_4))
                .child(
                    div()
                        .text_size(px(FS_14))
                        .font_weight(FW_STRONG)
                        .text_color(palette.text())
                        .truncate()
                        .child(entry.title.clone()),
                )
                .child(
                    div()
                        .text_size(px(FS_12))
                        .text_color(palette.text_muted())
                        .line_clamp(2)
                        .child(if entry.description.is_empty() {
                            entry.id.clone()
                        } else {
                            entry.description.clone()
                        }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(S_4))
                        .min_w_0()
                        .text_size(px(FS_11))
                        .text_color(palette.text_subtle())
                        .child(div().truncate().child(entry.publisher.clone()))
                        .child("·")
                        .child(div().truncate().child(format!("v{}", entry.version)))
                        .child("·")
                        .child(div().truncate().child(entry.auth_kind.badge_label())),
                ),
        )
        .child(action_el)
        .into_any_element()
}
