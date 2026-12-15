//! Keyboard selection actions bound to the table key context.
use super::*;

impl<D> TableState<D>
where
  D: TableDelegate,
{
  fn has_selection(&self) -> bool {
    self.selected_row.is_some() || self.selected_col.is_some() || self.selected_cell.is_some()
  }

  pub(crate) fn action_cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
    if self.has_selection() {
      self.clear_selection(cx);
      return;
    }
    cx.propagate();
  }

  pub(crate) fn action_select_prev(
    &mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let rows_count = self.delegate.rows_count(cx);
    if rows_count < 1 {
      return;
    }

    // Cell selection mode: move up within the same column
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let new_row = if row_ix > 0 {
          row_ix.saturating_sub(1)
        } else if self.loop_selection {
          rows_count.saturating_sub(1)
        } else {
          row_ix
        };
        self.set_selected_cell(new_row, col_ix, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Row selection mode
    let mut selected_row = self.selected_row.unwrap_or(0);
    if selected_row > 0 {
      selected_row = selected_row.saturating_sub(1);
    } else if self.loop_selection {
      selected_row = rows_count.saturating_sub(1);
    }

    self.set_selected_row(selected_row, cx);
  }

  pub(crate) fn action_select_next(
    &mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let rows_count = self.delegate.rows_count(cx);
    if rows_count < 1 {
      return;
    }

    // Cell selection mode: move down within the same column
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let new_row = if row_ix < rows_count.saturating_sub(1) {
          row_ix + 1
        } else if self.loop_selection {
          0
        } else {
          row_ix
        };
        self.set_selected_cell(new_row, col_ix, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Row selection mode
    let selected_row = match self.selected_row {
      Some(selected_row) if selected_row < rows_count.saturating_sub(1) => selected_row + 1,
      Some(selected_row) => {
        if self.loop_selection {
          0
        } else {
          selected_row
        }
      }
      _ => 0,
    };

    self.set_selected_row(selected_row, cx);
  }

  pub(crate) fn action_select_first_column(
    &mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>,
  ) {
    // Cell selection mode: move to first cell in current row
    if self.selection_mode.is_cell() {
      if let Some((row_ix, _)) = self.selected_cell {
        self.set_selected_cell(row_ix, 0, cx);
      } else {
        // No cell selected, select first cell of first row
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Column selection mode
    self.set_selected_col(0, cx);
  }

  pub(crate) fn action_select_last_column(
    &mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let columns_count = self.delegate.columns_count(cx);

    // Cell selection mode: move to last cell in current row
    if self.selection_mode.is_cell() {
      if let Some((row_ix, _)) = self.selected_cell {
        self.set_selected_cell(row_ix, columns_count.saturating_sub(1), cx);
      } else {
        // No cell selected, select last cell of first row
        self.set_selected_cell(0, columns_count.saturating_sub(1), cx);
      }
      return;
    }

    // Column selection mode
    self.set_selected_col(columns_count.saturating_sub(1), cx);
  }

  pub(crate) fn action_select_page_up(
    &mut self, _: &SelectPageUp, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let step = self.page_item_count(window);

    // Cell selection mode: move up by page within the same column
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let target = row_ix.saturating_sub(step);
        self.set_selected_cell(target, col_ix, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Row selection mode
    let current = self.selected_row.unwrap_or(0);
    let target = current.saturating_sub(step);
    self.set_selected_row(target, cx);
  }

  pub(crate) fn action_select_page_down(
    &mut self, _: &SelectPageDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let rows_count = self.delegate.rows_count(cx);
    if rows_count == 0 {
      return;
    }

    let step = self.page_item_count(window);

    // Cell selection mode: move down by page within the same column
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let max_row = rows_count.saturating_sub(1);
        let target = (row_ix + step).min(max_row);
        self.set_selected_cell(target, col_ix, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Row selection mode
    let current = self.selected_row.unwrap_or(0);
    let max_row = rows_count.saturating_sub(1);
    let target = (current + step).min(max_row);
    self.set_selected_row(target, cx);
  }

  pub(crate) fn action_select_prev_col(
    &mut self, _: &SelectPrevColumn, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let columns_count = self.delegate.columns_count(cx);

    // Cell selection mode: move left within the same row
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let new_col = if col_ix > 0 {
          col_ix.saturating_sub(1)
        } else if self.loop_selection {
          columns_count.saturating_sub(1)
        } else {
          col_ix
        };
        self.set_selected_cell(row_ix, new_col, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Column selection mode
    let mut selected_col = self.selected_col.unwrap_or(0);
    if selected_col > 0 {
      selected_col = selected_col.saturating_sub(1);
    } else if self.loop_selection {
      selected_col = columns_count.saturating_sub(1);
    }
    self.set_selected_col(selected_col, cx);
  }

  pub(crate) fn action_select_next_col(
    &mut self, _: &SelectNextColumn, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let columns_count = self.delegate.columns_count(cx);

    // Cell selection mode: move right within the same row
    if self.selection_mode.is_cell() {
      if let Some((row_ix, col_ix)) = self.selected_cell {
        let new_col = if col_ix < columns_count.saturating_sub(1) {
          col_ix + 1
        } else if self.loop_selection {
          0
        } else {
          col_ix
        };
        self.set_selected_cell(row_ix, new_col, cx);
      } else {
        // No cell selected, select first cell
        self.set_selected_cell(0, 0, cx);
      }
      return;
    }

    // Column selection mode
    let mut selected_col = self.selected_col.unwrap_or(0);
    if selected_col < columns_count.saturating_sub(1) {
      selected_col += 1;
    } else if self.loop_selection {
      selected_col = 0;
    }

    self.set_selected_col(selected_col, cx);
  }
}
