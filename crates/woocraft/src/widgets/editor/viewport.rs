use std::ops::Range;

use gpui::{Half, Pixels, px};

/// Width of the vertical scrollbar track: as wide as a container is tall, from
/// the size ladder, so the rail stays proportional to the components beside it.
pub(crate) fn vertical_scrollbar_width(size: crate::Size, rem_size: Pixels) -> Pixels {
  size.container_height().to_pixels(rem_size)
}
pub(crate) const DEFAULT_VIEWPORT_ROWS: usize = 24;
const MIN_THUMB_HEIGHT: Pixels = px(8.0);

/// The furthest the content can be scrolled to the right, in pixels.
///
/// `scroll_x` is a non-negative offset: `0` shows the start of every line, the
/// maximum shows the end of the widest line.
pub(crate) fn max_scroll_x(content_width: Pixels, viewport_width: Pixels) -> Pixels {
  (content_width - viewport_width).max(px(0.0))
}

pub(crate) fn clamp_scroll_x(
  scroll_x: Pixels, content_width: Pixels, viewport_width: Pixels,
) -> Pixels {
  scroll_x.clamp(px(0.0), max_scroll_x(content_width, viewport_width))
}

/// The `scroll_x` that brings `x..x + width` (content coordinates) into the
/// viewport, keeping `margin` pixels of breathing room at the edges.
///
/// Returns `scroll_x` unchanged when the range is already fully visible.
pub(crate) fn ensure_visible_x(
  scroll_x: Pixels, x: Pixels, width: Pixels, viewport_width: Pixels, margin: Pixels,
) -> Pixels {
  let margin = margin.min((viewport_width - width).max(px(0.0)).half());
  let left = scroll_x + margin;
  let right = scroll_x + viewport_width - margin;

  let target = if x < left {
    x - margin
  } else if x + width > right {
    x + width - viewport_width + margin
  } else {
    scroll_x
  };

  target.max(px(0.0))
}

pub(crate) fn viewport_rows(viewport_height: Pixels, line_height: Pixels) -> usize {
  if viewport_height <= px(0.0) || line_height <= px(0.0) {
    return DEFAULT_VIEWPORT_ROWS;
  }

  ((viewport_height / line_height) as usize).max(1)
}

pub(crate) fn max_top_row(total_rows: usize, viewport_rows: usize) -> usize {
  total_rows.saturating_sub(viewport_rows.min(total_rows))
}

pub(crate) fn clamp_top_row(top_row: usize, total_rows: usize, viewport_rows: usize) -> usize {
  top_row.min(max_top_row(total_rows, viewport_rows))
}

pub(crate) fn compute_scrollbar_thumb(
  top_row: usize, viewport_rows: usize, total_rows: usize, track_height: Pixels,
) -> (Pixels, Pixels) {
  if track_height <= px(0.0) {
    return (px(0.0), track_height);
  }

  if total_rows == 0 {
    return (px(0.0), track_height);
  }

  let total_rows = total_rows.max(1) as f32;
  let viewport_rows = viewport_rows.max(1) as f32;
  let clamped_top_row = top_row.min(total_rows as usize) as f32;
  let track_height_f32 = f32::from(track_height);

  let thumb_height = (track_height_f32 * (viewport_rows / total_rows))
    .max(f32::from(MIN_THUMB_HEIGHT))
    .min(track_height_f32);
  let max_top = (total_rows - viewport_rows).max(0.0);
  let y = if max_top <= 0.0 {
    0.0
  } else {
    let frac = (clamped_top_row / max_top).clamp(0.0, 1.0);
    frac * (track_height_f32 - thumb_height)
  };

  (px(y), px(thumb_height))
}

pub(crate) fn scrollbar_y_to_top_row(
  local_y: Pixels, total_rows: usize, viewport_rows: usize, track_height: Pixels,
) -> usize {
  if total_rows == 0 || track_height <= px(0.0) {
    return 0;
  }

  let (_thumb_y, thumb_height) =
    compute_scrollbar_thumb(0, viewport_rows, total_rows, track_height);
  let travel = (track_height - thumb_height).max(px(0.0));
  if travel <= px(0.0) {
    return 0;
  }

  let thumb_center = (local_y - thumb_height.half()).clamp(px(0.0), travel);
  let frac = (f32::from(thumb_center) / f32::from(travel)).clamp(0.0, 1.0);
  let max_top = max_top_row(total_rows, viewport_rows);
  (frac * max_top as f32).round() as usize
}

/// Selects the minimap preview window for the given scroll state.
///
/// Fit regime (`total <= capacity`): the whole document, which the editor
/// scales up to fill the track. Windowed regime: a `capacity`-row window
/// anchored on the thumb's top edge, with `thumb_y` rows of scrolled context
/// above it. `anchor` is the row at that edge, in the backend's row space; the
/// returned range may extend past the document, in which case the backend
/// clamps it to its own content.
pub(crate) fn preview_window(
  total: usize, capacity: usize, anchor: usize, thumb_y: f32,
) -> Range<usize> {
  if total <= capacity {
    return 0..capacity;
  }
  let start = (anchor as f32 - thumb_y).round().max(0.0) as usize;
  start..(start + capacity)
}

/// Tiles `count` preview rows over a `scale`-per-row track with cumulative
/// rounding, so consecutive rows share no pixels and the total is exactly
/// `round(count * scale)`.
pub(crate) fn tile_preview_rows(count: usize, scale: f32) -> Vec<usize> {
  (0..count)
    .map(|i| (scale * (i + 1) as f32).round() as usize - (scale * i as f32).round() as usize)
    .collect()
}
