use std::{ops::Range, rc::Rc};

use gpui::{
  App, Bounds, ContentMask, DispatchPhase, Element, ElementId, ElementInputHandler, Entity, Font,
  GlobalElementId, HighlightStyle, Hsla, IndentAdjustment, LayoutId, LineFragment, MouseButton,
  MouseMoveEvent, MouseUpEvent, Path, Pixels, Rems, ShapedLine, SharedString, StrikethroughStyle,
  Style, TextAlign, TextRun, TextStyle, UnderlineStyle, Window, fill, point, px, relative, rems,
  size,
};
use ropey::Rope;
use smallvec::SmallVec;

use super::{
  decoration::{DiffPalette, EditorLineDecoration, EditorLineDecorationKind},
  highlighter::HighlightTheme,
  rope_ext::RopeExt as _,
  search::SearchMatcher,
  state::{InputState, LastLayout, VisibleLine, WhitespaceIndicators},
  text_wrapper::{LineLayout, TextWrapper},
  viewport,
};
use crate::{ActiveTheme as _, CURSOR_WIDTH, ColorExt as _, Selection, paint_caret};

const OVERSCAN_ROWS: usize = 2;

/// How much of a document colour reaches the page. The text ink over it is
/// solved against the composite, so this is the one number to change.
const DOCUMENT_COLOR_ALPHA: f32 = 0.45;
const LINE_NUMBER_LEFT_MARGIN: Rems = rems(1.5);
const LINE_NUMBER_GUTTER_RIGHT_PADDING: Rems = rems(0.5);
const LINE_NUMBER_TEXT_GAP: Rems = rems(1.);

/// Highlight runs for a single visible row, as returned by a highlighter.
type RowHighlightStyles = Vec<(Range<usize>, HighlightStyle)>;

pub(super) struct ViewportElement {
  pub(crate) state: Entity<InputState>,
  interactive: bool,
  placeholder: SharedString,
}

#[derive(Clone)]
pub(super) struct PrepaintState {
  last_layout: LastLayout,
  line_numbers: Option<Vec<SmallVec<[ShapedLine; 1]>>>,
  line_markers: Option<Vec<Option<ShapedLine>>>,
  current_row: Option<usize>,
  /// Whether the caret's row gets the band, and its gutter cell the tint.
  highlight_active_line: bool,
  selection_path: Option<Path>,
  hover_highlight_path: Option<Path>,
  other_match_paths: Vec<Path>,
  current_match: Option<CurrentSearchMatch>,
  document_color_paths: Vec<(Path, Hsla)>,
  line_decorations: Vec<Option<EditorLineDecoration>>,
  line_boundaries: Vec<Option<EditorLineDecorationKind>>,
  trailing_boundary: Option<EditorLineDecorationKind>,
  line_emphasis_paths: Vec<(Path, EditorLineDecorationKind)>,
  hover_definition_hitbox: Option<gpui::Hitbox>,
  indent_guides_path: Option<Path>,
  active_indent_guide_path: Option<Path>,
  bounds: Bounds<Pixels>,
}

struct VisibleRowLayout {
  top_row: usize,
  lines: Vec<VisibleLine>,
  logical_range: Range<usize>,
  byte_range: Range<usize>,
}

/// Content cache key for the ViewportElement. Captures the inputs that affect
/// text shaping, syntax highlighting and line-number rendering, but
/// deliberately excludes `bounds`: those change on every frame during a resize,
/// and splitting content from geometry lets the expensive shaping/highlighting
/// work be reused while only the bounds-dependent paths and cursor are rebuilt.
#[derive(Clone, PartialEq)]
struct ContentCacheKey {
  top_row: usize,
  visible_range_offset: Range<usize>,
  /// Monotonic revision of `InputState::text`, so the key does not have to
  /// clone the whole Rope every frame.
  text_revision: u64,
  selected_range: Selection,
  selection_reversed: bool,
  ime_marked_range: Option<Selection>,
  masked: bool,
  line_number: bool,
  /// Decides the caret row's number colour inside `compute_content`, so a
  /// runtime toggle has to invalidate the cached gutter.
  highlight_active_line: bool,
  /// Soft wrap affects how lines are split into shaped rows, so the cached
  /// content must be rebuilt when the mode changes.
  soft_wrap: bool,
  text_style: ContentTextStyleKey,
  hover_symbol_range: Range<usize>,
  /// Monotonic revisions of LSP/search data, compared instead of raw pointers
  /// (a freed allocation reused for the new data would alias).
  hover_locations_revision: u64,
  document_colors_revision: u64,
  search_matched_ranges_revision: u64,
  // Next/previous changes the runs without replacing the match set.
  current_match_ix: Option<usize>,
  highlighter_revision: u64,
  /// The theme revision the cached content was shaped/coloured against, so a
  /// mode/token/syntax change invalidates the cached runs (line-number colours,
  /// highlight colours, gutter tint).
  theme_revision: u64,
}

/// The subset of the window text style that affects cached content (shaped
/// runs and line numbers). Captured field-by-field so building the key on
/// every frame only clones the font instead of the whole [`TextStyle`].
#[derive(Clone, PartialEq)]
struct ContentTextStyleKey {
  font: Font,
  font_size: Pixels,
  color: Hsla,
  background_color: Option<Hsla>,
  underline: Option<UnderlineStyle>,
  strikethrough: Option<StrikethroughStyle>,
}

impl ContentTextStyleKey {
  fn new(style: &TextStyle, font_size: Pixels) -> Self {
    Self {
      font: style.font(),
      font_size,
      color: style.color,
      background_color: style.background_color,
      underline: style.underline,
      strikethrough: style.strikethrough,
    }
  }
}

/// Cached content, independent of bounds.
#[derive(Clone)]
struct Content {
  lines: Vec<LineLayout>,
  line_numbers: Option<Vec<SmallVec<[ShapedLine; 1]>>>,
  line_markers: Option<Vec<Option<ShapedLine>>>,
  current_row: Option<usize>,
  /// Widest line among the rows shaped this frame; the horizontal scroll
  /// extent in no-wrap mode. Only visible rows are measured — scanning the
  /// whole document would couple the view to a content source it does not
  /// own (see [`super::EditorBackend`]).
  visible_content_width: Pixels,
}

#[derive(Clone)]
struct ContentCache {
  key: ContentCacheKey,
  content: Content,
}

#[derive(Clone, Copy)]
struct CurrentSearchMatch {
  range: Selection,
  background: Hsla,
  foreground: Hsla,
}

impl CurrentSearchMatch {
  fn overlaps(self, line: &VisibleLine) -> bool {
    self.range.start < line.byte_range.end && self.range.end > line.byte_range.start
  }
}

struct LayoutLinesParams<'a> {
  display_text: &'a Rope,
  last_layout: &'a LastLayout,
  font: Font,
  font_size: Pixels,
  runs: &'a [TextRun],
  bg_segments: &'a [(Range<usize>, Hsla)],
  current_match: Option<CurrentSearchMatch>,
  whitespace_indicators: Option<WhitespaceIndicators>,
}

impl ViewportElement {
  pub(super) fn new(state: Entity<InputState>, interactive: bool) -> Self {
    Self {
      state,
      interactive,
      placeholder: SharedString::default(),
    }
  }

  pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
    self.placeholder = placeholder.into();
    self
  }

  fn paint_mouse_listeners(&mut self, window: &mut Window, cx: &mut App) {
    // Only install the global window listeners while the user is actively
    // interacting with this editor, so N editor panels do not accumulate 2N
    // always-on window listeners.
    let needs_listeners = {
      let state = self.state.read(cx);
      state.scrollbar_dragging || state.selecting
    };
    if !needs_listeners {
      return;
    }

    window.on_mouse_event({
      let state = self.state.clone();

      move |event: &MouseMoveEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
          return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
          return;
        }

        state.update(cx, |state, cx| {
          if state.scrollbar_dragging {
            if event.pressed_button != Some(MouseButton::Left) {
              state.scrollbar_dragging = false;
              return;
            }

            if state.drag_scrollbar_to(event.position, window) {
              cx.notify();
            }
            cx.stop_propagation();
            return;
          }

          if event.pressed_button == Some(MouseButton::Left)
            && state.selecting
            && state.focus_handle.is_focused(window)
          {
            state.on_drag_move(event, window, cx);
          }
        });
      }
    });

    window.on_mouse_event({
      let state = self.state.clone();

      move |event: &MouseUpEvent, phase, window, cx| {
        if phase != DispatchPhase::Bubble {
          return;
        }
        state.update(cx, |state, cx| {
          // Gesture end is a window-level concern: a drag that started in this
          // editor can be released anywhere — over another element or outside
          // the window entirely — and the element-level `on_mouse_up` never
          // fires in that case.
          state.on_mouse_up(event, window, cx);
          cx.notify();
        });
      }
    });
  }

  fn visible_layout(
    &self, state: &InputState, wrapper: &TextWrapper, viewport_height: Pixels, line_height: Pixels,
  ) -> VisibleRowLayout {
    let total_logical_rows = state.line_count_u64() as usize;
    if total_logical_rows == 0 {
      return VisibleRowLayout {
        top_row: 0,
        lines: Vec::new(),
        logical_range: 0..0,
        byte_range: 0..0,
      };
    }

    let total_display_rows = wrapper.len().max(1);
    let viewport_rows = viewport::viewport_rows(viewport_height, line_height);
    // A passive log follows its own wrapped tail without moving the shared
    // viewport. Scrolling away in the interactive view suspends both.
    let top_row = if !self.interactive && state.follow_output && state.stuck_to_bottom {
      viewport::max_top_row(total_display_rows, viewport_rows)
    } else {
      viewport::clamp_top_row(state.top_row, total_display_rows, viewport_rows)
    };
    let mut remaining_display_rows = viewport_rows.saturating_add(OVERSCAN_ROWS);
    let mut display_row = top_row;
    let mut visible_lines = Vec::new();

    while display_row < total_display_rows && remaining_display_rows > 0 {
      let (row, local_row) = wrapper
        .display_row_to_line_row(display_row)
        .unwrap_or_default();
      let Some(line) = wrapper.line(row) else {
        break;
      };

      let take = remaining_display_rows.min(line.lines_len().saturating_sub(local_row));
      let wrap_end = local_row + take;
      let line_start_offset = state.text.line_start_offset(row);
      let byte_start = line
        .wrapped_lines
        .get(local_row)
        .map(|range| line_start_offset + range.start)
        .unwrap_or(line_start_offset);
      let byte_end = line
        .wrapped_lines
        .get(wrap_end.saturating_sub(1))
        .map(|range| line_start_offset + range.end)
        .unwrap_or(line_start_offset);

      visible_lines.push(VisibleLine {
        row,
        line_start_offset,
        wrap_range: local_row..wrap_end,
        byte_range: byte_start..byte_end,
      });

      display_row += take;
      remaining_display_rows = remaining_display_rows.saturating_sub(take);
    }

    let logical_start = visible_lines.first().map(|line| line.row).unwrap_or(0);
    let logical_end = visible_lines
      .last()
      .map(|line| line.row + 1)
      .unwrap_or(logical_start);
    let byte_start = visible_lines
      .first()
      .map(|line| line.byte_range.start)
      .unwrap_or(0);
    let byte_end = visible_lines
      .last()
      .map(|line| line.byte_range.end)
      .unwrap_or(byte_start);

    VisibleRowLayout {
      top_row,
      lines: visible_lines,
      logical_range: logical_start..logical_end,
      byte_range: byte_start..byte_end,
    }
  }

  fn layout_cursor(
    &self, last_layout: &LastLayout, bounds: Bounds<Pixels>, _window: &mut Window, cx: &mut App,
  ) -> (Option<Bounds<Pixels>>, Option<usize>) {
    let state = self.state.read(cx);
    let line_height = last_layout.line_height;
    let line_number_width = last_layout.line_number_width;

    let mut cursor = state.cursor();
    if state.masked {
      cursor = state.text.offset_to_char_index(cursor);
    }

    let row = state.text.offset_to_point(cursor).row;
    let Some(line_ix) = last_layout
      .visible_lines
      .iter()
      .position(|line| line.row == row)
    else {
      return (None, None);
    };
    let Some(line) = last_layout.lines.get(line_ix) else {
      return (None, None);
    };

    let mut offset_y = last_layout.visible_top;
    for line in last_layout.lines.iter().take(line_ix) {
      offset_y += line.size(line_height).height;
    }

    let row_start = state.text.line_start_offset(row);
    let local_offset = cursor.saturating_sub(row_start);
    let Some(pos) = line.position_for_index(local_offset, last_layout) else {
      return (None, None);
    };

    // The same rule every caret in the library follows, fed the line box this
    // frame actually laid out.
    let cursor_height = state.size.caret_height(line_height);
    let cursor_bounds = Bounds::new(
      point(
        bounds.left() + pos.x + line_number_width - last_layout.scroll_x,
        bounds.top() + offset_y + pos.y + ((line_height - cursor_height) / 2.),
      ),
      size(CURSOR_WIDTH, cursor_height),
    );

    (Some(cursor_bounds), Some(row))
  }

  fn layout_match_range(
    range: Range<usize>, last_layout: &LastLayout, bounds: &Bounds<Pixels>,
  ) -> Option<Path> {
    if range.is_empty() {
      return None;
    }

    if range.start < last_layout.visible_range_offset.start
      || range.end > last_layout.visible_range_offset.end
    {
      return None;
    }

    let line_height = last_layout.line_height;
    let lines = &last_layout.lines;
    let line_number_width = last_layout.line_number_width;
    let path_origin = bounds.origin + point(line_number_width - last_layout.scroll_x, px(0.));

    let start_ix = range.start;
    let end_ix = range.end;

    let mut offset_y = last_layout.visible_top;
    let mut builder = gpui::PathBuilder::fill();
    let mut has_rect = false;

    for (line, visible_line) in lines.iter().zip(last_layout.visible_lines.iter()) {
      let line_size = line.size(line_height);
      let line_origin = point(px(0.), offset_y);

      let line_cursor_start = line.position_for_index(
        start_ix.saturating_sub(visible_line.line_start_offset),
        last_layout,
      );
      let line_cursor_end = line.position_for_index(
        end_ix.saturating_sub(visible_line.line_start_offset),
        last_layout,
      );

      if line_cursor_start.is_some() || line_cursor_end.is_some() {
        let start = line_cursor_start.unwrap_or_else(|| line.first_visible_position(last_layout));
        let end = line_cursor_end.unwrap_or_else(|| line.last_visible_position(last_layout));

        let start_wrap = (start.y / line_height).floor() as usize;
        let end_wrap = (end.y / line_height).floor() as usize;

        for wrap_ix in start_wrap..=end_wrap {
          let left = if wrap_ix == start_wrap {
            start.x
          } else {
            px(0.)
          };
          let right = if wrap_ix == end_wrap {
            end.x
          } else {
            line
              .wrapped_lines
              .get(wrap_ix)
              .map(|wrapped| wrapped.width)
              .unwrap_or(line_size.width)
          }
          .max(left + px(6.));
          let top = line_origin.y + wrap_ix as f32 * line_height;
          let rect_top_left = path_origin + point(left, top);
          let rect_top_right = path_origin + point(right, top);
          let rect_bottom_right = rect_top_right + point(px(0.), line_height);
          let rect_bottom_left = rect_top_left + point(px(0.), line_height);

          builder.move_to(rect_top_left);
          builder.line_to(rect_top_right);
          builder.line_to(rect_bottom_right);
          builder.line_to(rect_bottom_left);
          builder.close();
          has_rect = true;
        }
      }

      if line_cursor_start.is_some() && line_cursor_end.is_some() {
        break;
      }

      offset_y += line_size.height;
    }

    if !has_rect {
      return None;
    }

    builder.build().ok()
  }

  fn layout_other_search_matches(
    matcher: Option<&SearchMatcher>, last_layout: &LastLayout, bounds: &Bounds<Pixels>,
  ) -> Vec<Path> {
    let Some(matcher) = matcher else {
      return vec![];
    };
    let ranges = &matcher.matched_ranges;
    let visible_start = last_layout.visible_range_offset.start;
    let visible_end = last_layout.visible_range_offset.end;
    let visible_match_start = ranges.partition_point(|range| range.end <= visible_start);
    let visible_match_end = ranges.partition_point(|range| range.start < visible_end);

    let mut paths = Vec::new();
    for (offset, range) in ranges[visible_match_start..visible_match_end]
      .iter()
      .enumerate()
    {
      let index = visible_match_start + offset;
      if index != matcher.current_match_ix
        && let Some(path) = Self::layout_match_range(range.clone(), last_layout, bounds)
      {
        paths.push(path);
      }
    }

    paths
  }

  fn layout_hover_highlight(
    &self, last_layout: &LastLayout, bounds: &Bounds<Pixels>, cx: &mut App,
  ) -> Option<Path> {
    let hover_popover = self.state.read(cx).hover_popover.clone();
    let symbol_range = hover_popover.map(|popover| popover.read(cx).symbol_range.clone())?;

    Self::layout_match_range(symbol_range, last_layout, bounds)
  }

  fn layout_document_colors(
    &self, document_colors: &[(Range<usize>, Hsla)], last_layout: &LastLayout,
    bounds: &Bounds<Pixels>,
  ) -> Vec<(Path, Hsla)> {
    let mut paths = vec![];
    for (range, color) in document_colors.iter() {
      if let Some(path) = Self::layout_match_range(range.clone(), last_layout, bounds) {
        paths.push((path, *color));
      }
    }

    paths
  }

  fn layout_selections(
    &self, last_layout: &LastLayout, bounds: &Bounds<Pixels>, window: &mut Window, cx: &mut App,
  ) -> Option<Path> {
    let state = self.state.read(cx);
    if !state.focus_handle.is_focused(window) && !state.shared_context_menu_open {
      return None;
    }

    let mut selected_range = state.selected_range;
    if let Some(ime_marked_range) = &state.ime_marked_range
      && !ime_marked_range.is_empty()
    {
      selected_range = (ime_marked_range.end..ime_marked_range.end).into();
    }
    if selected_range.is_empty() {
      return None;
    }

    if state.masked {
      selected_range.start = state.text.offset_to_char_index(selected_range.start);
      selected_range.end = state.text.offset_to_char_index(selected_range.end);
    }

    let (start_ix, end_ix) = if selected_range.start < selected_range.end {
      (selected_range.start, selected_range.end)
    } else {
      (selected_range.end, selected_range.start)
    };

    let range = start_ix.max(last_layout.visible_range_offset.start)
      ..end_ix.min(last_layout.visible_range_offset.end);

    Self::layout_match_range(range, last_layout, bounds)
  }

  fn layout_lines(
    state: &InputState, wrapper: &TextWrapper, params: LayoutLinesParams<'_>, window: &mut Window,
  ) -> Vec<LineLayout> {
    let LayoutLinesParams {
      display_text,
      last_layout,
      font,
      font_size,
      runs,
      bg_segments,
      current_match,
      whitespace_indicators,
    } = params;
    let mut lines = vec![];
    // Soft wrap off means there is no wrap width to measure against; the
    // masked-interval shortcut is only meaningful while wrapping.
    let wrap_width = last_layout.wrap_width;
    // Masked text is a repetition of the same ASCII `*`, so wrap points fall
    // at a fixed character interval: measure the interval once and derive every
    // row's wrap points arithmetically instead of shaping each row.
    let masked_wrap_chunk = match (state.masked, wrap_width) {
      (true, Some(wrap_width)) => Some(Self::masked_wrap_chunk(
        &font, font_size, wrap_width, window,
      )),
      _ => None,
    };
    for visible_line in last_layout.visible_lines.iter() {
      let row = visible_line.row;
      let slice_start_offset = visible_line
        .byte_range
        .start
        .saturating_sub(visible_line.line_start_offset);
      let slice_end_offset = visible_line
        .byte_range
        .end
        .saturating_sub(visible_line.line_start_offset);
      let visible_offset = visible_line
        .byte_range
        .start
        .saturating_sub(last_layout.visible_range_offset.start);

      let (line, wrapped_ranges) = if state.masked {
        let line = display_text.slice_line(row).to_string();
        let wrapped_ranges = match masked_wrap_chunk {
          Some(chunk) => {
            let mut wrapped = Vec::new();
            let mut start: usize = 0;
            while let Some(end) = start.checked_add(chunk) {
              if end >= line.len() {
                break;
              }
              wrapped.push(start..end);
              start = end;
            }
            wrapped.push(start..line.len());
            wrapped
              .get(visible_line.wrap_range.clone())
              .map(ToOwned::to_owned)
              .unwrap_or_else(|| std::iter::once(0..line.len()).collect())
          }
          // No soft wrap: one display row per logical line.
          None => std::iter::once(0..line.len()).collect(),
        };
        (line, wrapped_ranges)
      } else {
        let line = display_text
          .slice(visible_line.byte_range.start..visible_line.byte_range.end)
          .to_string();
        let wrapped_ranges = wrapper
          .line(row)
          .map(|line_item| {
            line_item.wrapped_lines[visible_line.wrap_range.clone()]
              .iter()
              .map(|range| {
                range.start.saturating_sub(slice_start_offset)
                  ..range.end.saturating_sub(slice_start_offset)
              })
              .collect::<Vec<_>>()
          })
          .unwrap_or_else(|| {
            std::iter::once(0..slice_end_offset.saturating_sub(slice_start_offset)).collect()
          });
        (line, wrapped_ranges)
      };

      let full_line_runs = runs_for_range(runs, visible_offset, &(0..line.len()));
      let mut full_line_runs = if bg_segments.is_empty() {
        full_line_runs
      } else {
        split_runs_by_bg_segments(visible_line.byte_range.start, &full_line_runs, bg_segments)
      };

      if let Some(hit) = current_match.filter(|hit| hit.overlaps(visible_line)) {
        // The editor normally paints backgrounds as paths. Only the current
        // match uses GPUI's run background so it follows the exact glyphs
        // across wrap boundaries and stays above document and diff washes.
        for run in &mut full_line_runs {
          run.background_color = None;
        }
        style_run_range(
          &mut full_line_runs,
          visible_line.byte_range.start,
          hit.range,
          |run| {
            run.color = hit.foreground;
            run.background_color = Some(hit.background);
          },
        );
      }

      let shaped_full_line =
        window
          .text_system()
          .shape_line(line.into(), font_size, &full_line_runs, None);
      let mut wrapped_lines = SmallVec::with_capacity(wrapped_ranges.len());
      let mut remaining = shaped_full_line;
      let mut last_end = 0;
      for range in &wrapped_ranges {
        let split_at = range.end.saturating_sub(last_end);
        if split_at >= remaining.len() || remaining.len() == 0 {
          wrapped_lines.push(remaining);
          remaining = ShapedLine::default();
          break;
        }
        let (left, right) = remaining.split_at(split_at);
        wrapped_lines.push(left);
        remaining = right;
        last_end = range.end;
      }
      if remaining.len() > 0 {
        wrapped_lines.push(remaining);
      }

      lines.push(
        LineLayout::new()
          .visible_slice(
            display_text.slice_line(row).len(),
            slice_start_offset,
            wrapped_lines,
          )
          .with_whitespaces(whitespace_indicators.clone()),
      );
    }

    lines
  }

  /// Measure how many masked characters (`*`) fit into one wrapped row for the
  /// given font and width. All masked characters share the same glyph advance,
  /// so a single probe line is enough to derive the interval arithmetically;
  /// the probe length is returned when even the probe fits, which only happens
  /// for sub-pixel glyph advances.
  fn masked_wrap_chunk(
    font: &Font, font_size: Pixels, wrap_width: Pixels, window: &mut Window,
  ) -> usize {
    // Generous probe length: one character per pixel plus slack.
    let probe_len = (f32::from(wrap_width).ceil() as usize).saturating_add(1);
    let probe = "*".repeat(probe_len);
    let mut wrapper = window.text_system().line_wrapper(font.clone(), font_size);
    wrapper
      .wrap_line(
        &[LineFragment::Text { text: &probe }],
        wrap_width,
        IndentAdjustment::SameIndent,
      )
      .next()
      .map(|boundary| boundary.ix.max(1))
      .unwrap_or(probe_len)
  }

  fn highlight_lines(
    &self, _visible_range: &Range<usize>, visible_byte_range: Range<usize>,
    highlight_theme: &HighlightTheme, cx: &App,
  ) -> Option<Vec<(Range<usize>, HighlightStyle)>> {
    let state = self.state.read(cx);
    let snapshot = state.current_backend_snapshot()?;
    let diagnostics = &state.diagnostics;
    let highlighter = state.highlighter.as_ref()?;

    let mut styles = highlighter
      .highlight_range(
        snapshot.as_ref(),
        visible_byte_range.start as u64..visible_byte_range.end as u64,
        highlight_theme,
      )
      .into_iter()
      .map(|(range, style)| (range.start as usize..range.end as usize, style))
      .collect::<Vec<_>>();

    let diagnostic_styles =
      diagnostics.styles_for_range(&visible_byte_range, &highlight_theme.style.status, cx);
    if let Some(hover_style) = self.layout_hover_definition(cx) {
      styles.push(hover_style);
    }
    styles = gpui::combine_highlights(diagnostic_styles, styles).collect();
    Some(styles)
  }

  /// Highlights visible lines one row at a time, choosing the theme that
  /// matches each row's semantic decoration. Only used when a backend reports
  /// line decorations; an undecorated editor keeps the single whole-range
  /// call in [`Self::highlight_lines`].
  fn highlight_lines_decorated(
    &self, visible_lines: &[VisibleLine], decorations: &[Option<EditorLineDecoration>],
    highlight_theme: &HighlightTheme, added_theme: Option<&HighlightTheme>,
    removed_theme: Option<&HighlightTheme>, cx: &App,
  ) -> Option<Vec<RowHighlightStyles>> {
    let state = self.state.read(cx);
    let snapshot = state.current_backend_snapshot()?;
    let diagnostics = &state.diagnostics;
    let highlighter = state.highlighter.as_ref()?;

    let mut per_line = Vec::with_capacity(visible_lines.len());
    for (line, decoration) in visible_lines.iter().zip(decorations) {
      let range = line.byte_range.clone();
      if range.is_empty() {
        per_line.push(Vec::new());
        continue;
      }
      let theme = match decoration.as_ref().map(|decoration| decoration.kind) {
        Some(EditorLineDecorationKind::Added) => added_theme.unwrap_or(highlight_theme),
        Some(EditorLineDecorationKind::Removed) => removed_theme.unwrap_or(highlight_theme),
        Some(EditorLineDecorationKind::Hunk) | None => highlight_theme,
      };
      let mut styles: RowHighlightStyles = highlighter
        .highlight_range(
          snapshot.as_ref(),
          range.start as u64..range.end as u64,
          theme,
        )
        .into_iter()
        .map(|(range, style)| (range.start as usize..range.end as usize, style))
        .collect();
      let diagnostic_styles = diagnostics.styles_for_range(&range, &theme.style.status, cx);
      if let Some(hover_style) = self.layout_hover_definition(cx)
        && hover_style.0.start >= range.start
        && hover_style.0.end <= range.end
      {
        styles.push(hover_style);
      }
      per_line.push(gpui::combine_highlights(diagnostic_styles, styles).collect());
    }
    Some(per_line)
  }

  /// Lays out the in-line emphasis ranges of decorated lines as painted paths,
  /// relative to the same geometry as selections.
  fn layout_line_emphasis(
    line_decorations: &[Option<EditorLineDecoration>], last_layout: &LastLayout,
    bounds: &Bounds<Pixels>,
  ) -> Vec<(Path, EditorLineDecorationKind)> {
    let mut paths = Vec::new();
    for (ix, decoration) in line_decorations.iter().enumerate() {
      let Some(decoration) = decoration else {
        continue;
      };
      if decoration.emphasis.is_empty() {
        continue;
      }
      let Some(visible_line) = last_layout.visible_lines.get(ix) else {
        continue;
      };
      for range in &decoration.emphasis {
        let absolute =
          visible_line.line_start_offset + range.start..visible_line.line_start_offset + range.end;
        if let Some(path) = Self::layout_match_range(absolute, last_layout, bounds) {
          paths.push((path, decoration.kind));
        }
      }
    }
    paths
  }
}

