//! IME text-input handling ([`EntityInputHandler`]).
use super::*;

impl EntityInputHandler for InputState {
  fn text_for_range(
    &mut self, range_utf16: Range<usize>, adjusted_range: &mut Option<Range<usize>>,
    _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<String> {
    let range = self.range_from_utf16(&range_utf16);
    adjusted_range.replace(self.range_to_utf16(&range));
    if self.backend.is_some() {
      return self.text_for_u64_range((range.start as u64)..(range.end as u64));
    }

    Some(self.text.slice(range).to_string())
  }

  fn selected_text_range(
    &mut self, _ignore_disabled_input: bool, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<UTF16Selection> {
    Some(UTF16Selection {
      range: self.range_to_utf16(&self.selected_range.into()),
      reversed: false,
    })
  }

  fn marked_text_range(
    &self, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<Range<usize>> {
    self
      .ime_marked_range
      .map(|range| self.range_to_utf16(&range.into()))
  }

  fn unmark_text(&mut self, _window: &mut Window, _cx: &mut Context<Self>) {
    self.ime_marked_range = None;
  }

  /// Replace text in range.
  ///
  /// - If the new text is invalid, it will not be replaced.
  /// - If `range_utf16` is not provided, the current selected range will be
  ///   used.
  fn replace_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.last_edit_accepted = false;
    if self.disabled || self.read_only {
      return;
    }

    self.pause_blink_cursor(cx);

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or(self.ime_marked_range.map(|range| {
        let range = self.range_to_utf16(&(range.start..range.end));
        self.range_from_utf16(&range)
      }))
      .unwrap_or(self.selected_range.into());

    // Build the action lazily: plain inputs have no backend, and this runs
    // on every keystroke.
    if self.backend.is_some() {
      self.emit_backend_action(EditorUserAction::Replace {
        range: (range.start as u64)..(range.end as u64),
        new_text: new_text.to_string(),
        marked: false,
        silent: self.silent_replace_text,
      });
    }

    // A backend keeps the buffer itself, so the local rope is replaced by its
    // snapshot right after the edit. Capture the pre-edit text before that
    // happens, or the recorded change would describe the new text.
    let history_text = self.text.clone();

    if let Some(response) = self.apply_custom_backend_edit(&range, new_text, false, window, cx) {
      if !response.accepted {
        return;
      }

      self.push_history(&history_text, &range, new_text);
      self.history.end_grouping();

      let text_len = self.text.len();
      if let Some(selection) = response.selection {
        let mut start = (selection.start as usize).min(text_len);
        let mut end = (selection.end as usize).min(text_len);
        self.selection_reversed = false;
        if end < start {
          std::mem::swap(&mut start, &mut end);
          self.selection_reversed = true;
        }
        self.selected_range = (start..end).into();
      } else {
        let new_offset = response
          .cursor
          .map(|offset| (offset as usize).min(text_len))
          .unwrap_or((range.start + new_text.len()).min(text_len));
        self.selection_reversed = false;
        self.selected_range = (new_offset..new_offset).into();
      }

      self.ime_marked_range.take();
      self.update_preferred_column();
      self.update_search(cx);
      self.update_auto_grow();
      self.clamp_top_row(window.line_height());
      if !self.silent_replace_text {
        self.handle_completion_trigger(&range, new_text, window, cx);
      }
      self.last_edit_accepted = true;
      cx.emit(InputEvent::Change);
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    let mut new_offset = (range.start + new_text.len()).min(self.text.len());

    // Under a mask the buffer ends up holding the masked text, which is longer
    // than the edit itself. The history entry has to describe the text that is
    // really in the buffer, so undo removes exactly what the edit put there.
    let history_text: std::borrow::Cow<'_, str> = if self.mask_pattern.is_none() {
      std::borrow::Cow::Borrowed(new_text)
    } else {
      std::borrow::Cow::Owned(String::new())
    };
    let mut history_text = history_text;

    if self.needs_validation() {
      let pending_text = self.text.to_string();
      if !self.is_valid_input(&pending_text, cx) {
        self.text = old_text;
        self.text_revision += 1;
        return;
      }

      if !self.mask_pattern.is_none() {
        let mask_text = self.mask_pattern.mask(&pending_text);
        self.text = Rope::from(mask_text.as_str());
        self.text_revision += 1;
        new_offset = (range.start + new_text.len()).min(self.text.len());
        history_text =
          std::borrow::Cow::Owned(self.text.slice(range.start..self.text.len()).to_string());
      }
    }

    self.push_history(&old_text, &range, &history_text);
    self.history.end_grouping();
    self.diagnostics.reset(&self.text);
    self
      .text_wrapper
      .update(&self.text, &range, &history_text, window, cx);
    self.lsp.update(&self.text, window, cx);
    self.selected_range = (new_offset..new_offset).into();
    self.ime_marked_range.take();
    self.update_preferred_column();
    self.update_search(cx);
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    if !self.silent_replace_text {
      self.handle_completion_trigger(&range, new_text, window, cx);
    }
    self.last_edit_accepted = true;
    cx.emit(InputEvent::Change);
    cx.notify();
  }

  /// Mark text is the IME temporary insert on typing.
  fn replace_and_mark_text_in_range(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str,
    new_selected_range_utf16: Option<Range<usize>>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    self.lsp.reset();
    self.document_colors_revision += 1;

    let range = range_utf16
      .as_ref()
      .map(|range_utf16| self.range_from_utf16(range_utf16))
      .or(self.ime_marked_range.map(|range| {
        let range = self.range_to_utf16(&(range.start..range.end));
        self.range_from_utf16(&range)
      }))
      .unwrap_or(self.selected_range.into());

    // Build the action lazily: plain inputs have no backend, and this runs
    // on every keystroke.
    if self.backend.is_some() {
      self.emit_backend_action(EditorUserAction::Replace {
        range: (range.start as u64)..(range.end as u64),
        new_text: new_text.to_string(),
        marked: true,
        silent: self.silent_replace_text,
      });
    }

    // See `replace_text_in_range`: capture the pre-edit rope before the
    // backend snapshot replaces it.
    let history_text = self.text.clone();

    if let Some(response) = self.apply_custom_backend_edit(&range, new_text, true, window, cx) {
      if !response.accepted {
        return;
      }

      self.push_history(&history_text, &range, new_text);

      let text_len = self.text.len();
      if new_text.is_empty() {
        self.selected_range = (range.start.min(text_len)..range.start.min(text_len)).into();
        self.ime_marked_range = None;
      } else {
        // The preedit text was inserted exactly at `range`, so the marked
        // range must cover that region: the next composition update replaces
        // it, and the final commit swaps it for the composed text. Storing an
        // empty range here (the old behavior) made every composition
        // keystroke append another full copy of the marked text instead of
        // replacing the previous one.
        let marked_end = (range.start + new_text.len()).min(text_len);
        if let Some(selection) = response.selection {
          // A custom backend placed the preedit cursor itself; only mirror
          // its selection, the marked range is still the inserted region.
          let mut start = (selection.start as usize).min(text_len);
          let mut end = (selection.end as usize).min(text_len);
          self.selection_reversed = false;
          if end < start {
            std::mem::swap(&mut start, &mut end);
            self.selection_reversed = true;
          }
          self.selected_range = (start..end).into();
        } else {
          // The IME's selection is relative to the inserted text; map it onto
          // the buffer by offsetting both ends to the insertion point.
          let selected = new_selected_range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .map(|selection| selection.start + range.start..selection.end + range.start)
            .unwrap_or(marked_end..marked_end);
          self.selected_range = selected.into();
        }
        self.ime_marked_range = Some((range.start..marked_end).into());
      }

      self.update_auto_grow();
      self.clamp_top_row(window.line_height());
      self.history.start_grouping();
      cx.notify();
      return;
    }

    let old_text = self.text.clone();
    self.text.replace(range.clone(), new_text);
    self.text_revision += 1;

    if self.needs_validation() {
      let pending_text = self.text.to_string();
      if !self.is_valid_input(&pending_text, cx) {
        self.text = old_text;
        self.text_revision += 1;
        return;
      }
    }

    self.diagnostics.reset(&self.text);
    self
      .text_wrapper
      .update(&self.text, &range, new_text, window, cx);
    self.lsp.update(&self.text, window, cx);
    if new_text.is_empty() {
      // Cancel selection, when cancel IME input.
      self.selected_range = (range.start..range.start).into();
      self.ime_marked_range = None;
    } else {
      self.ime_marked_range = Some((range.start..range.start + new_text.len()).into());
      self.selected_range = new_selected_range_utf16
        .as_ref()
        .map(|range_utf16| self.range_from_utf16(range_utf16))
        .map(|new_range| new_range.start + range.start..new_range.end + range.start)
        .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len())
        .into();
    }
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
    self.history.start_grouping();
    self.push_history(&old_text, &range, new_text);
    cx.notify();
  }

  /// Used to position IME candidates.
  fn bounds_for_range(
    &mut self, range_utf16: Range<usize>, bounds: Bounds<Pixels>, _window: &mut Window,
    _cx: &mut Context<Self>,
  ) -> Option<Bounds<Pixels>> {
    let last_layout = self.last_layout.as_ref()?;
    let line_height = last_layout.line_height;
    let line_number_width = last_layout.line_number_width;
    let range = self.range_from_utf16(&range_utf16);

    let mut start_origin = None;
    let mut end_origin = None;
    let line_number_origin = point(line_number_width, px(0.));
    let mut y_offset = last_layout.visible_top;

    for (line, visible_line) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
    {
      if start_origin.is_some() && end_origin.is_some() {
        break;
      }

      if start_origin.is_none()
        && let Some(p) = line.position_for_index(
          range.start.saturating_sub(visible_line.line_start_offset),
          last_layout,
        )
      {
        start_origin = Some(p + point(px(0.), y_offset));
      }

      if end_origin.is_none()
        && let Some(p) = line.position_for_index(
          range.end.saturating_sub(visible_line.line_start_offset),
          last_layout,
        )
      {
        end_origin = Some(p + point(px(0.), y_offset));
      }

      y_offset += line.size(line_height).height;
    }

    let start_origin = start_origin.unwrap_or_default();
    let mut end_origin = end_origin.unwrap_or_default();
    // Ensure at same line.
    end_origin.y = start_origin.y;

    Some(Bounds::from_corners(
      bounds.origin + line_number_origin + start_origin,
      // + line_height for show IME panel under the cursor line.
      bounds.origin + line_number_origin + point(end_origin.x, end_origin.y + line_height),
    ))
  }

  fn character_index_for_point(
    &mut self, position: gpui::Point<Pixels>, _window: &mut Window, _cx: &mut Context<Self>,
  ) -> Option<usize> {
    let last_layout = self.last_layout.as_ref()?;
    let bounds = self.last_bounds?;
    let inner_point = last_layout.content_position(&bounds, position);
    let mut y_offset = last_layout.visible_top;

    for (line, visible_line) in last_layout
      .lines
      .iter()
      .zip(last_layout.visible_lines.iter())
    {
      let local_point = inner_point - point(px(0.0), y_offset);
      if let Some(utf8_index) = line.index_for_position(local_point, last_layout) {
        return Some(self.offset_to_utf16(visible_line.line_start_offset + utf8_index));
      }

      y_offset += line.size(last_layout.line_height).height;
    }

    None
  }
}
