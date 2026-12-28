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

  /// Reveal a delegate column. Fixed columns never move the scrolling strip.
  pub fn scroll_to_col(&mut self, col_ix: usize, cx: &mut Context<Self>) {
    let Ok(position) = self.column_order().scrolled.binary_search(&col_ix) else {
      return;
    };

    self
      .horizontal_scroll_handle
      .scroll_to_item(position, ScrollStrategy::Top);
    cx.notify();
  }

  /// Returns the selected row index.
  pub fn selected_row(&self) -> Option<usize> {
    match self.selection {
      Some(SelectionTarget::Row(row)) => Some(row),
      _ => None,
    }
  }

  /// Reveal an eligible row and emit [`TableEvent::SelectRow`] on change.
  pub fn set_selected_row(&mut self, row_ix: usize, cx: &mut Context<Self>) {
    self.select(SelectionTarget::Row(row_ix), true, cx);
  }

  /// Returns the row that has been right clicked.
  pub fn right_clicked_row(&self) -> Option<usize> {
    self.right_clicked_row
  }

  /// Returns the selected column index.
  pub fn selected_col(&self) -> Option<usize> {
    match self.selection {
      Some(SelectionTarget::Col(col)) => Some(col),
      _ => None,
    }
  }

  /// Reveal an eligible column and emit [`TableEvent::SelectColumn`] on change.
  pub fn set_selected_col(&mut self, col_ix: usize, cx: &mut Context<Self>) {
    self.select(SelectionTarget::Col(col_ix), true, cx);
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
    match self.selection {
      Some(SelectionTarget::Cell(row, col)) => Some((row, col)),
      _ => None,
    }
  }

  /// Reveal an eligible cell and emit [`TableEvent::SelectCell`] on change.
  /// Requires cell selection to be enabled and a selectable column.
  ///
  /// # Example
  ///
  /// ```no_run
  /// use gpui::{App, AppContext as _, Context, IntoElement, Window, div};
  /// use woocraft::{Column, TableDelegate, TableState, gpui::TestAppContext};
  ///
  /// struct DemoDelegate;
  ///
  /// impl TableDelegate for DemoDelegate {
  ///   fn columns_count(&self, _cx: &App) -> usize {
  ///     4
  ///   }
  ///   fn rows_count(&self, _cx: &App) -> usize {
  ///     6
  ///   }
  ///   fn column(&self, col_ix: usize, _cx: &App) -> Column {
  ///     Column::new(col_ix.to_string(), "Column")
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
  ///   let table_state = cx.new(|cx| TableState::new(DemoDelegate, cx).cell_selectable(true));
  ///   // Select the cell at row 5, column 3.
  ///   table_state.update(cx, |state, cx| {
  ///     state.set_selected_cell(5, 3, cx);
  ///   });
  /// });
  /// ```
  pub fn set_selected_cell(&mut self, row_ix: usize, col_ix: usize, cx: &mut Context<Self>) {
    self.select(SelectionTarget::Cell(row_ix, col_ix), true, cx);
  }

  pub(super) fn is_active_selection(&self, target: SelectionTarget) -> bool {
    self.selection == Some(target)
  }

  pub(super) fn selectable_column(&self, col: usize) -> bool {
    self
      .col_groups
      .get(col)
      .is_some_and(|group| group.column.selectable)
  }

  fn can_select(&self, target: SelectionTarget, cx: &App) -> bool {
    let valid_col = |col| col < self.delegate.columns_count(cx) && self.selectable_column(col);
    match target {
      SelectionTarget::Row(row) => self.row_selectable && row < self.delegate.rows_count(cx),
      SelectionTarget::Col(col) => self.col_selectable && valid_col(col),
      SelectionTarget::Cell(row, col) => {
        self.cell_selectable && row < self.delegate.rows_count(cx) && valid_col(col)
      }
    }
  }

  /// Return whether this target was accepted, including reselection. Pointer
  /// handlers use the result to gate double-click and cell context-menu events.
  pub(super) fn select(
    &mut self, target: SelectionTarget, clear_context: bool, cx: &mut Context<Self>,
  ) -> bool {
    if !self.can_select(target, cx) {
      return false;
    }
    if matches!(target, SelectionTarget::Row(_)) {
      cx.stop_propagation();
    }
    if clear_context {
      self.clear_right_click_target(cx, true);
    }
    if self.is_active_selection(target) {
      if clear_context {
        cx.notify();
      }
      return true;
    }
    let previous_row = self.selected_row();
    self.selection = Some(target);
    let event = match target {
      SelectionTarget::Row(row) => {
        let strategy = if previous_row.is_none_or(|previous| row > previous) {
          ScrollStrategy::Bottom
        } else {
          ScrollStrategy::Top
        };
        self.vertical_scroll_handle.scroll_to_item(row, strategy);
        TableEvent::SelectRow(row)
      }
      SelectionTarget::Col(col) => {
        self.scroll_to_col(col, cx);
        TableEvent::SelectColumn(col)
      }
      SelectionTarget::Cell(row, col) => {
        self
          .vertical_scroll_handle
          .scroll_to_item(row, ScrollStrategy::Center);
        self.scroll_to_col(col, cx);
        TableEvent::SelectCell(row, col)
      }
    };
    cx.emit(event);
    cx.notify();
    true
  }

  /// Retain a target across column moves only if the same key still exists.
  pub(super) fn remap_columns(&mut self, old: &[ColGroup]) {
    let remap = |ix: usize| {
      let group = old.get(ix)?;
      self
        .col_groups
        .iter()
        .position(|new| new.column.key == group.column.key)
    };
    self.selection = match self.selection {
      Some(SelectionTarget::Col(col)) => remap(col).map(SelectionTarget::Col),
      Some(SelectionTarget::Cell(row, col)) => {
        remap(col).map(|col| SelectionTarget::Cell(row, col))
      }
      other => other,
    };
    self.right_clicked_cell = self
      .right_clicked_cell
      .and_then(|(row, col)| remap(col).map(|col| (row, col)));
  }

  pub(super) fn validate_selection(&mut self, cx: &App) {
    if let Some(row) = self.selected_row() {
      self.selection = self
        .delegate
        .rows_count(cx)
        .checked_sub(1)
        .map(|last| SelectionTarget::Row(row.min(last)));
    }
    self.selection = self.selection.filter(|&target| self.can_select(target, cx));
    self.right_clicked_row = self
      .right_clicked_row
      .filter(|&row| row < self.delegate.rows_count(cx));
    self.right_clicked_cell = self
      .right_clicked_cell
      .filter(|&(row, col)| self.can_select(SelectionTarget::Cell(row, col), cx));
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
    self.selection = None;
    self.clear_right_click_target(cx, false);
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