impl Element for ViewportElement {
  type RequestLayoutState = ();
  type PrepaintState = PrepaintState;

  fn id(&self) -> Option<ElementId> {
    None
  }

  fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
    None
  }

  fn request_layout(
    &mut self, _id: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>,
    window: &mut Window, cx: &mut App,
  ) -> (LayoutId, Self::RequestLayoutState) {
    let state = self.state.read(cx);
    let line_height = window.line_height();

    let mut style = Style::default();
    style.size.width = relative(1.).into();
    style.flex_grow = 1.0;
    style.size.height = relative(1.).into();
    if let Some((min_rows, max_rows)) = state.auto_grow {
      let rows = max_rows.max(min_rows).min(state.rows);
      style.min_size.height = (rows * line_height).into();
    } else {
      style.min_size.height = line_height.into();
    }

    (window.request_layout(style, [], cx), ())
  }

  fn prepaint(
    &mut self, id: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>,
    bounds: Bounds<Pixels>, _request_layout: &mut Self::RequestLayoutState, window: &mut Window,
    cx: &mut App,
  ) -> Self::PrepaintState {
    let style = window.text_style();
    let text_size = style.font_size.to_pixels(window.rem_size());
    let font = style.font();
    let invisible_color = cx.theme().border;
    let (line_number_width, whitespace_indicators) = self.state.update(cx, |state, _| {
      (
        state.cached_line_number_width(font.clone(), text_size, window),
        state.cached_whitespace_indicators(font.clone(), text_size, invisible_color, window),
      )
    });
    let line_height = window.line_height();
    // Width available to the text itself: the viewport minus the line-number
    // gutter. In no-wrap mode this is only the visible window onto wider
    // content, so it is passed to the wrap sync as the viewport width.
    let viewport_width = (bounds.size.width - line_number_width).max(px(1.0));
    // A disabled mirror can be a different width. Keep its wrap points local
    // so it never reflows the active editor or moves its scroll position.
    let passive_wrapper = if self.interactive {
      self.state.update(cx, |state, cx| {
        state.sync_wrap_metrics_for_view(viewport_width, window, cx);
        state.clamp_top_row(line_height);
        state.maintain_follow_output(line_height, cx);
      });
      None
    } else {
      let wrapper = window.use_state(cx, |_, _| TextWrapper::default());
      let state = self.state.read(cx);
      let text = state.text.clone();
      let width = state.wrap_width_for(viewport_width);
      wrapper.update(cx, |wrapper, cx| {
        wrapper.sync(&text, font.clone(), text_size, width, window, cx);
      });
      Some(wrapper)
    };

    let state = self.state.read(cx);
    let wrapper = passive_wrapper
      .as_ref()
      .map_or(&state.text_wrapper, |wrapper| wrapper.read(cx));
    let visible_layout = self.visible_layout(state, wrapper, bounds.size.height, line_height);
    let visible_range = visible_layout.logical_range;
    let visible_start_offset = visible_layout.byte_range.start;
    let visible_end_offset = visible_layout.byte_range.end;
    // Semantic line decorations come from the backend snapshot, one entry per
    // visible logical row (parallel to `visible_lines`).
    let snapshot_for_decorations = state.current_backend_snapshot();
    let line_decorations: Vec<Option<EditorLineDecoration>> = visible_layout
      .lines
      .iter()
      .map(|line| {
        snapshot_for_decorations
          .as_ref()
          .and_then(|snapshot| snapshot.line_decoration(line.row as u64))
      })
      .collect();
    let line_boundaries: Vec<Option<EditorLineDecorationKind>> = visible_layout
      .lines
      .iter()
      .map(|line| {
        snapshot_for_decorations
          .as_ref()
          .and_then(|snapshot| snapshot.line_boundary_above(line.row as u64))
      })
      .collect();
    let trailing_boundary = visible_layout.lines.last().and_then(|line| {
      snapshot_for_decorations
        .as_ref()
        .and_then(|snapshot| snapshot.line_boundary_above(line.row as u64 + 1))
    });
    let has_decorations = line_decorations.iter().any(Option::is_some);
    let uses_added = line_decorations
      .iter()
      .flatten()
      .any(|decoration| matches!(decoration.kind, EditorLineDecorationKind::Added));
    let uses_removed = line_decorations
      .iter()
      .flatten()
      .any(|decoration| matches!(decoration.kind, EditorLineDecorationKind::Removed));
    // Share one Rc between the cached content rebuild and the final layout
    // instead of cloning the visible-line Vec twice.
    let visible_lines = Rc::new(visible_layout.lines);

    let is_text_empty = state.text.len() == 0;
    let ime_marked_range = state.ime_marked_range.filter(|_| self.interactive);
    let (display_text, text_color) = if is_text_empty {
      (
        Rope::from(self.placeholder.as_str()),
        cx.theme().muted_foreground,
      )
    } else if state.masked {
      (state.masked_text(), cx.theme().foreground)
    } else {
      (state.text.clone(), cx.theme().foreground)
    };

    let text_style = window.text_style();
    // The wrap width the text wrapper was built with; `None` disables soft
    // wrap, which makes `layout_lines` keep one display row per logical line.
    let wrap_width = state.wrap_width_for(viewport_width);

    let document_colors = state
      .lsp
      .document_colors_for_range(&display_text, &visible_range);
    // A document colour is painted as a translucent wash over the page, so the
    // colour the reader actually sees is the composite, not the swatch. The
    // text ink has to be solved against that composite; solving against the
    // raw swatch picks ink for a colour that is never on screen.
    let document_color_backdrops = document_colors
      .iter()
      .map(|(range, color)| {
        (
          range.clone(),
          cx.theme()
            .background
            .with_overlay(color.opacity(DOCUMENT_COLOR_ALPHA)),
        )
      })
      .collect::<Vec<_>>();

    let (hover_symbol_range, _) = state.hover_definition.cache_key();
    let hover_locations_revision = state.hover_locations_revision;
    let document_colors_revision = state.document_colors_revision;
    let matcher = state
      .search_panel
      .as_ref()
      .filter(|_| self.interactive)
      .and_then(|panel| panel.read(cx).matcher());
    let search_matched_ranges_revision =
      matcher.map_or(0, |matcher| matcher.matched_ranges_revision());
    let current_match_ix = matcher.map(|matcher| matcher.current_match_ix);
    let current_match = matcher
      .and_then(|matcher| matcher.matched_ranges.get(matcher.current_match_ix))
      .map(|range| CurrentSearchMatch {
        range: range.clone().into(),
        background: cx.theme().warning,
        foreground: cx.theme().warning_foreground,
      });
    let text_align = state.text_align;
    let line_number_enabled = state.line_number;
    // Horizontal offset: always zero while soft wrap is on. In no-wrap mode
    // the real bound is the content width, which is only known once the lines
    // are shaped — so this is clamped again after `compute_content` below.
    let scroll_x = if wrap_width.is_some() {
      px(0.)
    } else {
      state.scroll_x.max(px(0.))
    };
    let cursor_row = {
      let cursor = state.cursor();
      state.text.offset_to_point(cursor).row
    };
    // The gutter tint is part of the same choice as the band: both say "this is
    // the caret's line", so one flag turns both off.
    let highlight_active_line = state.highlight_active_line;
    let text_style_key = ContentTextStyleKey::new(&text_style, text_size);
    // Theme revision and the derived highlight theme: the revision invalidates
    // the cached content on any palette change, including a theme replacement.
    let theme_revision = cx.theme().palette_id();
    let diff_palette = DiffPalette::new(cx.theme());
    let highlight_theme = HighlightTheme::from_theme(cx.theme());
    let added_theme = uses_added.then(|| {
      HighlightTheme::from_theme_on_surface(
        cx.theme(),
        diff_palette.emphasis(EditorLineDecorationKind::Added),
      )
    });
    let removed_theme = uses_removed.then(|| {
      HighlightTheme::from_theme_on_surface(
        cx.theme(),
        diff_palette.emphasis(EditorLineDecorationKind::Removed),
      )
    });
    let content_key = ContentCacheKey {
      top_row: visible_layout.top_row,
      visible_range_offset: visible_start_offset..visible_end_offset,
      text_revision: state.text_revision,
      selected_range: state.selected_range,
      selection_reversed: state.selection_reversed,
      ime_marked_range,
      masked: state.masked,
      line_number: line_number_enabled,
      highlight_active_line: state.highlight_active_line,
      soft_wrap: wrap_width.is_some(),
      text_style: text_style_key,
      hover_symbol_range,
      hover_locations_revision,
      document_colors_revision,
      search_matched_ranges_revision,
      current_match_ix,
      highlighter_revision: state.highlighter_revision,
      theme_revision,
    };
    let run = TextRun {
      len: display_text.len(),
      font: style.font(),
      color: text_color,
      background_color: None,
      underline: None,
      strikethrough: None,
    };
    let marked_run = TextRun {
      len: 0,
      font: style.font(),
      color: text_color,
      background_color: None,
      underline: Some(UnderlineStyle {
        thickness: px(1.),
        color: Some(text_color),
        wavy: false,
      }),
      strikethrough: None,
    };

    let compute_content = |window: &mut Window, highlight_theme: &HighlightTheme| -> Content {
      let highlight_styles = (!has_decorations)
        .then(|| {
          self.highlight_lines(
            &visible_range,
            visible_start_offset..visible_end_offset,
            highlight_theme,
            cx,
          )
        })
        .flatten();
      let runs = if !is_text_empty {
        if has_decorations {
          let line_styles = self.highlight_lines_decorated(
            &visible_lines,
            &line_decorations,
            highlight_theme,
            added_theme.as_deref(),
            removed_theme.as_deref(),
            cx,
          );
          build_decorated_runs(DecoratedRunsParams {
            visible_lines: &visible_lines,
            decorations: &line_decorations,
            line_styles: line_styles.as_deref(),
            visible_start: visible_start_offset,
            visible_end: visible_end_offset,
            base_style: &text_style,
            default_color: text_color,
            palette: diff_palette,
            ime_marked_range,
            ime_underline: marked_run.underline,
          })
        } else if let Some(highlight_styles) = highlight_styles {
          let mut runs = vec![];
          for (range, style) in highlight_styles {
            let mut run = text_style.clone().highlight(style).to_run(range.len());
            if let Some(ime_marked_range) = &ime_marked_range
              && range.start >= ime_marked_range.start
              && range.end <= ime_marked_range.end
            {
              run.color = marked_run.color;
              run.strikethrough = marked_run.strikethrough;
              run.underline = marked_run.underline;
            }
            runs.push(run);
          }
          runs.into_iter().filter(|run| run.len > 0).collect()
        } else {
          vec![run.clone()]
        }
      } else if let Some(ime_marked_range) = &ime_marked_range {
        vec![
          TextRun {
            len: ime_marked_range.start,
            ..run.clone()
          },
          TextRun {
            len: ime_marked_range.end - ime_marked_range.start,
            underline: marked_run.underline,
            ..run.clone()
          },
          TextRun {
            len: display_text.len() - ime_marked_range.end,
            ..run.clone()
          },
        ]
        .into_iter()
        .filter(|run| run.len > 0)
        .collect()
      } else {
        vec![run.clone()]
      };

      let mut content_last_layout = LastLayout {
        visible_range: visible_range.clone(),
        visible_top: px(0.),
        visible_range_offset: visible_start_offset..visible_end_offset,
        line_height,
        wrap_width,
        scroll_x,
        visible_content_width: viewport_width,
        line_number_width,
        lines: Rc::new(vec![]),
        visible_lines: Rc::clone(&visible_lines),
        cursor_bounds: None,
        text_align,
        content_width: viewport_width,
      };
      let lines = Self::layout_lines(
        state,
        wrapper,
        LayoutLinesParams {
          display_text: &display_text,
          last_layout: &content_last_layout,
          font: font.clone(),
          font_size: text_size,
          runs: &runs,
          bg_segments: &document_color_backdrops,
          current_match,
          whitespace_indicators,
        },
        window,
      );
      content_last_layout.lines = Rc::new(lines);
      // Widest line among the shaped (visible) rows: with soft wrap on this
      // never exceeds the viewport, with it off it is the scroll extent.
      content_last_layout.visible_content_width = content_last_layout
        .lines
        .iter()
        .map(|line| line.longest_width)
        .fold(viewport_width, Pixels::max);

      let current_row = content_last_layout
        .visible_lines
        .iter()
        .find(|line| line.row == cursor_row)
        .map(|_| cursor_row);

      let (line_numbers, line_markers) = if line_number_enabled {
        let mut line_numbers = vec![];
        let mut line_markers = vec![];
        for (ix, line) in content_last_layout.lines.iter().enumerate() {
          let row = content_last_layout.visible_lines[ix].row;
          let line_number_text = self.state.read(cx).line_number_text_for_row(row as u64);
          let line_no: SharedString = line_number_text.into();
          let line_no_len = line_no.len();
          let decoration_kind = line_decorations
            .get(ix)
            .and_then(Option::as_ref)
            .map(|decoration| decoration.kind);
          // Decorated rows need their own ink over the line wash.
          let color = if highlight_active_line && current_row == Some(row) {
            cx.theme().foreground
          } else {
            match decoration_kind {
              Some(kind) => diff_palette.foreground(kind),
              None => cx.theme().muted_foreground,
            }
          };
          let runs = vec![TextRun {
            len: line_no_len,
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
          }];
          let mut sub_lines: SmallVec<[ShapedLine; 1]> = SmallVec::new();
          sub_lines.push(
            window
              .text_system()
              .shape_line(line_no, text_size, &runs, None),
          );
          for _ in 0..line.wrapped_lines.len().saturating_sub(1) {
            sub_lines.push(ShapedLine::default());
          }
          line_numbers.push(sub_lines);

          // The diff marker is its own gutter element, at the start of the
          // gutter; the line number stays at the end. Keeping it out of the
          // line-number string means it can never leak into copied text or
          // into the number's own alignment.
          let marker = match decoration_kind {
            Some(EditorLineDecorationKind::Added) => Some("+"),
            Some(EditorLineDecorationKind::Removed) => Some("-"),
            Some(EditorLineDecorationKind::Hunk) | None => None,
          }
          .map(|marker| {
            let len = marker.len();
            window.text_system().shape_line(
              SharedString::from(marker),
              text_size,
              &[TextRun {
                len,
                font: style.font(),
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
              }],
              None,
            )
          });
          line_markers.push(marker);
        }
        (Some(line_numbers), Some(line_markers))
      } else {
        (None, None)
      };

      Content {
        lines: (*content_last_layout.lines).clone(),
        line_numbers,
        line_markers,
        current_row,
        visible_content_width: content_last_layout.visible_content_width,
      }
    };

    let content = if let Some(id) = id {
      window.with_element_state(id, |cache: Option<ContentCache>, window| {
        if let Some(cache) = cache
          && cache.key == content_key
        {
          return (cache.content.clone(), cache);
        }
        let content = compute_content(window, &highlight_theme);
        (
          content.clone(),
          ContentCache {
            key: content_key,
            content,
          },
        )
      })
    } else {
      compute_content(window, &highlight_theme)
    };

    // Clamp against the width measured by this frame's shaping, so a scroll
    // requested right after switching wrap modes is not dropped.
    let scroll_x = if wrap_width.is_some() {
      px(0.)
    } else {
      viewport::clamp_scroll_x(scroll_x, content.visible_content_width, viewport_width)
    };

    let mut last_layout = LastLayout {
      visible_range: visible_range.clone(),
      visible_top: px(0.),
      visible_range_offset: visible_start_offset..visible_end_offset,
      line_height,
      wrap_width,
      scroll_x,
      visible_content_width: content.visible_content_width,
      line_number_width,
      lines: Rc::new(content.lines),
      visible_lines: Rc::clone(&visible_lines),
      cursor_bounds: None,
      text_align,
      content_width: viewport_width,
    };

    let other_match_paths = Self::layout_other_search_matches(matcher, &last_layout, &bounds);
    let (selection_path, hover_highlight_path, hover_definition_hitbox) = if self.interactive {
      last_layout.cursor_bounds = self.layout_cursor(&last_layout, bounds, window, cx).0;
      (
        self.layout_selections(&last_layout, &bounds, window, cx),
        self.layout_hover_highlight(&last_layout, &bounds, cx),
        self.layout_hover_definition_hitbox(self.state.read(cx), window, cx),
      )
    } else {
      (None, None, None)
    };
    let document_color_paths = self.layout_document_colors(&document_colors, &last_layout, &bounds);
    let line_emphasis_paths = Self::layout_line_emphasis(&line_decorations, &last_layout, &bounds);

    let state = self.state.read(cx);
    let (indent_guides_path, active_indent_guide_path) =
      self.layout_indent_guides(state, &bounds, &last_layout, &text_style, window);

    PrepaintState {
      last_layout,
      line_numbers: content.line_numbers,
      line_markers: content.line_markers,
      current_row: content.current_row,
      highlight_active_line: state.highlight_active_line,
      selection_path,
      hover_highlight_path,
      other_match_paths,
      current_match,
      document_color_paths,
      line_decorations,
      line_boundaries,
      trailing_boundary,
      line_emphasis_paths,
      hover_definition_hitbox,
      indent_guides_path,
      active_indent_guide_path,
      bounds,
    }
  }

  fn paint(
    &mut self, _id: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>,
    input_bounds: Bounds<Pixels>, _request_layout: &mut Self::RequestLayoutState,
    prepaint: &mut Self::PrepaintState, window: &mut Window, cx: &mut App,
  ) {
    let state_for_caret = self.state.read(cx);
    let focus_handle = state_for_caret.focus_handle.clone();
    let show_cursor = state_for_caret.show_cursor(window, cx);
    let caret_opacity = state_for_caret.caret_opacity(cx);
    let line_number_width = prepaint.last_layout.line_number_width;
    let focused = self.interactive && focus_handle.is_focused(window);
    let bounds = prepaint.bounds;

    if focused {
      window.handle_input(
        &focus_handle,
        ElementInputHandler::new(bounds, self.state.clone()),
        cx,
      );
    }

    // Text (and everything anchored to it) is clipped to the area right of the
    // line-number gutter, so in no-wrap mode a line scrolled to the left slides
    // under the gutter instead of over it. The caret is inside this mask too:
    // it is part of the text, so scrolling left has to take it under the gutter
    // as well, or it draws on top of the line numbers.
    let text_mask = text_mask(input_bounds, line_number_width);

    window.with_content_mask(
      Some(ContentMask {
        bounds: input_bounds,
      }),
      |window| {
        let line_height = window.line_height();
        let origin = bounds.origin;
        let active_line = prepaint.highlight_active_line.then_some(cx.theme().muted);
        let palette = DiffPalette::new(cx.theme());

        // Semantic line decorations paint first: the row wash sits under the
        // active-line band and under the text. The convergent boundary of a
        // one-sided split change is a hairline between rows, so it never takes
        // layout height.
        if prepaint.line_decorations.iter().any(Option::is_some)
          || prepaint.line_boundaries.iter().any(Option::is_some)
          || prepaint.trailing_boundary.is_some()
        {
          let hairline = px(crate::border::HAIRLINE);
          let mut offset_y = prepaint.last_layout.visible_top;
          let paint_boundary = |window: &mut Window, kind: EditorLineDecorationKind, y: Pixels| {
            window.paint_quad(fill(
              Bounds::new(
                point(input_bounds.origin.x, y - hairline / 2.),
                size(input_bounds.size.width, hairline),
              ),
              palette.emphasis(kind),
            ));
          };
          for ((line, decoration), boundary) in prepaint
            .last_layout
            .lines
            .iter()
            .zip(prepaint.line_decorations.iter())
            .zip(prepaint.line_boundaries.iter())
          {
            let height = line.size(line_height).height;
            if let Some(decoration) = decoration {
              let background = if decoration.line_emphasis {
                palette.emphasis(decoration.kind)
              } else {
                palette.background(decoration.kind)
              };
              window.paint_quad(fill(
                Bounds::new(
                  point(input_bounds.origin.x, origin.y + offset_y),
                  size(bounds.size.width, height),
                ),
                background,
              ));
            }
            if let Some(kind) = boundary {
              paint_boundary(window, *kind, origin.y + offset_y);
            }
            offset_y += height;
          }
          if let Some(kind) = prepaint.trailing_boundary {
            paint_boundary(window, kind, origin.y + offset_y);
          }
        }

        // The band spans the whole row, gutter included, and does not depend on
        // the gutter being drawn: a state with line numbers off still marks its
        // caret line.
        if let Some(bg_color) = active_line {
          let mut offset_y = prepaint.last_layout.visible_top;
          for (line, visible_line) in prepaint
            .last_layout
            .lines
            .iter()
            .zip(prepaint.last_layout.visible_lines.iter())
          {
            let height = line.size(line_height).height;
            if prepaint.current_row == Some(visible_line.row) {
              window.paint_quad(fill(
                Bounds::new(
                  point(input_bounds.origin.x, origin.y + offset_y),
                  size(bounds.size.width, height),
                ),
                bg_color,
              ));
            }
            offset_y += height;
          }
        }

        let mut offset_y = prepaint.last_layout.visible_top;
        if let Some(line_numbers) = prepaint.line_numbers.as_ref() {
          for lines in line_numbers.iter() {
            offset_y += line_height * lines.len() as f32;
          }
        }

        let caret_bounds = prepaint.last_layout.cursor_bounds;
        window.with_content_mask(Some(ContentMask { bounds: text_mask }), |window| {
          if let Some(path) = prepaint.selection_path.take() {
            window.paint_path(path, cx.theme().selection);
          }
          if let Some(path) = prepaint.hover_highlight_path.take() {
            window.paint_path(path, cx.theme().selection.opacity(0.35));
          }
          for path in prepaint.other_match_paths.drain(..) {
            window.paint_path(path, cx.theme().warning.opacity(0.35));
          }
          for (path, color) in prepaint.document_color_paths.drain(..) {
            window.paint_path(path, color.opacity(DOCUMENT_COLOR_ALPHA));
          }
          for (path, kind) in prepaint.line_emphasis_paths.drain(..) {
            window.paint_path(path, palette.emphasis(kind));
          }
          if let Some(path) = prepaint.indent_guides_path.take() {
            window.paint_path(path, cx.theme().foreground.opacity(0.2));
          }
          if let Some(path) = prepaint.active_indent_guide_path.take() {
            window.paint_path(path, cx.theme().foreground.opacity(0.3));
          }

          let mut offset_y = prepaint.last_layout.visible_top;
          // The gutter is painted over the text, so the text scrolls beneath
          // it: in no-wrap mode it slides left by the horizontal offset while
          // the line numbers stay pinned.
          let text_origin_x =
            origin.x + prepaint.last_layout.line_number_width - prepaint.last_layout.scroll_x;
          for (ix, line) in prepaint.last_layout.lines.iter().enumerate() {
            let p = point(text_origin_x, origin.y + offset_y);
            if prepaint
              .current_match
              .is_some_and(|hit| hit.overlaps(&prepaint.last_layout.visible_lines[ix]))
            {
              for (wrap_ix, wrapped) in line.wrapped_lines.iter().enumerate() {
                _ = wrapped.paint_background(
                  p + point(px(0.), wrap_ix * line_height),
                  line_height,
                  TextAlign::Left,
                  None,
                  window,
                  cx,
                );
              }
            }
            line.paint(p, line_height, window, cx);

            offset_y += line.size(line_height).height;
          }

          // The caret belongs to the text, not to the chrome: inside the same
          // mask, so scrolling left slides it under the gutter instead of
          // drawing it on top of the line numbers.
          if focused
            && show_cursor
            && let Some(cursor_bounds) = caret_bounds
          {
            paint_caret(window, cursor_bounds, cx.theme().caret, caret_opacity);
          }
        });

        if let Some(line_numbers) = prepaint.line_numbers.as_ref() {
          let rem_size = window.rem_size();
          let text_gap = LINE_NUMBER_TEXT_GAP.to_pixels(rem_size);
          let gutter_right_padding = LINE_NUMBER_GUTTER_RIGHT_PADDING.to_pixels(rem_size);
          let left_margin = LINE_NUMBER_LEFT_MARGIN.to_pixels(rem_size);
          let gutter_width = (prepaint.last_layout.line_number_width - text_gap).max(px(0.));
          let mut offset_y = prepaint.last_layout.visible_top;

          for (ix, lines) in line_numbers.iter().enumerate() {
            let row = prepaint.last_layout.visible_lines[ix].row;
            let row_bg_origin = point(input_bounds.origin.x, origin.y + offset_y);
            let is_active = prepaint.current_row == Some(row);

            let height = line_height * lines.len() as f32;
            if is_active && let Some(bg_color) = active_line {
              window.paint_quad(fill(
                Bounds::new(row_bg_origin, size(gutter_width, height)),
                bg_color,
              ));
            }

            if let Some(Some(marker)) = prepaint
              .line_markers
              .as_ref()
              .and_then(|markers| markers.get(ix))
            {
              let p = point(input_bounds.origin.x + left_margin, origin.y + offset_y);
              _ = marker.paint(p, line_height, TextAlign::Left, None, window, cx);
            }

            for line in lines {
              let line_x = (input_bounds.origin.x + prepaint.last_layout.line_number_width
                - text_gap
                - gutter_right_padding
                - line.width)
                .max(input_bounds.origin.x + left_margin);
              let p = point(line_x, origin.y + offset_y);
              _ = line.paint(p, line_height, TextAlign::Left, None, window, cx);
              offset_y += line_height;
            }
          }
        }
      },
    );

    // Only an interactive viewport owns hit testing and IME geometry.
    if !self.interactive {
      return;
    }
    self.state.update(cx, |state, _| {
      state.last_layout = Some(prepaint.last_layout.clone());
      state.last_bounds = Some(bounds);
      state.input_bounds = input_bounds;
      state.top_row = viewport::clamp_top_row(
        state.top_row,
        state.display_row_count(),
        viewport::viewport_rows(input_bounds.size.height, prepaint.last_layout.line_height),
      );
      // Only the *upper* bound comes from this frame's measurement: assigning
      // `last_layout.scroll_x` unconditionally would undo a scroll requested
      // after prepaint began (a drag-autoscroll tick or a wheel event), because
      // that value was computed from the offset as it stood when the frame
      // started.
      let content_width = prepaint.last_layout.visible_content_width;
      let viewport_width = prepaint.last_layout.content_width;
      // The extent only ever grows for a given content: it is measured from
      // the visible rows, which stop overflowing as the view scrolls right.
      // Reset when the content itself changed, otherwise a shorter document
      // would keep the old extent.
      if state.scroll_extent_revision != state.text_revision {
        state.scroll_extent_revision = state.text_revision;
        state.scroll_extent_x = content_width;
      } else {
        state.scroll_extent_x = state.scroll_extent_x.max(content_width);
      }
      let max = viewport::max_scroll_x(state.scroll_extent_x, viewport_width);
      let clamped = state.scroll_x.clamp(px(0.), max);
      if clamped != state.scroll_x {
        state.scroll_x = clamped;
        state.h_scrollbar_handle.sync(clamped, content_width);
      }
    });

    if let Some(hitbox) = prepaint.hover_definition_hitbox.as_ref() {
      window.set_cursor_style(gpui::CursorStyle::PointingHand, hitbox);
    }

    self.paint_mouse_listeners(window, cx);
  }
}

