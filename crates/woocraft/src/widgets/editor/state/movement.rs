//! Selection and cursor movement, word motion and UTF-16 helpers.
use super::*;

impl InputState {
  pub(crate) fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
    self.select_to(self.previous_boundary(self.cursor()), cx);
  }

  pub(crate) fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
    self.select_to(self.next_boundary(self.cursor()), cx);
  }

  pub(crate) fn select_up(&mut self, _: &SelectUp, window: &mut Window, cx: &mut Context<Self>) {
    if !self.multi_line {
      return;
    }
    self.select_vertical(-1, window, cx);
  }

  pub(crate) fn select_down(
    &mut self, _: &SelectDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.multi_line {
      return;
    }
    self.select_vertical(1, window, cx);
  }

  pub fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
    self.selected_range = (0..self.text.len()).into();
    self.emit_backend_action(EditorUserAction::Select {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
      reversed: self.selection_reversed,
    });
    cx.notify();
  }

  pub(crate) fn select_to_start(
    &mut self, _: &SelectToStart, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.select_to(0, cx);
  }

  pub(crate) fn select_to_end(&mut self, _: &SelectToEnd, _: &mut Window, cx: &mut Context<Self>) {
    let end = self.text.len();
    self.select_to(end, cx);
  }

  pub(crate) fn select_to_start_of_line(
    &mut self, _: &SelectToStartOfLine, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.start_of_line();
    self.select_to(offset, cx);
  }

  pub(crate) fn select_to_end_of_line(
    &mut self, _: &SelectToEndOfLine, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.end_of_line();
    self.select_to(offset, cx);
  }

  pub(crate) fn select_to_previous_word(
    &mut self, _: &SelectToPreviousWordStart, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.previous_start_of_word();
    self.select_to(offset, cx);
  }

  pub(crate) fn select_to_next_word(
    &mut self, _: &SelectToNextWordEnd, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.next_end_of_word();
    self.select_to(offset, cx);
  }

  /// Return the start offset of the previous word.
  ///
  /// Only a bounded window before the cursor is copied and scanned instead of
  /// the whole prefix. Word boundaries strictly inside the window match the
  /// full-text segmentation, so the window only grows when the candidate
  /// segment is truncated at its starting edge.
  pub(crate) fn previous_start_of_word(&mut self) -> usize {
    let offset = self.selected_range.start;
    let offset = self.offset_from_utf16(self.offset_to_utf16(offset));
    if offset == 0 {
      return 0;
    }

    let mut window_len = WORD_BOUND_SCAN_WINDOW.min(offset);
    loop {
      let window_start = self.text.clip_offset(offset - window_len, Bias::Left);
      let window = self.text.slice(window_start..offset).to_string();
      let found = UnicodeSegmentation::split_word_bound_indices(window.as_str())
        .rfind(|(_, s)| !s.trim_start().is_empty());

      // The result is exact unless it comes from the first (possibly
      // truncated) segment of a window that does not reach the text start.
      let is_exact = match found {
        Some((segment_start, _)) => segment_start > 0 || window_start == 0,
        // No word segment in the window: the answer can only lie before the
        // window unless the window already reaches the text start.
        None => window_start == 0,
      };

      if is_exact {
        return found.map(|(i, _)| window_start + i).unwrap_or(0);
      }

      // Grow the window (up to the whole prefix) and rescan.
      window_len = (window_len * 2).min(offset);
    }
  }

  /// Return the next end offset of the next word.
  ///
  /// Only a bounded window after the cursor is copied and scanned instead of
  /// the whole suffix. Word boundaries strictly inside the window match the
  /// full-text segmentation, so the window only grows when the candidate
  /// segment is truncated at its ending edge.
  pub(crate) fn next_end_of_word(&mut self) -> usize {
    let offset = self.cursor();
    let offset = self.offset_from_utf16(self.offset_to_utf16(offset));
    let text_len = self.text.len();
    if offset >= text_len {
      return text_len;
    }

    let mut window_len = WORD_BOUND_SCAN_WINDOW.min(text_len - offset);
    loop {
      let window_end = self.text.clip_offset(offset + window_len, Bias::Right);
      let window = self.text.slice(offset..window_end).to_string();
      let found = UnicodeSegmentation::split_word_bound_indices(window.as_str())
        .find(|(_, s)| !s.trim_start().is_empty());

      match found {
        // A segment ending strictly before the window edge is complete, and
        // at the end of the text nothing can be truncated.
        Some((i, s)) if i + s.len() < window.len() || window_end == text_len => {
          return offset + i + s.len();
        }
        // Every segment up to the end of the text is whitespace-only.
        _ if window_end == text_len => return text_len,
        // Grow the window (up to the whole suffix) and rescan.
        _ => window_len = (window_len * 2).min(text_len - offset),
      }
    }
  }

  /// Get start line byte offset of cursor.
  ///
  /// A single-line field is one line, so this is the start of the buffer.
  pub(crate) fn start_of_line(&self) -> usize {
    if !self.multi_line {
      return 0;
    }

    let row = self.text.offset_to_point(self.cursor()).row;
    self.text.line_start_offset(row)
  }

  /// Get end line byte offset of cursor.
  ///
  /// A single-line field is one line, so this is the end of the buffer.
  pub(crate) fn end_of_line(&self) -> usize {
    if !self.multi_line {
      return self.text.len();
    }

    let row = self.text.offset_to_point(self.cursor()).row;
    self.before_crlf(self.text.line_end_offset(row))
  }

  /// Byte offset of the first line of the selection.
  pub(crate) fn start_of_line_of_selection(
    &mut self, _: &mut Window, _: &mut Context<Self>,
  ) -> usize {
    let start = self.selected_range.start.min(self.selected_range.end);
    self
      .text
      .line_start_offset(self.text.offset_to_point(start).row)
  }

  /// Get the indent string for the next line.
  ///
  /// Returns the deeper of the current line's indent and the next line's
  /// indent.
  pub(crate) fn indent_of_next_line(&mut self) -> String {
    let mut current_indent = String::new();
    let mut next_indent = String::new();
    let current_line_start_pos = self.start_of_line();
    let next_line_start_pos = self.end_of_line();
    for c in self.text.slice(current_line_start_pos..).chars() {
      if !c.is_whitespace() {
        break;
      }
      if c == '\n' || c == '\r' {
        break;
      }
      current_indent.push(c);
    }

    for c in self.text.slice(next_line_start_pos..).chars() {
      if !c.is_whitespace() {
        break;
      }
      if c == '\n' || c == '\r' {
        break;
      }
      next_indent.push(c);
    }

    if next_indent.len() > current_indent.len() {
      next_indent
    } else {
      current_indent
    }
  }

  /// Get byte offset of the cursor.
  ///
  /// The offset is the UTF-8 offset.
  pub fn cursor(&self) -> usize {
    if let Some(ime_marked_range) = &self.ime_marked_range {
      return ime_marked_range.end;
    }

    if self.selection_reversed {
      self.selected_range.start
    } else {
      self.selected_range.end
    }
  }

  pub(crate) fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
    // If the text is empty, always return 0.
    if self.text.len() == 0 {
      return 0;
    }

    let (Some(bounds), Some(last_layout)) = (self.last_bounds.as_ref(), self.last_layout.as_ref())
    else {
      return 0;
    };

    let line_height = last_layout.line_height;

    // The window position is relative to the text bounds, which include the
    // input padding and the scroll offset; `content_position` undoes both.
    let inner_position = last_layout.content_position(bounds, position);

    let line_count = last_layout.lines.len().min(last_layout.visible_lines.len());
    let mut y_offset = last_layout.visible_top;
    for (i, (line_layout, visible_line)) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
      .enumerate()
      .take(line_count)
    {
      let line_height_total = line_layout.size(line_height).height;
      let line_origin = point(px(0.), y_offset);
      let mut pos = inner_position - line_origin;

      // Drag selection is a global-pointer gesture: the pointer routinely
      // leaves the editor — or the whole window — mid-drag. Clamp positions
      // above the first / below the last visible line into the nearest line
      // instead of letting them fall through to the end of the document.
      if i == 0 && pos.y < px(0.) {
        pos.y = px(0.);
      }
      if i == line_count - 1 {
        // Below the last row — including the empty space under a short
        // document, where a drag past the bottom edge lands — snaps to that
        // row.
        pos.y = pos.y.min((line_height_total - px(1.)).max(px(0.)));
      }

      if let Some(v) = line_layout.closest_index_for_position(pos, last_layout) {
        return if self.masked {
          self
            .text
            .char_index_to_offset(visible_line.line_start_offset + v)
        } else {
          visible_line.line_start_offset + v
        };
      }

      y_offset += line_height_total;
    }

    // Unreachable once clamped, and it must stay that way: falling back to
    // `text.len()` would turn an out-of-window drag into a select-to-end-of-
    // document.
    last_layout
      .visible_lines
      .last()
      .map(|line| line.byte_range.end)
      .unwrap_or(self.text.len())
  }

  /// Select the text from the current cursor position to the given UTF-8
  /// offset.
  ///
  /// The offset must come from [`Self::next_boundary`] or
  /// [`Self::previous_boundary`] to land on a character boundary.
  pub(crate) fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
    self.clear_inline_completion(cx);

    if self.apply_selection_to(offset) {
      if self.selected_range.is_empty() {
        self.update_preferred_column();
      }
      self.emit_backend_action(EditorUserAction::Select {
        range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
        reversed: self.selection_reversed,
      });
      cx.notify()
    }
  }

  /// Like [`select_to`], but for live mouse dragging: it updates the local
  /// selection without emitting a backend action on every move event. The
  /// backend is notified of the final selection on mouse up.
  pub(crate) fn select_to_drag(&mut self, offset: usize, cx: &mut Context<Self>) {
    self.clear_inline_completion(cx);

    if self.apply_selection_to(offset) {
      if self.selected_range.is_empty() {
        self.update_preferred_column();
      }
      cx.notify()
    }
  }

  /// Apply the selection endpoint update and return `true` if the selection
  /// actually changed. Does not emit backend actions or notify.
  fn apply_selection_to(&mut self, offset: usize) -> bool {
    let offset = offset.clamp(0, self.text.len());
    let old_range = self.selected_range;
    let old_reversed = self.selection_reversed;

    if self.selection_reversed {
      self.selected_range.start = offset
    } else {
      self.selected_range.end = offset
    };

    if self.selected_range.end < self.selected_range.start {
      self.selection_reversed = !self.selection_reversed;
      self.selected_range = (self.selected_range.end..self.selected_range.start).into();
    }

    // Keep the selected word whole while dragging over it.
    if let Some(word_range) = self.selected_word_range.as_ref() {
      if self.selected_range.start > word_range.start {
        self.selected_range.start = word_range.start;
      }
      if self.selected_range.end < word_range.end {
        self.selected_range.end = word_range.end;
      }
    }

    self.selected_range != old_range || self.selection_reversed != old_reversed
  }

  /// Unselects the currently selected text.
  pub fn unselect(&mut self, _: &mut Window, cx: &mut Context<Self>) {
    let offset = self.cursor();
    self.selected_range = (offset..offset).into();
    self.emit_backend_action(EditorUserAction::Select {
      range: (offset as u64)..(offset as u64),
      reversed: false,
    });
    cx.notify()
  }

  #[inline]
  pub(crate) fn offset_from_utf16(&self, offset: usize) -> usize {
    self.text.offset_utf16_to_offset(offset)
  }

  #[inline]
  pub(crate) fn offset_to_utf16(&self, offset: usize) -> usize {
    self.text.offset_to_offset_utf16(offset)
  }

  #[inline]
  pub(crate) fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
    self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
  }

  #[inline]
  pub(crate) fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
    self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
  }

  fn inside_crlf(&self, offset: usize) -> bool {
    offset > 0
      && self.text.char_at(offset) == Some('\n')
      && self.text.char_at(offset - 1) == Some('\r')
  }

  /// Treat a position between CR and LF as the end of the preceding line.
  pub(crate) fn before_crlf(&self, offset: usize) -> usize {
    if self.inside_crlf(offset) {
      offset - 1
    } else {
      offset
    }
  }

  pub(crate) fn previous_boundary(&self, offset: usize) -> usize {
    let offset = offset.min(self.text.len());
    if offset == 0 {
      return 0;
    }
    self.before_crlf(self.text.clip_offset(offset - 1, Bias::Left))
  }

  pub(crate) fn next_boundary(&self, offset: usize) -> usize {
    if offset >= self.text.len() {
      return self.text.len();
    }
    let next = self.text.clip_offset(offset + 1, Bias::Right);
    if self.inside_crlf(next) {
      next + 1
    } else {
      next
    }
  }
}
