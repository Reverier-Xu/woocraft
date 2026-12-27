//! Focus, caret visibility and hover-popover state.
use super::*;

impl InputState {
  /// Returns true when caret should be painted.
  pub(crate) fn show_cursor(&self, window: &Window, cx: &App) -> bool {
    (self.focus_handle.is_focused(window)
      || self.is_context_menu_open(cx)
      || self.shared_context_menu_open)
      && !self.disabled
      && !self.read_only
      && self.blink_cursor.read(cx).is_active()
      && window.is_window_active()
  }

  pub(crate) fn caret_opacity(&self, cx: &App) -> f32 {
    if self.shared_context_menu_open || self.is_context_menu_open(cx) {
      return 1.0;
    }

    self.blink_cursor.read(cx).opacity()
  }

  /// Reconcile the focus-derived state for this frame.
  ///
  /// Focus changes drive the blink clock and the `Focus` / `Blur` events, but
  /// registering a focus listener needs a `Window`, which the constructor no
  /// longer takes. Render already knows whether the handle is focused, so the
  /// transition is detected here instead: `focus_seen` remembers the previous
  /// frame's answer, and the caret's own active flag tells whether the blink
  /// is already running.
  pub(super) fn sync_focus(&mut self, window: &Window, cx: &mut Context<Self>) {
    let focused = self.focus_handle.is_focused(window);
    // An initially unfocused input has not lost focus. An initially focused
    // input still needs to start its blink clock and announce focus.
    let was_focused = self.focus_seen.replace(focused).unwrap_or(false);
    if was_focused == focused {
      return;
    }

    if focused {
      self.shared_context_menu_open = false;
      self.blink_cursor.update(cx, |cursor, cx| cursor.start(cx));
      cx.emit(InputEvent::Focus);
    } else {
      // A focus change caused by a context menu taking over is not a blur: the
      // menu is still the editor's, and the selection has to survive it.
      if self.is_context_menu_open(cx) || self.shared_context_menu_open {
        return;
      }

      // The selection is kept on blur: the user may be about to copy it
      // through the app menu bar, which takes the focus handle.
      self.hover_popover = None;
      self.diagnostic_popover = None;
      self.context_menu = None;
      self.clear_inline_completion(cx);
      self.blink_cursor.update(cx, |cursor, cx| cursor.stop(cx));
      cx.emit(InputEvent::Blur);
    }
  }

  pub(crate) fn clear_hover_popover_if_needed(&mut self) -> bool {
    self.hover_popover.take().is_some()
  }

  pub(crate) fn clear_hover_definition_if_needed(&mut self) -> bool {
    if self.hover_definition.is_empty() {
      return false;
    }

    self.hover_definition.clear();
    self.hover_locations_revision += 1;
    true
  }

  pub(crate) fn pause_blink_cursor(&mut self, cx: &mut Context<Self>) {
    self.blink_cursor.update(cx, |cursor, cx| {
      cursor.pause(cx);
    });
  }

  pub(crate) fn on_key_down(&mut self, _: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
    self.pause_blink_cursor(cx);
    self.emit_backend_action(EditorUserAction::MoveCursor {
      offset: self.cursor() as u64,
    });
  }
}