/// The area the text — and the caret that belongs to it — is clipped to.
///
/// Everything left of it is the line-number gutter, which is painted after the
/// text: in no-wrap mode a line scrolled left slides under the gutter rather
/// than over it, and the caret has to go with it.
fn text_mask(input_bounds: Bounds<Pixels>, line_number_width: Pixels) -> Bounds<Pixels> {
  Bounds::new(
    point(
      input_bounds.origin.x + line_number_width,
      input_bounds.origin.y,
    ),
    size(
      (input_bounds.size.width - line_number_width).max(px(0.)),
      input_bounds.size.height,
    ),
  )
}

/// The default glyph colour for a decorated line. Added/removed rows use the
/// foreground solved against their own wash; hunk headers use the muted text
/// tone; context rows keep the editor's normal text colour.
fn decorated_text_color(
  decoration: Option<&EditorLineDecoration>, palette: &DiffPalette, default: Hsla,
) -> Hsla {
  match decoration.map(|decoration| decoration.kind) {
    Some(kind) => palette.foreground(kind),
    None => default,
  }
}

/// Inputs for [`build_decorated_runs`].
struct DecoratedRunsParams<'a> {
  visible_lines: &'a [VisibleLine],
  decorations: &'a [Option<EditorLineDecoration>],
  line_styles: Option<&'a [RowHighlightStyles]>,
  visible_start: usize,
  visible_end: usize,
  base_style: &'a TextStyle,
  default_color: Hsla,
  palette: DiffPalette,
  ime_marked_range: Option<Selection>,
  ime_underline: Option<UnderlineStyle>,
}

