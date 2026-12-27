//! Text mutation, editing actions, clipboard and undo/redo.
use super::*;

impl InputState {
  /// Set the text of the input field.
  ///
  /// The selection range is reset to `0..0`.
  ///
  /// The value goes through the field's constraints, like any other edit: a
  /// value the mask, the pattern or the validation callback rejects leaves the
  /// field unchanged, and `false` is returned so the caller can tell. A
  /// successful assignment clears both the undo and redo stacks.
  pub fn set_value(
    &mut self, value: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) -> bool {
    self.sync_text_with_backend(false, None, window, cx);
    self.history.ignore = true;
    self.replace_text(value, window, cx);
    self.history.ignore = false;
    let accepted = self.last_edit_accepted;

    // A rejected value leaves the text as it was, so the caret and the scroll
    // position should stay where they were too.
    if !accepted {
      return false;
    }

    self.history.clear();

    // Ensure cursor to start when set text; a single-line field has no lines
    // to start at, so the caret goes to the end of the value instead.
    if self.multi_line {
      self.selected_range.clear();
    } else {
      self.selected_range = (self.text.len()..self.text.len()).into();
    }

    if self.language.is_some() {
      self.lsp.reset();
      self.document_colors_revision += 1;
    }

    // Move the scroll to the top, unless the editor follows its output, in
    // which case a live stream stays pinned to the tail instead of jumping to
    // the top on every batch.
    if self.follow_output {
      self.stuck_to_bottom = true;
    } else {
      self.top_row = 0;
    }

    cx.notify();
    true
  }

  /// Insert text at the current cursor position, leaving the cursor after the
  /// inserted text.
  pub fn insert(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    let range_utf16 = self.range_to_utf16(&(self.cursor()..self.cursor()));
    self.replace_text_in_range_silent(Some(range_utf16), &text, window, cx);
    self.selected_range = (self.selected_range.end..self.selected_range.end).into();
    self.disabled = was_disabled;
  }

  /// Replace the selected text, leaving the cursor after the replacement.
  pub fn replace(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    self.replace_text_in_range_silent(None, &text, window, cx);
    self.selected_range = (self.selected_range.end..self.selected_range.end).into();
    self.disabled = was_disabled;
  }

  fn replace_text(
    &mut self, text: impl Into<SharedString>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let was_disabled = self.disabled;
    self.disabled = false;
    let text: SharedString = text.into();
    let range = 0..self.text.len_utf16();
    self.replace_text_in_range_silent(Some(range), &text, window, cx);
    self.disabled = was_disabled;
  }

