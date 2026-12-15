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
//! ```no_run
//! use gpui::{App, AppContext as _, Context, IntoElement, Window, div};
//! use woocraft::{Column, Table, TableDelegate, TableState, gpui::TestAppContext};
//!
//! struct EmptyDelegate;
//!
//! impl TableDelegate for EmptyDelegate {
//!   fn columns_count(&self, _cx: &App) -> usize {
//!     0
//!   }
//!   fn rows_count(&self, _cx: &App) -> usize {
//!     0
//!   }
//!   fn column(&self, _col_ix: usize, _cx: &App) -> Column {
//!     Column::new("column", "Column")
//!   }
//!   fn render_td(
//!     &mut self, _row_ix: usize, _col_ix: usize, _window: &mut Window,
//!     _cx: &mut Context<TableState<Self>>,
//!   ) -> impl IntoElement {
//!     div()
//!   }
//! }
//!
//! let app = TestAppContext::single();
//! app.update(|cx| {
//!   let table_state = cx.new(|cx| TableState::new(EmptyDelegate, cx));
//!   let _ = Table::new(&table_state).stripe(true).bordered(true);
//! });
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
    self.sunken
  }

  fn table_head_foreground(&self) -> gpui::Hsla {
    crate::foreground_for(self.sunken)
  }

  fn table_even(&self) -> gpui::Hsla {
    self.table_stripe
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

#[cfg(test)]
mod tests {
  use woocraft_colors::Contrast;

  use super::TableThemeExt;
  use crate::Theme;

  /// The table role shim forwards to the semantic surface tokens, and the
  /// header foreground is solved against the header surface (not borrowed from
  /// the page).
  #[test]
  fn table_roles_forward_to_semantic_tokens() {
    for is_dark in [false, true] {
      let theme = if is_dark {
        Theme::default().with_mode(crate::ThemeMode::Dark)
      } else {
        Theme::default()
      };

      assert_eq!(theme.table_head(), theme.sunken);
      assert_eq!(theme.table_even(), theme.table_stripe);
      assert_eq!(theme.table_hover(), theme.state.hover);
      assert_eq!(theme.table_active(), theme.state.selected);

      let head_fg = theme.table_head_foreground();
      assert_eq!(head_fg, crate::foreground_for(theme.sunken));
      let achieved = Contrast::ratio_of_tones(
        crate::tone_of_hsla(theme.sunken),
        crate::tone_of_hsla(head_fg),
      );
      assert!(
        achieved >= Contrast::BODY_TEXT - 0.05,
        "header foreground only reaches {achieved:.2}:1 against the header surface"
      );
    }
  }
}
