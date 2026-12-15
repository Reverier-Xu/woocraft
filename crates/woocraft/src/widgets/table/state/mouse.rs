//! Mouse, click and scroll input handling.
use super::*;

impl<D> TableState<D>
where
  D: TableDelegate,
{
  pub(super) fn on_row_right_click(
    &mut self, _: &MouseDownEvent, row_ix: Option<usize>, _: &mut Window, cx: &mut Context<Self>,
  ) {
    cx.stop_propagation();

    if let Some(row_ix) = row_ix {
      self.select_row(row_ix, false, cx);
      self.right_clicked_row = Some(row_ix);
      self.right_clicked_cell = None;
      self.right_clicked_blank = false;
      cx.emit(TableEvent::RightClickedRow(Some(row_ix)));
      cx.notify();
      return;
    }

    self.clear_right_click_target(cx, false);
    cx.emit(TableEvent::RightClickedRow(None));
    cx.notify();
  }

  pub(super) fn on_cell_right_click(
    &mut self, _: &MouseDownEvent, row_ix: usize, col_ix: usize, _: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if !self.cell_selectable {
      return;
    }

    cx.stop_propagation();
    self.select_cell(row_ix, col_ix, false, cx);
    self.right_clicked_cell = Some((row_ix, col_ix));
    self.right_clicked_row = None;
    self.right_clicked_blank = false;
    cx.emit(TableEvent::RightClickedCell(row_ix, col_ix));
    cx.notify();
  }

  pub(super) fn on_blank_right_click(
    &mut self, _: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.clear_right_click_target(cx, false);
    self.right_clicked_blank = true;
    cx.emit(TableEvent::RightClickedRow(None));
    cx.notify();
  }

  pub(super) fn on_row_left_click(
    &mut self, e: &ClickEvent, row_ix: usize, _: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.row_selectable {
      return;
    }

    self.set_selected_row(row_ix, cx);

    if e.click_count() == 2 {
      cx.emit(TableEvent::DoubleClickedRow(row_ix));
    }
  }

  pub(super) fn on_col_head_click(
    &mut self, col_ix: usize, _: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.col_selectable {
      return;
    }

    let Some(col_group) = self.col_groups.get(col_ix) else {
      return;
    };

    if !col_group.column.selectable {
      return;
    }

    self.set_selected_col(col_ix, cx)
  }

  pub(super) fn on_cell_click(
    &mut self, e: &ClickEvent, row_ix: usize, col_ix: usize, _: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.cell_selectable {
      return;
    }

    cx.stop_propagation();
    self.set_selected_cell(row_ix, col_ix, cx);

    if e.click_count() == 2 {
      cx.emit(TableEvent::DoubleClickedCell(row_ix, col_ix));
    }
  }

  /// Forwards horizontal wheel input over the rows area to the column offset.
  ///
  /// Rows apply the horizontal offset themselves (each one is translated by
  /// `horizontal_scroll_handle.offset().x`), so the rows area is not a GPUI
  /// overflow container and GPUI cannot drive it the way it drives the header.
  /// Only the horizontal component is taken here; the vertical wheel stays with
  /// the row list underneath.
  pub(super) fn on_body_scroll(
    &mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let delta = event.delta.pixel_delta(window.line_height());
    if delta.x.is_zero() {
      return;
    }

    let max_offset = self.horizontal_scroll_handle.max_offset().x;
    let mut offset = self.horizontal_scroll_handle.offset();
    offset.x = (offset.x + delta.x).clamp(-max_offset, px(0.));
    if offset == self.horizontal_scroll_handle.offset() {
      return;
    }

    self.horizontal_scroll_handle.set_offset(offset);
    cx.notify();
  }

  /// Scroll table when mouse position is near the edge of the table bounds.
  pub(super) fn scroll_table_by_col_resizing(
    &mut self, mouse_position: Point<Pixels>, col_group: &ColGroup,
  ) {
    // Past the right edge there is nothing to scroll towards.
    if mouse_position.x > self.bounds.right() {
      return;
    }

    let mut offset = self.horizontal_scroll_handle.offset();
    let col_bounds = col_group.bounds;

    if mouse_position.x < self.bounds.left() && col_bounds.right() < self.bounds.left() + px(20.) {
      offset.x += px(1.);
    } else if mouse_position.x > self.bounds.right()
      && col_bounds.right() > self.bounds.right() - px(20.)
    {
      offset.x -= px(1.);
    }

    self.horizontal_scroll_handle.set_offset(offset);
  }
}
