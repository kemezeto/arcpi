pub mod command_palette;
pub mod input;
pub mod modals;
pub mod shell;
pub mod theme;

pub use shell::{default_key_bindings, ArcPiShell};

pub const UI_MODULE_READY: bool = true;
