//! Constructors, configuration builders and value accessors for [`TableState`].
use super::*;

impl<D> TableState<D>
where
  D: TableDelegate,
{
  /// Create a new TableState with the given delegate.
  pub fn new(delegate: D, cx: &mut Context<Self>) -> Self {
    let mut this = Self {
      focus_handle: cx.focus_handle().tab_stop(true),
      options: TableOptions::default(),
      delegate,
      col_groups: Vec::new(),
      horizontal_scroll_handle: VirtualListScrollHandle::new(),
      vertical_scroll_handle: UniformListScrollHandle::new(),
      selection_mode: SelectionMode::Row,
      selected_row: None,
      right_clicked_row: None,
      right_clicked_cell: None,
      right_clicked_blank: false,
      blank_context_menu_builder: None,
      selected_col: None,
      selected_cell: None,
      resizing_col: None,
      pending_auto_detect_col_width: false,
      manual_col_widths: HashMap::new(),
      bounds: Bounds::default(),
      fixed_head_cols_bounds: Bounds::default(),
      visible_range: TableVisibleRange::default(),
      col_sizes: None,
      last_rows_count: 0,
      loading_more: false,
      loop_selection: true,
      col_selectable: true,
      row_selectable: true,
      cell_selectable: false,
      sortable: true,
      col_movable: true,
      col_resizable: true,
      col_fixed: true,
      _load_more_task: Task::ready(()),
    };

    this.prepare_col_groups(cx);
    this
  }

  /// Returns a reference to the delegate.
  pub fn delegate(&self) -> &D {
    &self.delegate
  }

  /// Returns a mutable reference to the delegate.
  pub fn delegate_mut(&mut self) -> &mut D {
    &mut self.delegate
  }

  /// Set to loop selection, default to true.
  pub fn loop_selection(mut self, loop_selection: bool) -> Self {
    self.loop_selection = loop_selection;
    self
  }

  /// Set to enable/disable column movable, default to true.
  pub fn col_movable(mut self, col_movable: bool) -> Self {
    self.col_movable = col_movable;
    self
  }

  /// Set to enable/disable column resizable, default to true.
  pub fn col_resizable(mut self, col_resizable: bool) -> Self {
    self.col_resizable = col_resizable;
    self
  }

  /// Set to enable/disable column sortable, default true
  pub fn sortable(mut self, sortable: bool) -> Self {
    self.sortable = sortable;
    self
  }

  /// Set to enable/disable row selectable, default true
  pub fn row_selectable(mut self, row_selectable: bool) -> Self {
    self.row_selectable = row_selectable;
    self
  }

  /// Set to enable/disable column selectable, default true
  pub fn col_selectable(mut self, col_selectable: bool) -> Self {
    self.col_selectable = col_selectable;
    self
  }

  /// Set to enable/disable cell selection, default is false.
  ///
  /// When enabled, individual cells become selectable by clicking, a row
  /// selector column appears on the left, keyboard navigation operates at the
  /// cell level, and cell-specific events (`SelectCell`, `DoubleClickedCell`,
  /// `RightClickedCell`) are emitted.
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
  ///   let _table_state = cx.new(|cx| {
  ///     TableState::new(EmptyDelegate, cx)
  ///       .cell_selectable(true)
  ///       .row_selectable(true)
  ///   });
  /// });
  /// ```
  pub fn cell_selectable(mut self, cell_selectable: bool) -> Self {
    self.cell_selectable = cell_selectable;
    self
  }

  /// When we update columns or rows, we need to refresh the table.
  pub fn refresh(&mut self, cx: &mut Context<Self>) {
    self.prepare_col_groups(cx);
  }

  /// Notify the table that delegate data has changed.
  ///
  /// Unlike [`refresh`](Self::refresh), this preserves the current selection,
  /// scroll position and right-click state, and only rebuilds column groups
  /// when the column count changed. Use it after modifying delegate data (rows
  /// added/removed/reordered) to keep open context menus and other ephemeral UI
  /// state intact.
  pub fn invalidate_data(&mut self, cx: &mut Context<Self>) {
    let old_col_count = self.col_groups.len();
    let new_col_count = self.delegate.columns_count(cx);
    if old_col_count != new_col_count {
      self.prepare_col_groups(cx);
    }

    let rows_count = self.delegate.rows_count(cx);
    // Clamp selection to valid range.
    if let Some(row) = self.selected_row
      && row >= rows_count
    {
      self.selected_row = if rows_count > 0 {
        Some(rows_count - 1)
      } else {
        None
      };
    }
    if let Some((row, col)) = self.selected_cell
      && (row >= rows_count || col >= new_col_count)
    {
      self.selected_cell = None;
    }
    if let Some((row, col)) = self.right_clicked_cell
      && (row >= rows_count || col >= new_col_count)
    {
      self.right_clicked_cell = None;
    }
    if let Some(row) = self.right_clicked_row
      && row >= rows_count
    {
      self.right_clicked_row = None;
    }
    cx.notify();
  }

  /// Dump table data.
  ///
  /// Returns `(headers, rows)`, each row a vector of cell values.
  pub fn dump(&self, cx: &App) -> (Vec<String>, Vec<Vec<String>>) {
    let columns_count = self.delegate.columns_count(cx);
    let mut headers = Vec::with_capacity(columns_count);
    for col_ix in 0..columns_count {
      let column = self.delegate.column(col_ix, cx);
      headers.push(column.name.to_string());
    }

    let rows_count = self.delegate.rows_count(cx);
    let mut rows = Vec::with_capacity(rows_count);
    for row_ix in 0..rows_count {
      let mut row = Vec::with_capacity(columns_count);
      for col_ix in 0..columns_count {
        row.push(self.delegate.cell_text(row_ix, col_ix, cx));
      }
      rows.push(row);
    }

    (headers, rows)
  }
}
