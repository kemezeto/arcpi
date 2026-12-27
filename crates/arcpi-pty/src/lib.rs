//! 交互式终端核心库（移植自 DEEIX-AI/Winc 的 `winc-pty` 与 `winc-emoji`，GPL-3.0-or-later）。
//! Copyright 2026 Chenyme and DEEIX AI；详见项目根目录 `NOTICE` 与 `LICENSES/GPL-3.0-or-later.txt`。
//!
//! 仅包含纯内存终端仿真、协议类型、字符宽度与按键编码，不执行子进程或网络 IO。

pub mod emoji;
pub mod input;
pub mod msys;
pub mod protocol;
pub mod term;

pub use protocol::{
    Attrs, Color, Cursor, CursorShape, Event, Frame, Line, Marks, Modes, Run, Size, Style, Theme,
    Underline,
};
pub use term::{Terminal, width};