  pub fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      self.select_to(self.previous_boundary(self.cursor()), cx)
    }
    self.replace_text_in_range(None, "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      self.select_to(self.next_boundary(self.cursor()), cx)
    }
    self.replace_text_in_range(None, "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub(crate) fn delete_to_beginning_of_line(
    &mut self, _: &DeleteToBeginningOfLine, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let cursor = self.before_crlf(self.cursor());
    let mut offset = self.start_of_line();
    if offset == cursor {
      offset = self.previous_boundary(offset);
    }
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(offset..cursor))), "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub(crate) fn delete_to_end_of_line(
    &mut self, _: &DeleteToEndOfLine, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let cursor = self.before_crlf(self.cursor());
    let mut offset = self.end_of_line();
    if offset == cursor {
      offset = self.next_boundary(offset);
    }
    self.replace_text_in_range_silent(Some(self.range_to_utf16(&(cursor..offset))), "", window, cx);
    self.pause_blink_cursor(cx);
  }

  pub(crate) fn delete_previous_word(
    &mut self, _: &DeleteToPreviousWordStart, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let offset = self.previous_start_of_word();
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(offset..self.cursor()))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub(crate) fn delete_next_word(
    &mut self, _: &DeleteToNextWordEnd, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if !self.selected_range.is_empty() {
      self.replace_text_in_range(None, "", window, cx);
      self.pause_blink_cursor(cx);
      return;
    }

    let offset = self.next_end_of_word();
    self.replace_text_in_range_silent(
      Some(self.range_to_utf16(&(self.cursor()..offset))),
      "",
      window,
      cx,
    );
    self.pause_blink_cursor(cx);
  }

  pub fn enter(&mut self, action: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // Clear inline completion on enter (user chose not to accept it)
    if self.has_inline_completion() {
      self.clear_inline_completion(cx);
    }

    // A single-line field has nowhere to put a line break: Enter is a submit
    // gesture that propagates to the owner, not an edit.
    if self.multi_line {
      let indent = if self.auto_indent {
        self.indent_of_next_line()
      } else {
        "".to_string()
      };

      let new_line_text = format!("\n{}", indent);
      self.replace_text_in_range_silent(None, &new_line_text, window, cx);
      self.pause_blink_cursor(cx);
    } else {
      cx.propagate();
    }

    cx.emit(InputEvent::PressEnter {
      secondary: action.secondary,
    });
  }

  pub fn clean(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    self.replace_text("", window, cx);
    self.selected_range = (0..0).into();
    self.scroll_to(0, None, cx);
  }

  pub(crate) fn escape(&mut self, action: &Escape, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // Clear inline completion on escape
    if self.has_inline_completion() {
      self.clear_inline_completion(cx);
      return; // Consume the escape, don't propagate
    }

    if self.ime_marked_range.is_some() {
      self.unmark_text(window, cx);
    }

    if self.clean_on_escape {
      return self.clean(window, cx);
    }

    cx.propagate();
  }

  pub fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      return;
    }

    let selected_text = self.text.slice(self.selected_range).to_string();
    self.emit_backend_action(EditorUserAction::Copy {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
    });
    cx.write_to_clipboard(ClipboardItem::new_string(selected_text));
  }

  pub fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
    if self.selected_range.is_empty() {
      return;
    }

    let selected_text = self.text.slice(self.selected_range).to_string();
    self.emit_backend_action(EditorUserAction::Cut {
      range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
    });
    cx.write_to_clipboard(ClipboardItem::new_string(selected_text));

    self.replace_text_in_range_silent(None, "", window, cx);
  }

  pub fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
    if let Some(clipboard) = cx.read_from_clipboard() {
      let mut new_text = clipboard.text().unwrap_or_default();
      // A single-line field cannot hold the block's line breaks.
      if !self.multi_line {
        new_text = new_text.replace(['\n', '\r'], "");
      }

      self.emit_backend_action(EditorUserAction::Paste {
        range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
        text: new_text.clone(),
      });
      self.replace_text_in_range_silent(None, &new_text, window, cx);
      self.scroll_to(self.cursor(), None, cx);
    }
  }

  /// Record an edit in the undo history.
  ///
  /// `text` is the buffer as it was before the edit and `range` the part of it
  /// the edit replaced. `new_text` is what went in, except under a mask: the
  /// buffer then holds the masked text, so the entry has to describe that
  /// text or undo would splice a range that no longer lines up with the
  /// buffer. Pass the masked text in `new_text` whenever the buffer ends up
  /// holding something other than the raw edit.
  pub(super) fn push_history(&mut self, text: &Rope, range: &Range<usize>, new_text: &str) {
    if self.history.ignore {
      return;
    }

    let range = text.clip_offset(range.start, Bias::Left)..text.clip_offset(range.end, Bias::Right);
    let old_text = text.slice(range.clone()).to_string();
    let new_range = range.start..range.start + new_text.len();

    self
      .history
      .push(Change::new(range, &old_text, new_range, new_text));
  }

  /// Replay one undo or redo group without recording new changes.
  ///
  /// `History::undo` hands the group back newest-first and `History::redo`
  /// oldest-first, which is the order the ranges stay valid in: an undo removes
  /// the latest edit before the earlier ones move, and a redo re-applies them
  /// in the order they were originally made.
  fn replay_changes(
    &mut self, changes: Vec<Change>, undo: bool, window: &mut Window, cx: &mut Context<Self>,
  ) {
    self.silent_replace_text = true;

    let mut cursor = None;
    for change in changes {
      let (range, text) = if undo {
        (change.new_range, change.old_text.clone())
      } else {
        (change.old_range, change.new_text.clone())
      };
      let range_utf16 = self.range_to_utf16(&range.into());
      self.commit_replacement(
        Some(range_utf16),
        &text,
        input::Replacement::Replay,
        window,
        cx,
      );
      if !self.last_edit_accepted {
        // History transfers the entire group before replay. If nothing was
        // applied, transfer it back. A backend can also reject a later edit;
        // then neither stack can safely describe the partially applied group.
        if cursor.take().is_some() {
          // A conflict may also have installed a new snapshot. Never move
          // its caret back to a byte offset from a previous replay step.
          self.history.clear();
        } else if undo {
          let _ = self.history.redo();
        } else {
          let _ = self.history.undo();
        }
        break;
      }
      cursor = Some(if undo {
        range.start
      } else {
        range.start + text.len()
      });
    }
    self.silent_replace_text = false;

    if let Some(offset) = cursor {
      let offset = self.text.clip_offset(offset, Bias::Left);
      self.selected_range = (offset..offset).into();
      self.update_preferred_column();
    }
    cx.notify();
  }

  pub fn undo(&mut self, _: &Undo, window: &mut Window, cx: &mut Context<Self>) {
    if !self.can_edit() {
      return;
    }
    self.emit_backend_action(EditorUserAction::UndoRequested);

    // An externally edited backend may have advanced since the last render.
    self.sync_text_with_backend(false, None, window, cx);
    if let Some(changes) = self.history.undo() {
      self.replay_changes(changes, true, window, cx);
    }
  }

  pub fn redo(&mut self, _: &Redo, window: &mut Window, cx: &mut Context<Self>) {
    if !self.can_edit() {
      return;
    }
    self.emit_backend_action(EditorUserAction::RedoRequested);

    self.sync_text_with_backend(false, None, window, cx);
    if let Some(changes) = self.history.redo() {
      self.replay_changes(changes, false, window, cx);
    }
  }

  /// Whether any of the text constraints is configured, so the edit path can
  /// skip the validation round-trip entirely when none is.
  pub(super) fn needs_validation(&self) -> bool {
    self.validate.is_some() || !self.mask_pattern.is_none() || self.pattern.is_some()
  }

  /// Validate the raw candidate. Mask slots are checked separately because
  /// their separators may move when the edit shifts the suffix.
  pub(super) fn passes_field_rules(&self, new_text: &str, cx: &mut Context<Self>) -> bool {
    if new_text.is_empty() {
      return true;
    }

    if let Some(validate) = &self.validate
      && !validate(new_text, cx)
    {
      return false;
    }

    let Some(pattern) = &self.pattern else {
      return true;
    };

    pattern.is_match(new_text)
  }

  pub(crate) fn selected_text(&self) -> RopeSlice<'_> {
    let range_utf16 = self.range_to_utf16(&self.selected_range.into());
    let range = self.range_from_utf16(&range_utf16);
    self.text.slice(range)
  }

  /// Returns the bounds of a byte range relative to the text origin, or
  /// `None` when the positions are outside the last layout.
  ///
  /// This is the simpler sibling of `ViewportElement::layout_match_range`:
  /// that one builds per-line rectangle paths for painting and only accepts
  /// ranges inside the visible rows, while this helper just needs the
  /// enclosing box of a (possibly off-screen) range to scroll it into view.
  pub(crate) fn range_to_bounds(&self, range: &Range<usize>) -> Option<Bounds<Pixels>> {
    let last_layout = self.last_layout.as_ref()?;
    let last_bounds = self.last_bounds?;

    let (_, _, start_pos) = self.line_and_position_for_offset(range.start);
    let (_, _, end_pos) = self.line_and_position_for_offset(range.end);

    let start_pos = start_pos?;
    let end_pos = end_pos?;

    Some(Bounds::from_corners(
      last_bounds.origin + start_pos,
      last_bounds.origin + end_pos + point(px(0.), last_layout.line_height),
    ))
  }

  /// Replace text in range in silent.
  ///
  /// This will not trigger any UI interaction, such as auto-completion.
  pub(crate) fn replace_text_in_range_silent(
    &mut self, range_utf16: Option<Range<usize>>, new_text: &str, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.silent_replace_text = true;
    self.replace_text_in_range(range_utf16, new_text, window, cx);
    self.silent_replace_text = false;
  }
}
