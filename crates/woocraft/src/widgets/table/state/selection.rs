//! Row, column and cell selection state and navigation.
use super::*;

impl<D> TableState<D>
where
  D: TableDelegate,
{
  /// Scroll to the row at the given index.
  pub fn scroll_to_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
    self
      .vertical_scroll_handle
      .scroll_to_item(row_ix, ScrollStrategy::Top);
    cx.notify();
  }

  /// Scroll to the column at the given index.
  pub fn scroll_to_col(&mut self, col_ix: usize, cx: &mut Context<Self>) {
    let col_ix = col_ix.saturating_sub(self.fixed_left_cols_count());

    self
      .horizontal_scroll_handle
      .scroll_to_item(col_ix, ScrollStrategy::Top);
    cx.notify();
  }

  /// Returns the selected row index.
  pub fn selected_row(&self) -> Option<usize> {
    if self.selection_mode.is_row() {
      self.selected_row
    } else {
      None
    }
  }

  /// Sets the selected row to the given index.
  pub fn set_selected_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
    self.select_row(row_ix, true, cx);
  }

  pub(super) fn select_row(
    &mut self, row_ix: usize, clear_right_click_target: bool, cx: &mut Context<Self>,
  ) {
    cx.stop_propagation();

    // Already selected: skip the redundant emit/notify/scroll, but still
    // dismiss a pending right-click target when requested.
    if self.is_active_selection(SelectionTarget::Row(row_ix)) {
      if clear_right_click_target {
        self.clear_right_click_target(cx, true);
        cx.notify();
      }
      return;
    }

    let is_down = match self.selected_row {
      Some(selected_row) => row_ix > selected_row,
      None => true,
    };

    self.selection_mode = SelectionMode::Row;
    self.selected_col = None;
    self.selected_cell = None;

    if clear_right_click_target {
      self.clear_right_click_target(cx, true);
    }

    self.selected_row = Some(row_ix);
    if let Some(row_ix) = self.selected_row {
      self.vertical_scroll_handle.scroll_to_item(
        row_ix,
        if is_down {
          ScrollStrategy::Bottom
        } else {
          ScrollStrategy::Top
        },
      );
    }
    cx.emit(TableEvent::SelectRow(row_ix));
    cx.notify();
  }

  /// Returns the row that has been right clicked.
  pub fn right_clicked_row(&self) -> Option<usize> {
    self.right_clicked_row
  }

  /// Returns the selected column index.
  pub fn selected_col(&self) -> Option<usize> {
    if self.selection_mode.is_column() {
      self.selected_col
    } else {
      None
    }
  }

  /// Sets the selected col to the given index.
  pub fn set_selected_col(&mut self, col_ix: usize, cx: &mut Context<Self>) {
    self.select_col(col_ix, true, cx);
  }

  fn select_col(&mut self, col_ix: usize, clear_right_click_target: bool, cx: &mut Context<Self>) {
    // Already selected: skip the redundant emit/notify/scroll, but still
    // dismiss a pending right-click target when requested.
    if self.is_active_selection(SelectionTarget::Col(col_ix)) {
      if clear_right_click_target {
        self.clear_right_click_target(cx, true);
        cx.notify();
      }
      return;
    }

    self.selection_mode = SelectionMode::Column;
    self.selected_row = None;
    self.selected_cell = None;

    if clear_right_click_target {
      self.clear_right_click_target(cx, true);
    }

    self.selected_col = Some(col_ix);
    if let Some(col_ix) = self.selected_col {
      self.scroll_to_col(col_ix, cx);
    }
    cx.emit(TableEvent::SelectColumn(col_ix));
    cx.notify();
  }

  /// Returns the selected cell as `(row_ix, col_ix)`.
  ///
  /// Returns `None` if no cell is selected or if the table is in row/column
  /// selection mode.
  ///
  /// # Example
  ///
  /// ```no_run
  /// use gpui::{App, AppContext as _, Context, IntoElement, Window, div};
  /// use woocraft::{Column, TableDelegate, TableState, gpui::TestAppContext};
  ///
  /// struct EmptyDelegate;
  ///
  /// impl TableDelegate for EmptyDelegate {
  ///   fn columns_count(&self, _cx: &App) -> usize {
  ///     0
  ///   }
  ///   fn rows_count(&self, _cx: &App) -> usize {
  ///     0
  ///   }
  ///   fn column(&self, _col_ix: usize, _cx: &App) -> Column {
  ///     Column::new("column", "Column")
  ///   }
  ///   fn render_td(
  ///     &mut self, _row_ix: usize, _col_ix: usize, _window: &mut Window,
  ///     _cx: &mut Context<TableState<Self>>,
  ///   ) -> impl IntoElement {
  ///     div()
  ///   }
  /// }
  ///
  /// let app = TestAppContext::single();
  /// app.update(|cx| {
  ///   let table_state = cx.new(|cx| TableState::new(EmptyDelegate, cx));
  ///   if let Some((row_ix, col_ix)) = table_state.read(cx).selected_cell() {
  ///     println!("Selected cell: ({}, {})", row_ix, col_ix);
  ///   }
  /// });
  /// ```
  pub fn selected_cell(&self) -> Option<(usize, usize)> {
    if self.selection_mode.is_cell() {
      self.selected_cell
    } else {
      None
    }
  }

  /// Sets the selected cell to the given row and column indices.
  ///
  /// Switches the table to cell selection mode, scrolls the cell into view
  /// (centered vertically) and emits a [`TableEvent::SelectCell`] event.
  ///
  /// # Example
  ///
  /// ```no_run
  /// use gpui::{App, AppContext as _, Context, IntoElement, Window, div};
  /// use woocraft::{Column, TableDelegate, TableState, gpui::TestAppContext};
  ///
  /// struct EmptyDelegate;
  ///
  /// impl TableDelegate for EmptyDelegate {
  ///   fn columns_count(&self, _cx: &App) -> usize {
  ///     0
  ///   }
  ///   fn rows_count(&self, _cx: &App) -> usize {
  ///     0
  ///   }
  ///   fn column(&self, _col_ix: usize, _cx: &App) -> Column {
  ///     Column::new("column", "Column")
  ///   }
  ///   fn render_td(
  ///     &mut self, _row_ix: usize, _col_ix: usize, _window: &mut Window,
  ///     _cx: &mut Context<TableState<Self>>,
  ///   ) -> impl IntoElement {
  ///     div()
  ///   }
  /// }
  ///
  /// let app = TestAppContext::single();
  /// app.update(|cx| {
  ///   let table_state = cx.new(|cx| TableState::new(EmptyDelegate, cx));
  ///   // Select the cell at row 5, column 3.
  ///   table_state.update(cx, |state, cx| {
  ///     state.set_selected_cell(5, 3, cx);
  ///   });
  /// });
  /// ```
  pub fn set_selected_cell(&mut self, row_ix: usize, col_ix: usize, cx: &mut Context<Self>) {
    self.select_cell(row_ix, col_ix, true, cx);
  }

  pub(super) fn select_cell(
    &mut self, row_ix: usize, col_ix: usize, clear_right_click_target: bool, cx: &mut Context<Self>,
  ) {
    // Already selected: skip the redundant emit/notify/scroll, but still
    // dismiss a pending right-click target when requested.
    if self.is_active_selection(SelectionTarget::Cell(row_ix, col_ix)) {
      if clear_right_click_target {
        self.clear_right_click_target(cx, true);
        cx.notify();
      }
      return;
    }

    self.selection_mode = SelectionMode::Cell;
    self.selected_row = None;
    self.selected_col = None;

    if clear_right_click_target {
      self.clear_right_click_target(cx, true);
    }

    self.selected_cell = Some((row_ix, col_ix));

    // Scroll to the cell
    self
      .vertical_scroll_handle
      .scroll_to_item(row_ix, ScrollStrategy::Center);
    self.scroll_to_col(col_ix, cx);

    cx.emit(TableEvent::SelectCell(row_ix, col_ix));
    cx.notify();
  }

  /// Whether `target` is the current selection highlight: the stored selection
  /// matches the target index and the active selection mode selects that kind
  /// of target.
  pub(super) fn is_active_selection(&self, target: SelectionTarget) -> bool {
    match target {
      SelectionTarget::Row(row_ix) => {
        self.selection_mode.is_row() && self.selected_row == Some(row_ix)
      }
      SelectionTarget::Col(col_ix) => {
        self.selection_mode.is_column() && self.selected_col == Some(col_ix)
      }
      SelectionTarget::Cell(row_ix, col_ix) => {
        self.selection_mode.is_cell() && self.selected_cell == Some((row_ix, col_ix))
      }
    }
  }

  pub(super) fn clear_right_click_target(&mut self, cx: &mut Context<Self>, emit_event: bool) {
    let had_right_click_target = self.right_clicked_row.is_some()
      || self.right_clicked_cell.is_some()
      || self.right_clicked_blank;

    self.right_clicked_row = None;
    self.right_clicked_cell = None;
    self.right_clicked_blank = false;

    if emit_event && had_right_click_target {
      cx.emit(TableEvent::RightClickedRow(None));
    }
  }

  /// Clear the selection of the table.
  pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
    self.selection_mode = SelectionMode::Row;
    self.selected_row = None;
    self.selected_col = None;
    self.selected_cell = None;
    self.right_clicked_row = None;
    self.right_clicked_cell = None;
    self.right_clicked_blank = false;
    cx.emit(TableEvent::ClearSelection);
    cx.notify();
  }

  /// Returns the visible range of the rows and columns.
  ///
  /// See [`TableVisibleRange`].
  pub fn visible_range(&self) -> &TableVisibleRange {
    &self.visible_range
  }
}
