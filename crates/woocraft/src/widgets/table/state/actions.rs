//! Keyboard selection actions bound to the table key context.
use super::*;

enum ColumnNavigation {
  First,
  Last,
  Previous,
  Next,
}

fn adjacent_column(
  mut columns: impl Iterator<Item = usize> + Clone, current: Option<usize>, wrap: bool,
) -> Option<usize> {
  let Some(current) = current else {
    return columns.next();
  };
  let mut from_start = columns.clone();
  columns.find(|&ix| ix == current)?;
  columns
    .next()
    .or_else(|| from_start.next().filter(|&ix| wrap && ix != current))
}

impl<D> TableState<D>
where
  D: TableDelegate,
{
  pub(crate) fn action_cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
    if self.selection.is_some() {
      self.clear_selection(cx);
    } else {
      cx.propagate();
    }
  }

  // Once selected, a row or header keeps its own navigation behavior. With
  // no active target, cell-enabled tables start at a selectable cell.
  fn navigate_cells(&self) -> bool {
    self.cell_selectable && matches!(self.selection, None | Some(SelectionTarget::Cell(..)))
  }

  fn move_row(&mut self, down: bool, page: Option<usize>, cx: &mut Context<Self>) {
    let Some(last) = self.delegate.rows_count(cx).checked_sub(1) else {
      return;
    };
    let cell = self.selected_cell();
    let current = cell.map(|(row, _)| row).or_else(|| self.selected_row());
    let row = match (current, page) {
      (None, None) if !down && self.loop_selection && !self.navigate_cells() => last,
      (None, _) => 0,
      (Some(row), None) if self.loop_selection && down && row == last => 0,
      (Some(0), None) if self.loop_selection && !down => last,
      (Some(row), step) if down => row.saturating_add(step.unwrap_or(1)).min(last),
      (Some(row), step) => row.saturating_sub(step.unwrap_or(1)),
    };
    if self.navigate_cells() {
      let col = cell.map(|(_, col)| col).or_else(|| {
        self
          .column_order()
          .indices()
          .find(|&ix| self.selectable_column(ix))
      });
      if let Some(col) = col {
        self.set_selected_cell(row, col, cx);
      }
    } else {
      self.set_selected_row(row, cx);
    }
  }

  fn move_column_selection(&mut self, direction: ColumnNavigation, cx: &mut Context<Self>) {
    let count = self.delegate.columns_count(cx);
    let cell = self.selected_cell();
    let current = cell.map(|(_, col)| col).or_else(|| self.selected_col());
    let order = self.column_order();
    let mut columns = order
      .indices()
      .filter(|&ix| ix < count && self.selectable_column(ix));
    let col = match direction {
      ColumnNavigation::First => columns.next(),
      ColumnNavigation::Last => columns.next_back(),
      ColumnNavigation::Next => adjacent_column(columns, current, self.loop_selection),
      ColumnNavigation::Previous => adjacent_column(columns.rev(), current, self.loop_selection),
    };
    let Some(col) = col else {
      return;
    };
    if self.navigate_cells() {
      self.set_selected_cell(cell.map_or(0, |(row, _)| row), col, cx);
    } else {
      self.set_selected_col(col, cx);
    }
  }

  pub(crate) fn action_select_prev(
    &mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_row(false, None, cx);
  }

  pub(crate) fn action_select_next(
    &mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_row(true, None, cx);
  }

  pub(crate) fn action_select_first_column(
    &mut self, _: &SelectFirst, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_column_selection(ColumnNavigation::First, cx);
  }

  pub(crate) fn action_select_last_column(
    &mut self, _: &SelectLast, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_column_selection(ColumnNavigation::Last, cx);
  }

  pub(crate) fn action_select_page_up(
    &mut self, _: &SelectPageUp, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_row(false, Some(self.page_item_count(window)), cx);
  }

  pub(crate) fn action_select_page_down(
    &mut self, _: &SelectPageDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_row(true, Some(self.page_item_count(window)), cx);
  }

  pub(crate) fn action_select_prev_col(
    &mut self, _: &SelectPrevColumn, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_column_selection(ColumnNavigation::Previous, cx);
  }

  pub(crate) fn action_select_next_col(
    &mut self, _: &SelectNextColumn, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.move_column_selection(ColumnNavigation::Next, cx);
  }
}
