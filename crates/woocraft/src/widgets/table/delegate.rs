use std::ops::Range;

use gpui::{
  App, Context, Div, InteractiveElement as _, IntoElement, ParentElement as _, Rems, Stateful,
  Styled as _, Window, rems,
};

use super::{Column, ColumnSort, TableState, loading::Loading};
use crate::{ActiveTheme as _, Icon, IconLabel, IconName, PopupMenu, Size, h_flex};

/// Size of the large icon shown in the empty-table state.
const EMPTY_STATE_ICON: Rems = rems(3.);

/// A delegate trait for providing data and rendering for a table.
#[allow(unused)]
pub trait TableDelegate: Sized + 'static {
  /// Return the number of columns in the table.
  fn columns_count(&self, cx: &App) -> usize;

  /// Return the number of rows in the table.
  fn rows_count(&self, cx: &App) -> usize;

  /// Returns the table column at the given index.
  ///
  /// Column keys must stay stable across refreshes, invalidation and moves.
  fn column(&self, col_ix: usize, cx: &App) -> Column;

  /// Perform sort on the column at the given index.
  fn perform_sort(
    &mut self, col_ix: usize, sort: ColumnSort, window: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) {
  }

  /// Render the table head row.
  fn render_header(
    &mut self, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> Stateful<Div> {
    h_flex().id("header")
  }

  /// Render the header cell at the given column index, default to the column
  /// name.
  fn render_th(
    &mut self, col_ix: usize, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> IconLabel {
    IconLabel::new(("table-header-label", col_ix)).label(self.column(col_ix, cx).name.clone())
  }

  /// Render the row at the given row and column.
  ///
  /// Not include the table head row.
  fn render_tr(
    &mut self, row_ix: usize, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> Stateful<Div> {
    h_flex().id(("row", row_ix))
  }

  /// Render the context menu for the row at the given row index.
  fn context_menu(
    &mut self, row_ix: usize, menu: PopupMenu, window: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> PopupMenu {
    menu
  }

  /// Render the context menu for the cell at the given row and column indices.
  ///
  /// By default this falls back to the row context menu so existing delegates
  /// continue to work in cell selection mode.
  fn cell_context_menu(
    &mut self, row_ix: usize, col_ix: usize, menu: PopupMenu, window: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> PopupMenu {
    let _ = col_ix;
    self.context_menu(row_ix, menu, window, cx)
  }

  /// Render cell at the given row and column.
  fn render_td(
    &mut self, row_ix: usize, col_ix: usize, window: &mut Window,
    cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement;

  /// Move the column at the given `col_ix` to insert before the column at the
  /// given `to_ix`. Both indices refer to the order before the move: after
  /// removing the source, subtract one from `to_ix` when `col_ix < to_ix`.
  /// The delegate owns the order; the table reads it back by column key.
  /// Fixed columns display first, preserving the delegate order within each
  /// strip. Dragging can reorder columns only within the same strip.
  fn move_column(
    &mut self, col_ix: usize, to_ix: usize, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) {
  }

  /// Return a Element to show when table is empty.
  fn render_empty(
    &mut self, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    h_flex()
      .size_full()
      .justify_center()
      .text_color(
        cx.theme()
          .muted_foreground
          .opacity(crate::opacity::DISABLED),
      )
      .child(Icon::new(IconName::Table).size(EMPTY_STATE_ICON))
      .into_any_element()
  }

  /// Return true to show the loading view.
  fn loading(&self, cx: &App) -> bool {
    false
  }

  /// Return a Element to show when table is loading, default is built-in
  /// Skeleton loading view.
  ///
  /// The size is the size of the Table.
  fn render_loading(
    &mut self, size: Size, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    Loading::new().size(size)
  }

  /// Return true to enable load more data when scrolling to the bottom.
  ///
  /// Default: false
  fn has_more(&self, cx: &App) -> bool {
    false
  }

  /// Returns a threshold value (n rows), of course, when scrolling to the
  /// bottom, the remaining number of rows triggers `load_more`.
  /// This should smaller than the total number of first load rows.
  ///
  /// Default: 20 rows
  fn load_more_threshold(&self) -> usize {
    20
  }

  /// Load more data when the table is scrolled to the bottom.
  ///
  /// This will performed in a background task.
  ///
  /// This is always called when the table is near the bottom,
  /// so you must check if there is more data to load or lock the loading state.
  fn load_more(&mut self, window: &mut Window, cx: &mut Context<TableState<Self>>) {}

  /// Render the last empty column, default to empty.
  fn render_last_empty_col(
    &mut self, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) -> impl IntoElement {
    h_flex().w(cx.theme().spacing.sm).h_full().flex_shrink_0()
  }

  /// Called when the visible range of data rows changes. Stripe padding and
  /// the bottom gap are excluded; the range may be empty.
  ///
  /// NOTE: Make sure this method is fast, because it will be called frequently.
  ///
  /// This can used to handle some data update, to only update the visible rows.
  /// Please ensure that the data is updated in the background task.
  fn visible_rows_changed(
    &mut self, visible_range: Range<usize>, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) {
  }

  /// Called when the visible range in the scrolling strip changes.
  /// Positions are relative to the delegate order excluding fixed columns.
  ///
  /// NOTE: Make sure this method is fast, because it will be called frequently.
  ///
  /// This can used to handle some data update, to only update the visible rows.
  /// Please ensure that the data is updated in the background task.
  fn visible_columns_changed(
    &mut self, visible_range: Range<usize>, window: &mut Window, cx: &mut Context<TableState<Self>>,
  ) {
  }

  /// Get the text representation of a cell for export purposes (e.g., CSV
  /// export).
  ///
  /// Returns an empty string by default. Implement this method to support
  /// export. The text should be formatted as it should appear in the exported
  /// data.
  fn cell_text(&self, row_ix: usize, col_ix: usize, cx: &App) -> String {
    String::new()
  }
}
