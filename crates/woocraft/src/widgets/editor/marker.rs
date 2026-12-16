use std::ops::Range;

use gpui::{Hsla, Pixels, px};

/// A single 1-pixel-tall row of the scrollbar preview (minimap) area.
///
/// The preview is a dense strip rendered in the scrollbar track: each entry
/// occupies exactly one track pixel, top-down. Unlike [`ScrollbarMarker`],
/// which is a sparse annotation positioned by document row, the preview is a
/// continuous miniature rendering of the content near the current scroll
/// position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollbarPreviewLine {
  /// Fill color of this preview row; the alpha channel is respected.
  pub color: Hsla,
}

impl ScrollbarPreviewLine {
  pub fn new(color: Hsla) -> Self {
    Self { color }
  }
}

/// A preview strip for the scrollbar track: a vertical run of 1-pixel rows
/// plus the strip's geometry within the track.
///
/// The backend chooses the strip's width and horizontal position, so several
/// independent strips (log levels, git status, LSP diagnostics…) can share the
/// track side by side.
#[derive(Debug, Clone, Default)]
pub struct ScrollbarPreview {
  /// Horizontal offset of the strip from the track's left edge.
  pub left: Pixels,
  /// Width of the strip.
  pub width: Pixels,
  /// One line per preview row, top-down. Empty hides the preview.
  pub lines: Vec<ScrollbarPreviewLine>,
}

impl ScrollbarPreview {
  /// The full-track geometry for a strip that wants the whole width.
  ///
  /// `track_width` is the rail's content width, which the editor computes from
  /// the size ladder.
  pub fn full_track(track_width: Pixels) -> Self {
    Self {
      left: px(0.0),
      width: track_width,
      lines: Vec::new(),
    }
  }
}

/// The visual shape of a [`ScrollbarMarker`].
///
/// `#[non_exhaustive]`: new shapes may be added without a breaking change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ScrollbarMarkerKind {
  /// A small filled dot centered on the marker row.
  Dot,
  /// A thin vertical pill centered on the marker row.
  Tick,
  /// A short horizontal pill centered on the marker row.
  Dash,
  /// A vertical bar spanning `row..=end_row`.
  Bar,
}

/// A marker rendered on the editor's vertical scrollbar track, e.g. a
/// minimap-style indicator for notable lines such as log entries at a given
/// severity or diagnostics.
///
/// Markers are anchored to **logical document rows** (the same row indexing
/// used by [`super::EditorBackend`] line APIs); the editor translates them
/// through soft-wrap before laying them out on the track.
///
/// # Overlap
///
/// When markers occupy the same track pixels, the one with the highest
/// [`ScrollbarMarker::priority`] wins; ties go to the marker later in the
/// vector returned by [`super::EditorBackend::scrollbar_markers`]. The alpha
/// is respected during blending, but never affects which marker wins.
///
/// # Examples
///
/// ```no_run
/// use gpui::red;
/// use woocraft::ScrollbarMarker;
///
/// // A single dot on row 42.
/// let _ = ScrollbarMarker::dot(42, red());
///
/// // An error band spanning rows 10..=20, stacking above plain dots.
/// let _ = ScrollbarMarker::bar(10..21, red()).with_priority(10);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScrollbarMarker {
  /// First document row (0-based) the marker refers to.
  pub row: u64,
  /// Last document row the marker covers (inclusive). Equal to [`Self::row`]
  /// for point markers; only [`ScrollbarMarkerKind::Bar`] draws the span.
  pub end_row: u64,
  /// Visual shape of the marker.
  pub kind: ScrollbarMarkerKind,
  /// Marker color; the alpha channel is respected.
  pub color: Hsla,
  /// Stacking priority, higher wins pixel conflicts. Defaults to `0`.
  pub priority: u32,
}

impl ScrollbarMarker {
  /// A small filled dot centered on `row`.
  pub fn dot(row: u64, color: Hsla) -> Self {
    Self {
      row,
      end_row: row,
      kind: ScrollbarMarkerKind::Dot,
      color,
      priority: 0,
    }
  }

  /// A thin vertical pill centered on `row`.
  pub fn tick(row: u64, color: Hsla) -> Self {
    Self {
      row,
      end_row: row,
      kind: ScrollbarMarkerKind::Tick,
      color,
      priority: 0,
    }
  }

  /// A short horizontal pill centered on `row`.
  pub fn dash(row: u64, color: Hsla) -> Self {
    Self {
      row,
      end_row: row,
      kind: ScrollbarMarkerKind::Dash,
      color,
      priority: 0,
    }
  }

  /// A vertical bar spanning `range` (rows `range.start..range.end`,
  /// exclusive), e.g. for multi-line diagnostics.
  pub fn bar(range: Range<u64>, color: Hsla) -> Self {
    Self {
      row: range.start,
      end_row: range.end.saturating_sub(1).max(range.start),
      kind: ScrollbarMarkerKind::Bar,
      color,
      priority: 0,
    }
  }

