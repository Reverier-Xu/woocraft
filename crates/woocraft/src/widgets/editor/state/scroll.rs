//! Viewport, scroll, wrapping and line-number metrics.
use super::*;

impl InputState {
  /// Total line count as u64, for ultra-large data sources.
  pub fn line_count_u64(&self) -> u64 {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_count())
      .unwrap_or(self.text.lines_len() as u64)
  }

  pub(crate) fn display_row_count(&self) -> usize {
    self.text_wrapper.len().max(1)
  }

  pub(crate) fn display_row_to_line_row(&self, display_row: usize) -> (usize, usize) {
    self
      .text_wrapper
      .display_row_to_line_row(display_row)
      .unwrap_or((0, 0))
  }

  pub(crate) fn viewport_rows(&self, line_height: Pixels) -> usize {
    viewport::viewport_rows(self.input_bounds.size.height, line_height)
  }

  pub(crate) fn clamp_top_row(&mut self, line_height: Pixels) {
    self.top_row = viewport::clamp_top_row(
      self.top_row,
      self.display_row_count(),
      self.viewport_rows(line_height),
    );
  }

  pub(crate) fn set_top_row(&mut self, row: usize, line_height: Pixels) -> bool {
    let viewport_rows = self.viewport_rows(line_height);
    let total_rows = self.display_row_count();
    let clamped = viewport::clamp_top_row(row, total_rows, viewport_rows);
    // Track whether the viewport rests at the end of the document; scrolling
    // back down re-arms follow-output, scrolling away suspends it.
    self.stuck_to_bottom = clamped >= viewport::max_top_row(total_rows, viewport_rows);
    if clamped == self.top_row {
      return false;
    }

    self.top_row = clamped;
    self.diagnostic_popover = None;
    true
  }

  /// Re-pin the viewport to the end of the document while
  /// [`Self::follow_output`] is armed and the user has not scrolled away.
  ///
  /// Called from prepaint, where the wrap metrics for this frame are fresh,
  /// so newly appended output keeps the tail visible even when the document
  /// grows by many rows between frames.
  pub(crate) fn maintain_follow_output(&mut self, line_height: Pixels, cx: &mut Context<Self>) {
    if !self.follow_output || !self.stuck_to_bottom {
      return;
    }

    let target = viewport::max_top_row(self.display_row_count(), self.viewport_rows(line_height));
    if self.top_row != target && self.set_top_row(target, line_height) {
      cx.notify();
    }
  }

  pub(crate) fn scroll_rows(&mut self, delta_rows: i64, line_height: Pixels) -> bool {
    let target_row = if delta_rows < 0 {
      self.top_row.saturating_sub((-delta_rows) as usize)
    } else {
      self.top_row.saturating_add(delta_rows as usize)
    };
    self.set_top_row(target_row, line_height)
  }

  /// Display line number text for row.
  pub fn line_number_text_for_row(&self, row: u64) -> String {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_number_text(row).to_string())
      .unwrap_or_else(|| format_u64(row.saturating_add(1)))
  }

  /// Largest line-number text sample used for gutter width measuring.
  pub fn max_line_number_text(&self) -> String {
    self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.max_line_number_text().to_string())
      .unwrap_or_else(|| format_u64(self.line_count_u64().max(1)))
  }

  pub(crate) fn cached_line_number_width(
    &mut self, font: Font, font_size: Pixels, window: &Window,
  ) -> Pixels {
    let enabled = self.line_number;
    let reserve_marker = enabled
      && self
        .current_backend_snapshot()
        .is_some_and(|snapshot| snapshot.has_line_decorations());
    let sample_text = if enabled {
      let sample = self.max_line_number_text();
      if sample.is_empty() {
        "1".to_string()
      } else {
        sample
      }
    } else {
      String::new()
    };

    if let Some(cache) = self.line_number_width_cache.as_ref()
      && cache.enabled == enabled
      && cache.sample_text == sample_text
      && cache.font.eq(&font)
      && cache.font_size == font_size
      && cache.reserve_marker == reserve_marker
    {
      return cache.width;
    }

    let width = if !enabled {
      px(0.)
    } else {
      let sample_line = window.text_system().shape_line(
        sample_text.clone().into(),
        font_size,
        &[gpui::TextRun {
          len: sample_text.len(),
          font: font.clone(),
          color: gpui::black(),
          background_color: None,
          underline: None,
          strikethrough: None,
        }],
        None,
      );
      // The marker column sits at the start of the gutter and the number at
      // the end, separated by a fixed gap. Its width is measured from the
      // real glyph so the two never overlap.
      let marker_width = if reserve_marker {
        let marker = window.text_system().shape_line(
          "+".into(),
          font_size,
          &[gpui::TextRun {
            len: 1,
            font: font.clone(),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
          }],
          None,
        );
        marker.width + px(8.)
      } else {
        px(0.)
      };

      sample_line.width + marker_width + px(24.) + px(8.) + px(16.)
    };

    self.line_number_width_cache = Some(LineNumberWidthCache {
      enabled,
      sample_text,
      font,
      font_size,
      reserve_marker,
      width,
    });

    width
  }

  pub(crate) fn cached_whitespace_indicators(
    &mut self, font: Font, text_size: Pixels, invisible_color: Hsla, window: &Window,
  ) -> Option<WhitespaceIndicators> {
    if !self.show_whitespaces {
      return None;
    }

    if let Some(cache) = self.whitespace_indicator_cache.as_ref()
      && cache.font.eq(&font)
      && cache.text_size == text_size
      && cache.invisible_color == invisible_color
    {
      return Some(cache.indicators.clone());
    }

    let space_font_size = text_size.half();
    let tab_font_size = text_size;

    let space_text = SharedString::new_static("\u{2022}");
    let space = window.text_system().shape_line(
      space_text.clone(),
      space_font_size,
      &[gpui::TextRun {
        len: space_text.len(),
        font: font.clone(),
        color: invisible_color,
        background_color: None,
        underline: None,
        strikethrough: None,
      }],
      None,
    );

    let tab_text = SharedString::new_static("\u{2192}");
    let tab = window.text_system().shape_line(
      tab_text.clone(),
      tab_font_size,
      &[gpui::TextRun {
        len: tab_text.len(),
        font: font.clone(),
        color: invisible_color,
        background_color: None,
        underline: None,
        strikethrough: None,
      }],
      None,
    );

    let indicators = WhitespaceIndicators { space, tab };
    self.whitespace_indicator_cache = Some(WhitespaceIndicatorCache {
      font,
      text_size,
      invisible_color,
      indicators: indicators.clone(),
    });

    Some(indicators)
  }

  /// Range for row in utf-8 bytes.
  pub fn row_range_u64(&self, row: u64) -> Option<Range<u64>> {
    if let Some(snapshot) = self.current_backend_snapshot() {
      return snapshot.line_range(row);
    }

    let row = (row as usize).min(self.text.lines_len().saturating_sub(1));
    let start = self.text.line_start_offset(row) as u64;
    let end = self.text.line_end_offset(row) as u64;
    Some(start..end)
  }

  /// Read text by utf-8 byte range.
  pub fn text_for_u64_range(&self, range: Range<u64>) -> Option<String> {
    if let Some(snapshot) = self.current_backend_snapshot() {
      return snapshot.text_for_range(range).map(|text| text.to_string());
    }

    let start = (range.start as usize).min(self.text.len());
    let end = (range.end as usize).min(self.text.len());
    Some(self.text.slice(start..end).to_string())
  }

  pub(crate) fn extend_context_menu_from_backend(
    &self, menu: crate::PopupMenu, state: &Entity<InputState>, window: &mut Window,
  ) -> crate::PopupMenu {
    if let Some(backend) = self.backend.as_ref() {
      return backend.extend_context_menu(menu, state, window);
    }

    menu
  }

  /// The wrap width handed to [`TextWrapper`] for the current mode.
  ///
  /// `None` disables soft wrap, which makes the editor scroll horizontally
  /// instead of folding long lines.
  pub(crate) fn wrap_width_for(&self, viewport_width: Pixels) -> Option<Pixels> {
    self.soft_wrap.then(|| viewport_width.max(px(1.0)))
  }

  pub(crate) fn sync_wrap_metrics_for_view(
    &mut self, viewport_width: Pixels, window: &Window, cx: &mut Context<Self>,
  ) {
    let style = window.text_style();
    let font = style.font();
    let font_size = style.font_size.to_pixels(window.rem_size());
    let wrap_width = self.wrap_width_for(viewport_width);
    if self
      .text_wrapper
      .sync(&self.text, font, font_size, wrap_width, window, cx)
    {
      // Wrap metrics (display row count, wrap positions) changed during
      // prepaint, after the scrollbar geometry was already computed in
      // `render`. Request another frame so the thumb and markers are laid out
      // from fresh values.
      cx.notify();
    }
  }

  /// Whether lines soft-wrap to the viewport width.
  pub fn is_soft_wrap(&self) -> bool {
    self.soft_wrap
  }

  /// Set whether lines soft-wrap to the viewport width.
  ///
  /// With soft wrap off, a long line keeps one display row and the viewport
  /// scrolls horizontally. The horizontal offset is reset so the text does not
  /// jump when the mode changes.
  pub fn set_soft_wrap(&mut self, soft_wrap: bool, _: &mut Window, cx: &mut Context<Self>) {
    if self.soft_wrap == soft_wrap {
      return;
    }

    self.soft_wrap = soft_wrap;
    self.scroll_x = px(0.);
    // The extent belongs to the previous mode's layout.
    self.scroll_extent_x = px(0.);
    cx.notify();
  }

  /// Set whether lines soft-wrap to the viewport width.
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn soft_wrap(mut self, soft_wrap: bool) -> Self {
    self.soft_wrap = soft_wrap;
    self
  }

  /// Toggle soft wrap (see [`Self::set_soft_wrap`]).
  pub(crate) fn on_action_toggle_soft_wrap(
    &mut self, _: &ToggleSoftWrap, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.set_soft_wrap(!self.soft_wrap, window, cx);
  }

  /// Whether the editor scrolls horizontally, i.e. soft wrap is off.
  pub fn is_no_wrap(&self) -> bool {
    !self.soft_wrap
  }

  /// The first visible display row (0-based).
  pub fn top_row(&self) -> usize {
    self.top_row
  }

  /// The line height used by the last laid-out frame, if any.
  pub fn line_height(&self) -> Option<Pixels> {
    self.last_layout.as_ref().map(|layout| layout.line_height)
  }

  /// Scroll so `row` is the first visible display row.
  ///
  /// Clamping uses the last laid-out line height; before the first frame the
  /// requested row is stored and clamped by the next prepaint.
  pub fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
    if let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) {
      if self.set_top_row(row, line_height) {
        cx.notify();
      }
    } else if self.top_row != row {
      self.top_row = row;
      cx.notify();
    }
  }

  /// Set no-wrap mode (soft wrap off, horizontal scrolling).
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn set_no_wrap(&mut self, no_wrap: bool, window: &mut Window, cx: &mut Context<Self>) {
    self.set_soft_wrap(!no_wrap, window, cx);
  }

  /// Set no-wrap mode (soft wrap off, horizontal scrolling).
  ///
  /// See [`Self::set_soft_wrap`].
  pub fn no_wrap(mut self, no_wrap: bool) -> Self {
    self.soft_wrap = !no_wrap;
    self
  }

  /// Whether the user may toggle soft wrap with the editor chord. On by
  /// default; a diff view turns it off so its aligned rows cannot be re-wrapped
  /// into different heights on the two sides.
  pub fn soft_wrap_toggle(mut self, toggle: bool) -> Self {
    self.soft_wrap_toggle = toggle;
    self
  }

  /// The current horizontal scroll offset, `0` being the start of the lines.
  pub fn scroll_x(&self) -> Pixels {
    self.scroll_x
  }

  /// The furthest the content can be scrolled horizontally.
  ///
  /// `0` while soft wrap is on, because every line then fits the viewport.
  pub fn max_scroll_x(&self) -> Pixels {
    let Some(last_layout) = self.last_layout.as_ref() else {
      return px(0.);
    };

    if last_layout.wrap_width.is_some() {
      return px(0.);
    }

    viewport::max_scroll_x(
      last_layout.visible_content_width,
      self.content_viewport_width(),
    )
  }

  /// Width of the text area, i.e. the viewport minus the line-number gutter.
  pub(super) fn content_viewport_width(&self) -> Pixels {
    let line_number_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_number_width)
      .unwrap_or(px(0.));
    (self.input_bounds.size.width - line_number_width).max(px(1.0))
  }

  /// Set the horizontal scroll offset, in pixels from the start of the lines.
  ///
  /// Negative values clamp to `0`. The upper bound is applied by the next
  /// layout pass, where the content width is freshly measured; clamping here
  /// would use the previous frame's metrics and drop a scroll made right after
  /// switching wrap modes.
  pub fn set_scroll_x(&mut self, scroll_x: Pixels, cx: &mut Context<Self>) {
    let scroll_x = scroll_x.max(px(0.));
    if scroll_x == self.scroll_x {
      return;
    }

    self.scroll_x = scroll_x;
    // Keep the shared scrollbar cell in step immediately: otherwise the next
    // frame would read the previous offset out of it and treat that as a drag,
    // pulling the view back.
    let content_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.visible_content_width)
      .unwrap_or(px(0.));
    self.h_scrollbar_handle.sync(scroll_x, content_width);
    self.diagnostic_popover = None;
    cx.notify();
  }

  /// Scroll horizontally by `delta` pixels.
  pub fn scroll_columns(&mut self, delta: Pixels, cx: &mut Context<Self>) {
    self.set_scroll_x(self.scroll_x + delta, cx);
  }

  /// Scroll the viewport so `x..x + width` (in content pixels) becomes
  /// visible, keeping a small margin at the edges.
  pub(crate) fn scroll_x_to_range(
    &mut self, x: Pixels, width: Pixels, margin: Pixels, cx: &mut Context<Self>,
  ) {
    if self.soft_wrap {
      return;
    }

    let viewport_width = self.content_viewport_width();
    let target = viewport::ensure_visible_x(self.scroll_x, x, width, viewport_width, margin);
    self.set_scroll_x(target, cx);
  }

  /// Find which line and sub-line the given offset belongs to, along with the
  /// position within that sub-line.
  ///
  /// The returned position is in window space relative to the text bounds, so
  /// it already accounts for the line-number gutter and the horizontal scroll
  /// offset.
  ///
  /// Returns:
  ///
  /// - The index of the line (zero-based) containing the offset.
  /// - The index of the sub-line (zero-based) within the line containing the
  ///   offset.
  /// - The position of the offset.
  pub(crate) fn line_and_position_for_offset(
    &self, offset: usize,
  ) -> (usize, usize, Option<Point<Pixels>>) {
    let Some(last_layout) = &self.last_layout else {
      return (0, 0, None);
    };
    let line_height = last_layout.line_height;

    let mut y_offset = last_layout.visible_top;
    for (line_index, (line, visible_line)) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
      .enumerate()
    {
      let local_offset = offset.saturating_sub(visible_line.line_start_offset);
      if let Some(pos) = line.position_for_index(local_offset, last_layout) {
        let sub_line_index = (pos.y / line_height) as usize;
        let adjusted_pos = point(
          pos.x + last_layout.line_number_width - last_layout.scroll_x,
          pos.y + y_offset,
        );
        return (line_index, sub_line_index, Some(adjusted_pos));
      }

      y_offset += line.size(line_height).height;
    }
    (0, 0, None)
  }
}
