use gpui::{Context, Window};
use gpui_sum_tree::Bias;

use crate::widgets::editor::{
  EditorUserAction, InputState, MoveDown, MoveEnd, MoveHome, MoveLeft, MovePageDown, MovePageUp,
  MoveRight, MoveToEnd, MoveToNextWord, MoveToPreviousWord, MoveToStart, MoveUp, RopeExt as _,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoveDirection {
  Up,
  Down,
}

impl InputState {
  /// Called after moving the cursor. Updates preferred_column if we know where
  /// the cursor now is.
  pub(super) fn update_preferred_column(&mut self) {
    let Some(last_layout) = &self.last_layout else {
      self.preferred_column = None;
      return;
    };

    let point = self.text.offset_to_point(self.cursor());
    let Some(line) = last_layout.line(point.row) else {
      self.preferred_column = None;
      return;
    };

    let Some(pos) = line.position_for_index(point.column, last_layout) else {
      self.preferred_column = None;
      return;
    };

    self.preferred_column = Some((pos.x, point.column));
  }

  /// Move the cursor to the given offset.
  ///
  /// The offset is the UTF-8 offset.
  ///
  /// Ensure the offset use self.next_boundary or self.previous_boundary to get
  /// the correct offset.
  pub(crate) fn move_to(
    &mut self, offset: usize, direction: Option<MoveDirection>, cx: &mut Context<Self>,
  ) {
    let offset = offset.clamp(0, self.text.len());
    self.selected_range = (offset..offset).into();
    self.emit_backend_action(EditorUserAction::MoveCursor {
      offset: offset as u64,
    });
    self.scroll_to(offset, direction, cx);
    self.pause_blink_cursor(cx);
    self.update_preferred_column();
    self.hide_context_menu(cx);
    self.clear_inline_completion(cx);
    cx.notify()
  }

  /// Offset the cursor would take if it moved `move_lines` rows vertically.
  ///
  /// The column is preserved across rows of different length (including empty
  /// rows): the preferred column, when one was recorded, wins over the current
  /// column. Returns `None` when there is no layout to move within.
  pub(super) fn vertical_target_offset(&self, move_lines: isize) -> Option<usize> {
    let point = self.text.offset_to_point(self.cursor());
    let total_rows = self.text.lines_len();
    if total_rows == 0 {
      return None;
    }

    let next_row = point
      .row
      .saturating_add_signed(move_lines)
      .min(total_rows.saturating_sub(1));
    let line_start_offset = self.text.line_start_offset(next_row);
    let max_line_len = self.text.slice_line(next_row).len();
    let preferred_column = self
      .preferred_column
      .map(|(_, column)| column)
      .unwrap_or(point.column);

    // The preferred column is a byte offset measured on the source row; on the
    // destination row it may land inside a multi-byte character, so snap it to
    // a character boundary before it becomes a slice/copy offset.
    let target = line_start_offset + preferred_column.min(max_line_len);
    Some(self.text.clip_offset(target, Bias::Left))
  }

  /// Move the cursor vertically by one line (up or down) while preserving the
  /// column if possible.
  ///
  /// move_lines: Number of lines to move vertically (positive for down,
  /// negative for up).
  pub(super) fn move_vertical(
    &mut self, move_lines: isize, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.vertical_move_to(move_lines, false, cx);
  }

  /// Extend the selection by one row up or down.
  ///
  /// Shares [`Self::vertical_target_offset`] with [`Self::move_vertical`] so
  /// that extending over an empty row keeps the column instead of jumping
  /// across the row's newline.
  pub(super) fn select_vertical(
    &mut self, move_lines: isize, _: &mut Window, cx: &mut Context<Self>,
  ) {
    self.vertical_move_to(move_lines, true, cx);
  }

  /// The shared body of [`Self::move_vertical`] and [`Self::select_vertical`].
  fn vertical_move_to(&mut self, move_lines: isize, extend: bool, cx: &mut Context<Self>) {
    let was_preferred_column = self.preferred_column;
    // The column to keep travelling in: the recorded preferred one, or the
    // current column when none was recorded yet (e.g. the cursor was just
    // placed and the layout has not measured it).
    let column = was_preferred_column
      .map(|(_, column)| column)
      .unwrap_or_else(|| self.text.offset_to_point(self.cursor()).column);

    let Some(new_offset) = self.vertical_target_offset(move_lines) else {
      return;
    };

    self.pause_blink_cursor(cx);
    if extend {
      self.select_to(new_offset, cx);
    } else {
      let direction = if move_lines < 0 {
        MoveDirection::Up
      } else {
        MoveDirection::Down
      };
      self.move_to(new_offset, Some(direction), cx);
    }

    // Both `move_to` and `select_to` record a preferred column measured from
    // the new cursor. Keep the column this move started from instead, so
    // repeated Up/Down keeps travelling in the same column even after
    // crossing an empty row that clamped the cursor to column 0.
    self.preferred_column = Some((
      was_preferred_column.map(|(x, _)| x).unwrap_or_default(),
      column,
    ));
    cx.notify();
  }

  pub(super) fn left(&mut self, _: &MoveLeft, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    if self.selected_range.is_empty() {
      self.move_to(self.previous_boundary(self.cursor()), None, cx);
    } else {
      self.move_to(self.selected_range.start, None, cx)
    }
  }

  pub(super) fn right(&mut self, _: &MoveRight, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    if self.selected_range.is_empty() {
      self.move_to(self.next_boundary(self.selected_range.end), None, cx);
    } else {
      self.move_to(self.selected_range.end, None, cx)
    }
  }

  pub(super) fn up(&mut self, action: &MoveUp, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // With an active selection, Up only collapses it to the selection start;
    // it must not also move a whole line further up.
    if !self.selected_range.is_empty() {
      self.move_to(self.selected_range.start, Some(MoveDirection::Up), cx);
      return;
    }

    self.move_vertical(-1, window, cx);
  }

  pub(super) fn down(&mut self, action: &MoveDown, window: &mut Window, cx: &mut Context<Self>) {
    if self.handle_action_for_context_menu(Box::new(action.clone()), window, cx) {
      return;
    }

    // With an active selection, Down only collapses it to the selection end;
    // it must not also move a whole line further down.
    if !self.selected_range.is_empty() {
      self.move_to(self.selected_range.end, Some(MoveDirection::Down), cx);
      return;
    }

    self.move_vertical(1, window, cx);
  }

  pub(super) fn page_up(&mut self, _: &MovePageUp, window: &mut Window, cx: &mut Context<Self>) {
    let Some(last_layout) = &self.last_layout else {
      return;
    };

    let display_lines = (self.input_bounds.size.height / last_layout.line_height) as isize;
    self.move_vertical(-display_lines, window, cx);
  }

  pub(super) fn page_down(
    &mut self, _: &MovePageDown, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let Some(last_layout) = &self.last_layout else {
      return;
    };

    let display_lines = (self.input_bounds.size.height / last_layout.line_height) as isize;
    self.move_vertical(display_lines, window, cx);
  }

  pub(super) fn home(&mut self, _: &MoveHome, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    let offset = self.start_of_line();
    self.move_to(offset, Some(MoveDirection::Up), cx);
  }

  pub(super) fn end(&mut self, _: &MoveEnd, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    let offset = self.end_of_line();
    self.move_to(offset, Some(MoveDirection::Down), cx);
  }

  pub(super) fn move_to_start(&mut self, _: &MoveToStart, _: &mut Window, cx: &mut Context<Self>) {
    self.move_to(0, None, cx);
  }

  pub(super) fn move_to_end(&mut self, _: &MoveToEnd, _: &mut Window, cx: &mut Context<Self>) {
    self.move_to(self.text.len(), None, cx);
  }

  pub(super) fn move_to_previous_word(
    &mut self, _: &MoveToPreviousWord, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.previous_start_of_word();
    self.move_to(offset, None, cx);
  }

  pub(super) fn move_to_next_word(
    &mut self, _: &MoveToNextWord, _: &mut Window, cx: &mut Context<Self>,
  ) {
    let offset = self.next_end_of_word();
    self.move_to(offset, None, cx);
  }
}

#[cfg(test)]
mod tests {
  use gpui::{
    AppContext as _, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, div,
  };

  use super::*;
  use crate::widgets::editor::{CodeEditor, InputState};

  struct Host(Entity<InputState>);

  impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      div().size_full().child(CodeEditor::new(&self.0))
    }
  }

  /// Opens a code editor over `text` with the cursor at `offset`, and hands
  /// back the state entity.
  fn open<'a>(
    cx: &'a mut TestAppContext, text: &'static str, offset: usize,
  ) -> (Entity<InputState>, &'a mut VisualTestContext) {
    cx.update(crate::init).unwrap();
    let (probe, cx) =
      cx.add_window_view(|_, cx| Host(cx.new(|cx| InputState::new(cx).code_editor("text"))));
    let state = cx.update(|_, cx| probe.read(cx).0.clone());
    cx.update(|window, cx| {
      state.update(cx, |state, cx| {
        state.set_value(text, window, cx);
        state.focus(window, cx);
        state.move_to(offset, None, cx);
      });
    });
    cx.run_until_parked();
    (state, cx)
  }

  fn selection(state: &Entity<InputState>, cx: &mut VisualTestContext) -> String {
    cx.update(|_, cx| {
      let state = state.read(cx);
      state
        .text
        .slice(state.selected_range.normalized())
        .to_string()
    })
  }

  fn cursor(state: &Entity<InputState>, cx: &mut VisualTestContext) -> usize {
    cx.update(|_, cx| state.read(cx).cursor())
  }

  /// Shift+Down from the last non-empty row onto an empty row keeps the column
  /// instead of jumping across the row's newline.
  #[gpui::test]
  fn select_down_onto_an_empty_row_keeps_the_column(cx: &mut TestAppContext) {
    // "abc\n\ndef": row 0 = "abc", row 1 = "", row 2 = "def".
    let (state, cx) = open(cx, "abc\n\ndef", 2);

    cx.simulate_keystrokes("shift-down");
    assert_eq!(selection(&state, cx), "c\n");

    // The column is remembered, so a second Shift+Down lands in column 2 of
    // row 2 rather than at its start.
    cx.simulate_keystrokes("shift-down");
    assert_eq!(selection(&state, cx), "c\n\nde");
  }

  /// Shift+Up crosses an empty row in one step and keeps the column, instead
  /// of jumping over the row's line break into the previous line's text.
  #[gpui::test]
  fn select_up_crosses_an_empty_row_in_one_step(cx: &mut TestAppContext) {
    // Cursor on row 2 ("def"), column 2 (between "de" and "f").
    let (state, cx) = open(cx, "abc\n\ndef", 7);

    cx.simulate_keystrokes("shift-up");
    assert_eq!(selection(&state, cx), "\nde", "lands on the empty row");

    // The column recorded before the empty row is restored: the caret lands in
    // column 2 of row 0, not at its start.
    cx.simulate_keystrokes("shift-up");
    assert_eq!(selection(&state, cx), "c\n\nde", "then on row 0, column 2");
  }

  /// Plain Up/Down keeps working across empty rows.
  #[gpui::test]
  fn move_down_across_an_empty_row_keeps_the_column(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abc\n\ndef", 2);

    cx.simulate_keystrokes("down");
    assert_eq!(cursor(&state, cx), 4, "row 1, column 0");

    cx.simulate_keystrokes("down");
    assert_eq!(cursor(&state, cx), 7, "row 2, column 2");
  }

  /// With a selection, Down collapses to the selection end without also moving
  /// a whole line further down.
  #[gpui::test]
  fn down_collapses_selection_without_extra_move(cx: &mut TestAppContext) {
    // "abc\ndef\nghi": select "c\nde" (2..6), cursor at the selection end.
    let (state, cx) = open(cx, "abc\ndef\nghi", 2);
    cx.simulate_keystrokes("shift-down");
    assert_eq!(selection(&state, cx), "c\nde");

    cx.simulate_keystrokes("down");
    assert_eq!(
      cursor(&state, cx),
      6,
      "Down collapses to the selection end instead of moving another line"
    );
  }

  /// With a selection, Up collapses to the selection start without also moving
  /// a whole line further up (and without double-subtracting the offset).
  #[gpui::test]
  fn up_collapses_selection_without_extra_move(cx: &mut TestAppContext) {
    let (state, cx) = open(cx, "abc\ndef\nghi", 2);
    cx.simulate_keystrokes("shift-down");
    assert_eq!(selection(&state, cx), "c\nde");

    cx.simulate_keystrokes("up");
    assert_eq!(
      cursor(&state, cx),
      2,
      "Up collapses to the selection start instead of moving another line"
    );
  }

  /// Moving down from an ASCII row into a multi-byte row must land on a
  /// character boundary, not inside the UTF-8 sequence.
  #[gpui::test]
  fn move_down_clips_to_char_boundary(cx: &mut TestAppContext) {
    // "abc\n你好": row 1 is "你好" (你 = bytes 4..7, 好 = bytes 7..10).
    let (state, cx) = open(cx, "abc\n你好", 2);

    cx.simulate_keystrokes("down");
    assert_eq!(
      cursor(&state, cx),
      4,
      "lands at the start of 你, not inside its 3-byte sequence"
    );
  }

  /// Moving up into a multi-byte row must land on a character boundary.
  #[gpui::test]
  fn move_up_clips_to_char_boundary(cx: &mut TestAppContext) {
    // "你好\nabc": row 0 is "你好", cursor on row 1 between 'b' and 'c'.
    let (state, cx) = open(cx, "你好\nabc", 9);

    cx.simulate_keystrokes("up");
    assert_eq!(
      cursor(&state, cx),
      0,
      "lands at the start of 你, not inside its 3-byte sequence"
    );
  }
}
