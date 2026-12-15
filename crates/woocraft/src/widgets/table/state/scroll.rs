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
    let threshold = self.delegate.load_more_threshold();
    if visible_end >= rows_count.saturating_sub(threshold) {
      // Skip while a previous `load_more` task is still in flight, so fast
      // scrolling near the bottom does not spawn concurrent delegate calls.
      if self.loading_more || !self.delegate.has_more(cx) {
        return;
      }

      self.loading_more = true;
      self._load_more_task = cx.spawn_in(window, async move |view, window| {
        _ = view.update_in(window, |view, window, cx| {
          view.delegate.load_more(window, cx);
          view.loading_more = false;
        });
      });
    }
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