/// Builds one contiguous run list for the visible range, applying each row's
/// decorated foreground to unstyled text and the row-specific syntax theme to
/// highlighted tokens.
fn build_decorated_runs(params: DecoratedRunsParams<'_>) -> Vec<TextRun> {
  let DecoratedRunsParams {
    visible_lines,
    decorations,
    line_styles,
    visible_start,
    visible_end,
    base_style,
    default_color,
    palette,
    ime_marked_range,
    ime_underline,
  } = params;
  let mut runs = Vec::new();
  let mut cursor = visible_start;

  let push_base = |runs: &mut Vec<TextRun>, len: usize, color: Hsla| {
    if len == 0 {
      return;
    }
    runs.push(TextRun {
      len,
      font: base_style.font(),
      color,
      background_color: base_style.background_color,
      underline: base_style.underline,
      strikethrough: base_style.strikethrough,
    });
  };

  for (ix, line) in visible_lines.iter().enumerate() {
    let line_start = line.byte_range.start.max(visible_start);
    let line_end = line.byte_range.end.min(visible_end);
    if line_start > cursor {
      push_base(&mut runs, line_start - cursor, default_color);
      cursor = line_start;
    }
    if line_end <= cursor {
      continue;
    }
    let decoration = decorations.get(ix).and_then(Option::as_ref);
    let row_color = decorated_text_color(decoration, &palette, default_color);
    let mut line_cursor = cursor;

    if let Some(styles) = line_styles.and_then(|all| all.get(ix)) {
      for (range, style) in styles {
        let start = range.start.max(line_start);
        let end = range.end.min(line_end);
        if start >= end {
          continue;
        }
        if start > line_cursor {
          push_base(&mut runs, start - line_cursor, row_color);
        }
        if start < line_cursor {
          continue;
        }
        let mut style_base = base_style.clone();
        style_base.color = row_color;
        let run = style_base.highlight(*style).to_run(end - start);
        if run.len > 0 {
          runs.push(run);
        }
        line_cursor = end;
      }
    }
    if line_cursor < line_end {
      push_base(&mut runs, line_end - line_cursor, row_color);
    }
    cursor = line_end;
  }
  if visible_end > cursor {
    push_base(&mut runs, visible_end - cursor, default_color);
  }

  if let (Some(ime), Some(underline)) = (ime_marked_range, ime_underline)
    && !ime.is_empty()
  {
    style_run_range(&mut runs, visible_start, ime, |run| {
      run.underline = Some(underline)
    });
  }
  runs
}

