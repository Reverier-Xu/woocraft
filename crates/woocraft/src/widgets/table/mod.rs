//! Data table with virtual scrolling, column customization, and cell
//! selection.
//!
//! Rows are only rendered when visible, so performance does not depend on the
//! data size. The module supports row, column and cell selection, keyboard
//! navigation, context menus, and dynamic column configuration.
//!
//! # Architecture
//! - [`Table`]: the rendering element (thin wrapper around `TableState`)
//! - [`TableState`]: table state and keyboard handling
//! - [`TableDelegate`]: trait for column definitions and cell rendering
//! - [`Column`]: column metadata (width, sortability, custom renderers)
//!
//! # Example
//! ```rust,ignore
//! use woocraft::{Table, TableState, TableDelegate};
//!
//! let table_state = cx.new(|cx| {
//!   let delegate = MyTableDelegate { rows: vec![...] };
//!   TableState::new(delegate, cx)
//! });
//!
//! Table::new(&table_state)
//!   .stripe(true)
//!   .bordered(true)
//! ```
//!
//! # Performance Notes
//! - Row rendering is virtualised, so memory stays O(1) in the row count
//! - Column rendering is memoized; changing one column does not re-render the
//!   others
//! - For very large tables (100k+ rows), keep `TableDelegate::rows_count()`
//!   O(1)
//! - Custom cell renderers should avoid blocking operations

use gpui::{Edges, Pixels};
use woocraft_colors::Contrast;

use crate::Size;

mod column;
mod delegate;
mod loading;
mod state;
#[allow(clippy::module_inception)]
mod table;

pub use column::*;
pub use delegate::*;
pub use state::*;
pub use table::*;

/// Configuration options for table styling and behavior.
///
/// Used internally by [`Table`] to pass configuration to [`TableState`].
pub(crate) struct TableOptions {
  /// Visibility of scrollbars (top, bottom, left, right edges).
  pub(crate) scrollbar_visible: Edges<bool>,
  /// Whether to use alternating row colors (striping) for improved readability.
  pub(crate) stripe: bool,
  /// Whether to render grid borders between cells.
  pub(crate) bordered: bool,
  /// Cell content size (affects padding, text size, and gaps).
  pub(crate) size: Size,
  /// Optional bottom gap (in pixels) to allow scrolling past the last element.
  pub(crate) bottom_gap: Option<Pixels>,
  /// Whether to auto-detect column widths from header and sample rows.
  pub(crate) auto_detect_col_width: bool,
}

impl Default for TableOptions {
  fn default() -> Self {
    Self {
      scrollbar_visible: Edges::all(true),
      stripe: false,
      bordered: true,
      size: Size::default(),
      bottom_gap: None,
      auto_detect_col_width: false,
    }
  }
}

pub trait TableThemeExt {
  fn table_bg(&self) -> gpui::Hsla;
  fn table_head(&self) -> gpui::Hsla;
  fn table_head_foreground(&self) -> gpui::Hsla;
  fn table_even(&self) -> gpui::Hsla;
  fn table_hover(&self) -> gpui::Hsla;
  fn table_active(&self) -> gpui::Hsla;
}

impl TableThemeExt for crate::Theme {
  fn table_bg(&self) -> gpui::Hsla {
    self.background
  }

  fn table_head(&self) -> gpui::Hsla {
    self.title_bar
  }

  fn table_head_foreground(&self) -> gpui::Hsla {
    self.foreground
  }

  fn table_even(&self) -> gpui::Hsla {
    // A solved wash, like the hover/active steps below it.
    crate::wash(self.background, Contrast::HINT)
  }

  /// The shared hover state, so a table row matches a flat button, a list row
  /// and a menu item.
  fn table_hover(&self) -> gpui::Hsla {
    self.state.hover
  }

  /// The shared selection wash: one step heavier than hover, with the accent
  /// reserved for the foreground.
  fn table_active(&self) -> gpui::Hsla {
    self.state.selected
  }
}
