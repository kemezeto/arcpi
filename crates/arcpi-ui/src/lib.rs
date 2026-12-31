pub use arcpi_kit::{
    components, file_icons, glide_fill, icons, input, motion, outline_rail, reorder, theme,
};

pub mod active_chat_page;
pub mod active_chat_popovers;
pub mod agent_install_ui;
pub mod approval_card;
pub mod background_dock;
pub mod chat_attachments;
pub mod chat_export;
pub mod chat_text;
pub mod chat_window;
pub mod code_architecture;
pub mod composer_extras;
pub(crate) mod composer_tray;
pub mod decision_card;
pub(crate) mod extensions_connectors;
pub(crate) mod extensions_page;
pub mod extensions_state;
pub mod file_changes_view;
pub(crate) mod floating_ball;
mod floating_ball_menu;
pub mod fm_files;
pub mod fm_mock;
pub mod fm_state;
pub mod fm_views;
mod git_diff_preview;
pub mod git_panel_ext;
pub mod git_panel_tree;
pub mod host_registry;
pub mod idle_compact;
pub mod live_session;
pub mod markdown_view;
pub mod math_view;
pub mod new_chat_page;
pub mod new_chat_popovers;
pub mod onboarding_ui;
pub mod pinned_favorites;
pub mod plan_progress;
pub mod prompt_queue;
mod quick_preview_editor;
pub mod remote_ui;
pub mod right_panel;
pub mod runtime;
pub mod session_find;
pub mod settings_agents_ui;
pub mod settings_extras;
pub(crate) mod settings_general;
pub(crate) mod settings_host_scope;
pub(crate) mod settings_notifications;
pub mod settings_page;
pub mod settings_remote_ui;
pub mod settings_storage_ui;
pub mod settings_terminal;
pub mod settings_theme;
pub mod settings_wsl_ui;
pub mod shell;
pub mod sidebar_model;
pub mod slash_commands;
pub mod terminal_text;
pub mod text_selection;
mod text_view_markdown;
pub mod trace_util;
pub mod trace_view;
pub mod ui_store;
pub mod usage_dashboard;
mod usage_table;
pub mod workspace_architecture;
pub mod workspace_places;
pub mod wsl_browser_ui;

pub use icons::{
    agent_icon_path, list_agent_assets, list_brand_assets, list_lucide_assets, list_os_assets,
    load_agent_asset, load_brand_asset, load_lucide_asset, load_os_asset, lucide,
    ConnectorBrandIcon, LucideIcon, OsBrandIcon,
};
pub use runtime::{
    NoopRuntime, PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification,
};
pub use shell::{default_key_bindings, ArcPiShell};

pub const UI_MODULE_READY: bool = true;
