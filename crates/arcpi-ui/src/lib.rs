pub mod components;
pub mod fm_state;
pub mod fm_views;
pub mod icons;
pub mod input;
pub mod runtime;
pub mod shell;
pub mod theme;

pub use icons::{list_lucide_assets, load_lucide_asset, lucide, LucideIcon};
pub use runtime::{NoopRuntime, SessionRuntime};
pub use shell::{default_key_bindings, ArcPiShell};

pub const UI_MODULE_READY: bool = true;