/// Split at absolute byte boundaries, preserving styles outside the range.
fn style_run_range(
  runs: &mut Vec<TextRun>, base_offset: usize, range: Selection, style: impl Fn(&mut TextRun),
) {
  let mark_start = range.start.saturating_sub(base_offset);
  let mark_end = range.end.saturating_sub(base_offset);
  let mut out = Vec::with_capacity(runs.len() + 2);
  let mut pos = 0;
  for run in runs.drain(..) {
    let start = pos;
    let end = pos + run.len;
    pos = end;
    if end <= mark_start || start >= mark_end {
      out.push(run);
      continue;
    }
    let before = mark_start.saturating_sub(start).min(run.len);
    if before > 0 {
      out.push(TextRun {
        len: before,
        ..run.clone()
      });
    }
    let marked = (end.min(mark_end)).saturating_sub(start.max(mark_start));
    if marked > 0 {
      let mut span = TextRun {
        len: marked,
        ..run.clone()
      };
      style(&mut span);
      out.push(span);
    }
    let after = run.len.saturating_sub(before + marked);
    if after > 0 {
      out.push(TextRun { len: after, ..run });
    }
  }
  *runs = out;
}

fn runs_for_range(runs: &[TextRun], line_offset: usize, range: &Range<usize>) -> Vec<TextRun> {
  let mut result = vec![];
  let range = (line_offset + range.start)..(line_offset + range.end);
  let mut cursor = 0;

  for run in runs {
    let run_start = cursor;
    let run_end = cursor + run.len;

    if run_end <= range.start {
      cursor = run_end;
      continue;
    }

    if run_start >= range.end {
      break;
    }

    let start = range.start.max(run_start) - run_start;
    let end = range.end.min(run_end) - run_start;
    let len = end - start;

    if len > 0 {
      result.push(TextRun { len, ..run.clone() });
    }

    cursor = run_end;
  }

  result
}

