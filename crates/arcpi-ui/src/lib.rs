pub mod active_chat_page;
pub mod active_chat_popovers;
pub mod components;
pub mod file_changes_view;
pub mod file_icons;
pub mod fm_files;
pub mod fm_mock;
pub mod fm_state;
pub mod fm_views;
pub mod glide_fill;
pub mod icons;
pub mod idle_compact;
pub mod input;
pub mod live_session;
pub mod markdown_view;
pub mod motion;
pub mod new_chat_page;
pub mod new_chat_popovers;
pub mod plan_progress;
pub mod prompt_queue;
pub mod right_panel;
pub mod runtime;
pub mod settings_page;
pub mod shell;
pub mod terminal_text;
pub mod theme;
pub mod trace_util;
pub mod trace_view;
pub mod ui_store;

pub use icons::{
    agent_icon_path, list_agent_assets, list_lucide_assets, load_agent_asset, load_lucide_asset,
    lucide, LucideIcon,
};
pub use runtime::{
    NoopRuntime, PlatformEvent, PlatformSettings, SessionRuntime, SystemNotification,
};
pub use shell::{default_key_bindings, ArcPiShell};

pub const UI_MODULE_READY: bool = true;
