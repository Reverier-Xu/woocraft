#[macro_use]
mod macros;

mod animation;
mod blink_cursor;
mod caret;
mod element_ext;
mod emoji;
mod fonts;
mod icon;
mod index_path;
mod interaction;
mod layout;
mod motion;
mod selection;
mod style;
mod theme;
mod time;
mod tree;

pub use animation::*;
pub(crate) use blink_cursor::*;
pub use caret::*;
pub use element_ext::*;
pub use emoji::*;
pub use fonts::*;
use gpui::App;
pub use icon::*;
pub use index_path::*;
pub use interaction::*;
pub use layout::*;
pub use motion::*;
pub mod plot;
pub use selection::*;
pub use style::*;
pub use theme::*;
pub use time::*;
pub use tree::*;

/// Initializes the base layer: theme, system appearance sync, and the
/// operating system's reduced-motion preference.
///
/// This explicit definition shadows the `init` re-exported from [`theme`]
/// so that every base subsystem initializes in one call from
/// [`crate::init`].
pub fn init(cx: &mut App) {
  theme::init(cx);
  motion::init(cx);
}
