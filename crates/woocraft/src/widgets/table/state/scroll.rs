//! Infinite-scroll and visible-range bookkeeping.
use super::*;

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
      if visible_range.len() <= 1 || self.visible_range.rows == visible_range {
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
