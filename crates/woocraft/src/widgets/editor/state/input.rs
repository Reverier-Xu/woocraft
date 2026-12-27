//! IME text-input handling ([`EntityInputHandler`]).
use super::*;

/// Formatting may shift separators on either side of the raw edit. Trim only
/// whole characters shared by both values, without overlapping the prefix.
fn masked_edit<'a>(old: &Rope, masked: &'a str) -> (Range<usize>, &'a str) {
  let prefix = old
    .chars()
    .zip(masked.chars())
    .take_while(|(a, b)| a == b)
    .map(|(ch, _)| ch.len_utf8())
    .sum::<usize>();
  let tail = old.slice(prefix..);
  let suffix = tail
    .chars_at(tail.len())
    .reversed()
    .zip(masked[prefix..].chars().rev())
    .take_while(|(a, b)| a == b)
    .map(|(ch, _)| ch.len_utf8())
    .sum::<usize>();
  (
    prefix..old.len() - suffix,
    &masked[prefix..masked.len() - suffix],
  )
}

impl InputState {
  pub(super) fn can_edit(&self) -> bool {
    !self.disabled && !self.read_only
  }

  // Unmarking commits the current preedit in place, without another edit.
  pub(super) fn finish_composition(&mut self) {
    self.ime_marked_range = None;
    self.history.end_grouping();
  }

  fn begin_replacement(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, marked: bool,
  ) -> Range<usize> {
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
        marked,
        silent: self.silent_replace_text,
      });
    }

    range
  }

  fn set_backend_selection(&mut self, selection: Range<u64>) {
    let start = self.text.clip_offset(selection.start as usize, Bias::Left);
    let end = self.text.clip_offset(selection.end as usize, Bias::Left);
    self.selection_reversed = end < start;
    self.selected_range = (start.min(end)..start.max(end)).into();
  }
}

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
    self.finish_composition();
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
    if !self.can_edit() {
      return;
    }

    self.pause_blink_cursor(cx);

    let range = self.begin_replacement(range_utf16, new_text, false);

    // A backend keeps the buffer itself, so the local rope is replaced by its
    // snapshot right after the edit. Capture the pre-edit text before that
    // happens, or the recorded change would describe the new text.
    let old_text = self.text.clone();

    if let Some(response) = self.apply_custom_backend_edit(&range, new_text, false, window, cx) {
      if !response.accepted {
        return;
      }

      self.push_history(&old_text, &range, new_text);

      let text_len = self.text.len();
      if let Some(selection) = response.selection {
        self.set_backend_selection(selection);
      } else {
        let new_offset = response
          .cursor
          .map(|offset| (offset as usize).min(text_len))
          .unwrap_or((range.start + new_text.len()).min(text_len));
        self.selection_reversed = false;
        self.selected_range = (new_offset..new_offset).into();
      }

      self.finish_composition();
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

    self.text.replace(range.clone(), new_text);
    let mut formatted = None;
    if self.needs_validation() {
      let pending_text = self.text.to_string();
      if !self.is_valid_input(&pending_text, cx) {
        self.text = old_text;
        return;
      }

      if !self.mask_pattern.is_none() {
        let masked = self.mask_pattern.mask(&pending_text);
        if masked.as_str() != pending_text {
          self.text = Rope::from(masked.as_str());
          formatted = Some(masked);
        }
      }
    }
    self.text_revision += 1;
    let new_offset = self
      .text
      .clip_offset(range.start + new_text.len(), Bias::Right);
    let (edit_range, inserted) = match formatted.as_ref() {
      Some(masked) => masked_edit(&old_text, masked.as_str()),
      None => (range.clone(), new_text),
    };
    if self.mask_pattern.is_none() || old_text != self.text {
      self.push_history(&old_text, &edit_range, inserted);
    }
    self.finish_composition();
    self.diagnostics.reset(&self.text);
    self
      .text_wrapper
      .update(&self.text, &edit_range, inserted, window, cx);
    self.lsp.update(&self.text, window, cx);
    self.selected_range = (new_offset..new_offset).into();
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
    if !self.can_edit() {
      return;
    }

    self.lsp.reset();
    self.document_colors_revision += 1;

    let range = self.begin_replacement(range_utf16, new_text, true);

    // See `replace_text_in_range`: capture the pre-edit rope before the
    // backend snapshot replaces it.
    let old_text = self.text.clone();

    let backend_selection =
      if let Some(response) = self.apply_custom_backend_edit(&range, new_text, true, window, cx) {
        if !response.accepted {
          return;
        }
        response.selection
      } else {
        self.text.replace(range.clone(), new_text);
        if self.needs_validation() && !self.is_valid_input(&self.text.to_string(), cx) {
          self.text = old_text;
          return;
        }
        self.text_revision += 1;
        self.diagnostics.reset(&self.text);
        self
          .text_wrapper
          .update(&self.text, &range, new_text, window, cx);
        self.lsp.update(&self.text, window, cx);
        None
      };

    self.push_history(&old_text, &range, new_text);
    self.selection_reversed = false;
    let start = self.text.clip_offset(range.start, Bias::Left);
    let end = self.text.clip_offset(start + new_text.len(), Bias::Left);
    if start == end {
      self.selected_range = (start..start).into();
      self.finish_composition();
    } else {
      self.ime_marked_range = Some((start..end).into());
      self.history.start_grouping();
      if let Some(selection) = backend_selection {
        self.set_backend_selection(selection);
      } else {
        // IME offsets are UTF-16 units relative to the preedit, not the
        // document.
        let marked = self.text.slice(start..end);
        let to_byte =
          |offset: usize| start + marked.utf16_to_byte_idx(offset.min(marked.len_utf16()));
        self.selected_range = new_selected_range_utf16
          .map(|selection| to_byte(selection.start)..to_byte(selection.end))
          .unwrap_or(end..end)
          .into();
      }
    }
    self.update_auto_grow();
    self.clamp_top_row(window.line_height());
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
