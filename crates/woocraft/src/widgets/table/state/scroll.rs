//! Infinite-scroll and visible-range bookkeeping.
use super::*;

/// Only the decoration sees the actual viewport. The item renderer is also
/// called for measurement (0..1) and can receive partial ranges for cached
/// rows.
pub(super) struct VisibleRows<D: TableDelegate> {
  pub(super) table: gpui::Entity<TableState<D>>,
  pub(super) rows_count: usize,
}

impl<D: TableDelegate> gpui::UniformListDecoration for VisibleRows<D> {
  fn compute(
    &self, visible: Range<usize>, _: Bounds<Pixels>, _: Point<Pixels>, _: Pixels, _: usize,
    window: &mut Window, cx: &mut App,
  ) -> gpui::AnyElement {
    let count = self.rows_count;
    let end = visible.end.min(count);
    let rows = visible.start.min(end)..end;
    self.table.update(cx, |table, cx| {
      table.load_more_if_need(count, end, window, cx);
      table.update_visible_range_if_need(rows, Axis::Vertical, window, cx);

      // Padding can extend past the data every frame. Clamp only on shrink.
      if count < table.last_rows_count && visible.end > count {
        table.scroll_to_row(visible.start.min(count.saturating_sub(1)), cx);
      }
      table.last_rows_count = count;
    });
    gpui::Empty.into_any_element()
  }
}

impl<D> TableState<D>
where
  D: TableDelegate,
{
  /// Dispatch delegate's `load_more` method when the visible range is near the
  /// end.
  pub(super) fn load_more_if_need(
    &mut self, rows_count: usize, visible_end: usize, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.load_more.request(
      rows_count.saturating_sub(visible_end),
      self.delegate.load_more_threshold(),
      || self.delegate.has_more(cx),
      window,
      cx,
      |view, window, cx| view.delegate.load_more(window, cx),
    );
  }

  pub(super) fn update_visible_range_if_need(
    &mut self, visible_range: Range<usize>, axis: Axis, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if axis == Axis::Vertical {
      if self.visible_range.rows == visible_range {
        return;
      }
      self
        .delegate_mut()
        .visible_rows_changed(visible_range.clone(), window, cx);
      self.visible_range.rows = visible_range;
    } else {
      // The horizontal list probes 0..1 for measurement. When all but one
      // column are fixed, that is also the actual visible range.
      if self.visible_range.cols == visible_range
        || (visible_range == (0..1) && self.column_order.scrolled.len() > 1)
      {
        return;
      }
      self
        .delegate_mut()
        .visible_columns_changed(visible_range.clone(), window, cx);
      self.visible_range.cols = visible_range;
    }
  }
}
