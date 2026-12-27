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
    // Skip when the visible range is only 1 item: the virtual list uses the
    // first item to measure.
    if visible_range.len() <= 1 {
      return;
    }

    if axis == Axis::Vertical {
      if self.visible_range.rows == visible_range {
        return;
      }
      self
        .delegate_mut()
        .visible_rows_changed(visible_range.clone(), window, cx);
      self.visible_range.rows = visible_range;
    } else {
      if self.visible_range.cols == visible_range {
        return;
      }
      self
        .delegate_mut()
        .visible_columns_changed(visible_range.clone(), window, cx);
      self.visible_range.cols = visible_range;
    }
  }
}