fn split_runs_by_bg_segments(
  start_offset: usize, runs: &[TextRun], bg_segments: &[(Range<usize>, Hsla)],
) -> Vec<TextRun> {
  let mut result = vec![];
  let mut cursor = start_offset;
  for run in runs {
    let mut run_start = cursor;
    let run_end = cursor + run.len;

    for (bg_range, bg_color) in bg_segments {
      if run_end <= bg_range.start || run_start >= bg_range.end {
        continue;
      }

      if run_start < bg_range.start {
        result.push(TextRun {
          len: bg_range.start - run_start,
          ..run.clone()
        });
      }

      let overlap_start = run_start.max(bg_range.start);
      let overlap_end = run_end.min(bg_range.end);
      // A document colour is an arbitrary swatch, so the ink over it has to be
      // solved rather than guessed: `contrasting_neutral` picks the end of the
      // tone scale that the swatch is furthest from. HSL's `l` is not a
      // lightness axis and must not be used as one.
      let text_color = crate::contrasting_neutral(*bg_color);

      let run_len = overlap_end.saturating_sub(overlap_start);
      if run_len > 0 {
        result.push(TextRun {
          len: run_len,
          color: text_color,
          ..run.clone()
        });
        cursor = bg_range.end;
        run_start = cursor;
      }
    }

    if run_end > cursor {
      result.push(TextRun {
        len: run_end - cursor,
        ..run.clone()
      });
    }

    cursor = run_end;
  }

  result
}
