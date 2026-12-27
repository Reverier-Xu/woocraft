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
    Some(self.before_crlf(self.text.clip_offset(target, Bias::Left)))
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
