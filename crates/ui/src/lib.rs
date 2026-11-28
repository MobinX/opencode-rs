//! Port of `packages/ui/src/**` and `packages/theme/**` — native Rust widgets.

pub mod buffer;
pub mod external;
pub mod highlight;
pub mod keymap;
pub mod style;
pub mod theme;
pub mod terminal;
pub mod widget;
pub mod widgets;

pub use buffer::{Buffer, Rect};
pub use style::{Color, Style};
pub use theme::Theme;