  /// Extend the marker to also cover rows up to `end_row` (inclusive). Only
  /// meaningful for [`ScrollbarMarkerKind::Bar`].
  pub fn with_end_row(mut self, end_row: u64) -> Self {
    self.end_row = end_row.max(self.row);
    self
  }

  /// Set the stacking priority (higher wins pixel conflicts).
  pub fn with_priority(mut self, priority: u32) -> Self {
    self.priority = priority;
    self
  }
}

// Marker geometry in pixels, an implementation detail.
const DOT_SIZE: f32 = 5.0;
const TICK_WIDTH: f32 = 4.0;
const TICK_HEIGHT: f32 = 12.0;
const DASH_WIDTH: f32 = 8.0;
const DASH_HEIGHT: f32 = 3.0;
const BAR_WIDTH: f32 = 6.0;
/// Minimum height of a [`ScrollbarMarkerKind::Bar`], so single-row bars stay
/// visible.
const MIN_BAR_HEIGHT: f32 = 4.0;

/// The fixed geometry of a marker kind. `Bar` reports its width only; the
/// height is derived from the marker's row span.
fn fixed_geometry(kind: ScrollbarMarkerKind) -> (f32, f32) {
  match kind {
    ScrollbarMarkerKind::Dot => (DOT_SIZE, DOT_SIZE),
    ScrollbarMarkerKind::Tick => (TICK_WIDTH, TICK_HEIGHT),
    ScrollbarMarkerKind::Dash => (DASH_WIDTH, DASH_HEIGHT),
    ScrollbarMarkerKind::Bar => (BAR_WIDTH, 0.0),
  }
}

/// A marker fully laid out on the scrollbar track, ready to render.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ResolvedScrollbarMarker {
  pub left: Pixels,
  pub top: Pixels,
  pub width: Pixels,
  pub height: Pixels,
  pub kind: ScrollbarMarkerKind,
  pub color: Hsla,
}

/// Lays out `markers` onto the scrollbar track.
///
/// Rows are mapped proportionally over the full track (`row / total_rows` ×
/// track height), the standard minimap semantics: the whole document is scaled
/// to fit and the thumb overlays the visible window. `total_rows` must be the
/// editor's display-row metric; the caller translates marker rows through
/// soft-wrap first. Overlapping markers are resolved per pixel by
/// [`ScrollbarMarker::priority`] (ties go to the later marker), and consecutive
/// pixels won by the same `(kind, color)` merge into one segment.
pub(crate) fn resolve_scrollbar_markers(
  markers: &[ScrollbarMarker], total_rows: usize, track_width: Pixels, track_height: Pixels,
) -> Vec<ResolvedScrollbarMarker> {
  if markers.is_empty() || total_rows == 0 || track_height <= px(0.0) {
    return Vec::new();
  }

  let track_h = f32::from(track_height);
  let track_w = f32::from(track_width);
  let total = total_rows.max(1) as f32;
  let height_px = track_h.ceil().max(1.0) as usize;

  let y_of = |row: usize| (row as f32 / total * track_h).clamp(0.0, track_h);

  // Per-pixel winners: (priority, marker index, kind, color).
  let mut winners: Vec<Option<(u32, usize, ScrollbarMarkerKind, Hsla)>> = vec![None; height_px];

  for (idx, marker) in markers.iter().enumerate() {
    let (_, height) = fixed_geometry(marker.kind);
    let (y_top, y_bottom) = match marker.kind {
      ScrollbarMarkerKind::Bar => {
        let start = y_of(marker.row as usize);
        let end = y_of(marker.end_row.saturating_add(1) as usize);
        (start, (end - start).max(MIN_BAR_HEIGHT) + start)
      }
      _ => {
        let center = y_of(marker.row as usize);
        (center - height / 2.0, center + height / 2.0)
      }
    };

    let top = y_top.clamp(0.0, track_h).floor() as usize;
    let bottom = (y_bottom.clamp(0.0, track_h).ceil() as usize).min(height_px);
    if bottom <= top {
      continue;
    }

    for slot in &mut winners[top..bottom] {
      let better = match slot {
        None => true,
        Some((priority, order, ..)) => {
          marker.priority > *priority || (marker.priority == *priority && idx > *order)
        }
      };
      if better {
        *slot = Some((marker.priority, idx, marker.kind, marker.color));
      }
    }
  }

  // Merge consecutive pixels won by the same (kind, color) into segments.
  let mut segments: Vec<ResolvedScrollbarMarker> = Vec::new();
  let mut pixel = 0;
  while pixel < height_px {
    let Some((_, _, kind, color)) = winners[pixel] else {
      pixel += 1;
      continue;
    };
    let start = pixel;
    while pixel < height_px && winners[pixel].is_some_and(|(_, _, k, c)| k == kind && c == color) {
      pixel += 1;
    }
    let (width, _) = fixed_geometry(kind);
    segments.push(ResolvedScrollbarMarker {
      left: px(((track_w - width) / 2.0).max(0.0).round()),
      top: px(start as f32),
      width: px(width),
      height: px((pixel - start) as f32),
      kind,
      color,
    });
  }
  segments
}
