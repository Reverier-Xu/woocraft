//! Pointer, scroll and drag-autoscroll handling.
use super::*;

impl InputState {
  /// Update the drag-autoscroll intent from the current pointer position and
  /// start the tick loop while the pointer rests beyond the viewport edges.
  ///
  /// Within one line height of the top or bottom edge (or beyond it) the
  /// document scrolls at a speed proportional to the overshoot distance. A
  /// tick loop drives it, so holding the pointer still outside the viewport
  /// keeps scrolling and keeps extending the selection. The horizontal edges
  /// work the same way in no-wrap mode.
  pub(super) fn update_drag_autoscroll(
    &mut self, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>,
  ) {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());

    let Some(bounds) = self.last_bounds else {
      self.drag_autoscroll_px_per_sec = 0.0;
      self.drag_autoscroll_x_px_per_sec = 0.0;
      return;
    };

    // The edge margin is `line_height.min(bounds.height / 3)`.
    let margin = line_height.min(bounds.size.height / 3.0);
    let top = bounds.origin.y + margin;
    let bottom = bounds.origin.y + bounds.size.height - margin;

    let (direction, overshoot) = if position.y < top {
      (-1.0, top - position.y)
    } else if position.y > bottom {
      (1.0, position.y - bottom)
    } else {
      (0.0, px(0.))
    };

    // Speed follows `overshoot^1.2 * 0.6` px/sec, capped so far-out pointers
    // stay controllable.
    let max_px_per_sec = line_height.as_f32() * DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC;
    self.drag_autoscroll_px_per_sec =
      direction * (overshoot.as_f32().powf(1.2) * 0.6).min(max_px_per_sec);

    self.update_drag_autoscroll_x(position, bounds, line_height, cx);

    if self.drag_autoscroll_px_per_sec != 0.0 || self.drag_autoscroll_x_px_per_sec != 0.0 {
      self.start_drag_autoscroll(window, cx);
    }
  }

  /// The horizontal half of [`Self::update_drag_autoscroll`], active only in
  /// no-wrap mode where the text can extend past the right edge.
  fn update_drag_autoscroll_x(
    &mut self, position: Point<Pixels>, bounds: Bounds<Pixels>, line_height: Pixels,
    _cx: &mut Context<Self>,
  ) {
    self.drag_autoscroll_x_px_per_sec = 0.0;
    if self.soft_wrap {
      return;
    }

    // The text area starts right of the line-number gutter and ends at the
    // editor's right edge.
    let line_number_width = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_number_width)
      .unwrap_or(px(0.));
    let margin = line_height.min(bounds.size.width / 3.0);
    let left = bounds.origin.x + line_number_width + margin;
    let right = bounds.origin.x + bounds.size.width - margin;

    let (direction, overshoot) = if position.x < left {
      (-1.0, left - position.x)
    } else if position.x > right {
      (1.0, position.x - right)
    } else {
      (0.0, px(0.))
    };

    let max_px_per_sec = line_height.as_f32() * DRAG_AUTOSCROLL_MAX_ROWS_PER_SEC;
    self.drag_autoscroll_x_px_per_sec =
      direction * (overshoot.as_f32().powf(1.2) * 0.6).min(max_px_per_sec);
  }

  /// Drive drag autoscroll from a single tick loop: the loop ends itself once
  /// the gesture is over or the pointer is back inside the viewport.
  fn start_drag_autoscroll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    if self.is_autoscrolling {
      return;
    }
    self.is_autoscrolling = true;
    cx.spawn_in(window, async move |state, cx| {
      loop {
        cx.background_executor()
          .timer(crate::duration::ANIMATION_FRAME)
          .await;

        let Ok(running) = state.update(cx, |state, cx| state.drag_autoscroll_tick(cx)) else {
          break;
        };
        if !running {
          break;
        }
      }
    })
    .detach();
  }

  /// One autoscroll tick: apply the accumulated fractional scroll and, since
  /// the content under the stationary pointer changed, re-extend the selection
  /// to the (clamped) drag position. Returns false when the loop should stop —
  /// the gesture ended, the pointer came back inside, or the scroll hit its
  /// limit.
  pub(super) fn drag_autoscroll_tick(&mut self, cx: &mut Context<Self>) -> bool {
    let Some(line_height) = self.last_layout.as_ref().map(|layout| layout.line_height) else {
      self.is_autoscrolling = false;
      return false;
    };

    let scrolling_y = self.drag_autoscroll_px_per_sec != 0.0;
    let scrolling_x = self.drag_autoscroll_x_px_per_sec != 0.0;
    if !self.selecting || (!scrolling_y && !scrolling_x) {
      self.is_autoscrolling = false;
      self.drag_autoscroll_remainder = 0.0;
      self.drag_autoscroll_x_remainder = 0.0;
      return false;
    }

    let frame = crate::duration::ANIMATION_FRAME.as_secs_f32();
    let mut scrolled = false;

    if scrolling_y {
      self.drag_autoscroll_remainder += self.drag_autoscroll_px_per_sec * frame;
      let rows = (self.drag_autoscroll_remainder / line_height.as_f32()).trunc() as i64;
      if rows != 0 {
        self.drag_autoscroll_remainder -= rows as f32 * line_height.as_f32();
        if !self.scroll_rows(rows, line_height) {
          // Scroll limit reached on this axis: stop dragging the view, but the
          // other axis may still have somewhere to go.
          self.drag_autoscroll_px_per_sec = 0.0;
        } else {
          scrolled = true;
        }
      }
    }

    if scrolling_x {
      self.drag_autoscroll_x_remainder += self.drag_autoscroll_x_px_per_sec * frame;
      let delta_x = px(self.drag_autoscroll_x_remainder.trunc());
      if delta_x != px(0.) {
        self.drag_autoscroll_x_remainder -= delta_x.as_f32();
        let before = self.scroll_x;
        // Bound by the remembered extent, not by this frame's visible rows:
        // scrolling right hides the wide rows, so the freshly measured width
        // shrinks and would pull the view back.
        let max = (self.scroll_extent_x - self.content_viewport_width()).max(px(0.));
        self.scroll_x = (self.scroll_x + delta_x).clamp(px(0.), max);
        if self.scroll_x == before {
          // An edge; nothing further to reveal on this axis.
          self.drag_autoscroll_x_px_per_sec = 0.0;
          self.drag_autoscroll_x_remainder = 0.0;
        } else {
          scrolled = true;
        }
      }
    }

    if !scrolling_x && !scrolling_y {
      // Both axes ran out of room; the next drag move beyond an edge restarts
      // the loop.
      self.is_autoscrolling = false;
      return false;
    }

    if scrolled {
      // The content under the stationary pointer moved, so the selection end
      // has to be re-derived from the same screen position.
      let offset = self.index_for_mouse_position(self.drag_position);
      if offset != self.cursor() {
        self.select_to_drag(offset, cx);
      }
      cx.notify();
    }

    true
  }

  pub(crate) fn on_mouse_down(
    &mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.disabled {
      return;
    }

    // Ignore click-through while the shared context menu is open.
    if self.shared_context_menu_open {
      if self.focus_handle.is_focused(window) {
        self.shared_context_menu_open = false;
      } else if event.button == MouseButton::Left {
        return;
      }
    }

    // Clear inline completion on any mouse interaction.
    self.clear_inline_completion(cx);

    // An empty IME marked range means Esc aborted IME typing; drop it.
    if let Some(ime_marked_range) = &self.ime_marked_range
      && ime_marked_range.is_empty()
    {
      self.ime_marked_range = None;
    }

    // Keep editor focus before opening the shared right-click menu.
    self.focus(window, cx);
    self.selecting = true;
    let offset = self.index_for_mouse_position(event.position);
    self.emit_backend_action(EditorUserAction::MouseDown {
      offset: offset as u64,
      button: EditorPointerButton::from(event.button),
      click_count: event.click_count.min(u8::MAX as usize) as u8,
      shift: event.modifiers.shift,
    });

    if self.handle_click_hover_definition(event, offset, window, cx) {
      return;
    }

    // Triple click to select line.
    if event.button == MouseButton::Left && event.click_count >= 3 {
      self.select_line(offset, window, cx);
      return;
    }

    // Double click to select word.
    if event.button == MouseButton::Left && event.click_count == 2 {
      self.select_word(offset, window, cx);
      return;
    }

    // Right-click keeps cursor/selection synchronized before opening the
    // shared context menu component.
    if event.button == MouseButton::Right {
      self.emit_backend_action(EditorUserAction::ContextMenuRequested {
        offset: offset as u64,
      });
      cx.stop_propagation();
      let selected = self.selected_range.normalized();
      let clicked_in_selection =
        !selected.is_empty() && (selected.contains(&offset) || offset == selected.end);
      if !clicked_in_selection {
        self.move_to(offset, None, cx);
      }

      if self.lsp.definition_provider.is_some() {
        self.handle_hover_definition(offset, window, cx);
      }
      return;
    }

    if event.modifiers.shift {
      self.select_to(offset, cx);
    } else {
      self.move_to(offset, None, cx)
    }
  }

  pub(crate) fn on_mouse_up(
    &mut self, event: &MouseUpEvent, _window: &mut Window, _cx: &mut Context<Self>,
  ) {
    // Both the element-level handler and the window-level gesture listener
    // call this; only a release that ends an active gesture (selection or
    // scrollbar drag) belongs to this editor. The guard also keeps the two
    // call paths idempotent when a release on the editor reaches both.
    if !self.selecting && !self.scrollbar_dragging {
      return;
    }

    // Backend pointer actions belong to the text gesture; a scrollbar drag
    // never emitted a matching `MouseDown`.
    if self.selecting {
      let offset = self.index_for_mouse_position(event.position);
      self.emit_backend_action(EditorUserAction::MouseUp {
        offset: offset as u64,
        button: EditorPointerButton::from(event.button),
      });

      // Emit the final selection state to the backend after a drag selection.
      if !self.selected_range.is_empty() {
        self.emit_backend_action(EditorUserAction::Select {
          range: (self.selected_range.start as u64)..(self.selected_range.end as u64),
          reversed: self.selection_reversed,
        });
      }

      if self.selected_range.is_empty() {
        self.selection_reversed = false;
      }
    }

    self.scrollbar_dragging = false;
    self.selecting = false;
    self.selected_word_range = None;
    self.drag_autoscroll_px_per_sec = 0.0;
    self.drag_autoscroll_x_px_per_sec = 0.0;
    self.drag_autoscroll_remainder = 0.0;
    self.drag_autoscroll_x_remainder = 0.0;
  }

  pub(crate) fn on_mouse_move(
    &mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // While actively dragging out a selection, skip hover/definition/diagnostic
    // work and backend mouse-move notifications to avoid full re-renders on
    // every mouse move.
    if self.selecting {
      return;
    }

    // Show diagnostic popover on mouse move
    let offset = self.index_for_mouse_position(event.position);
    self.emit_backend_action(EditorUserAction::MouseMove {
      offset: offset as u64,
    });

    self.handle_mouse_move(offset, event, window, cx);

    if !self.diagnostics.is_empty() {
      if let Some(diagnostic) = self.diagnostics.for_offset(offset) {
        if let Some(diagnostic_popover) = self.diagnostic_popover.as_ref()
          && diagnostic_popover.read(cx).diagnostic.range == diagnostic.range
        {
          diagnostic_popover.update(cx, |this, cx| {
            this.show(cx);
          });

          return;
        }

        self.diagnostic_popover = Some(DiagnosticPopover::new(diagnostic, cx.entity(), cx));
        cx.notify();
      } else if let Some(diagnostic_popover) = self.diagnostic_popover.as_mut() {
        diagnostic_popover.update(cx, |this, cx| {
          this.check_to_hide(event.position, cx);
        })
      }
    }
  }

  pub(crate) fn on_scroll(
    &mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    // The editor owns the wheel while the pointer is over it; move outside to
    // scroll an ancestor.
    cx.stop_propagation();
    const SCROLL_LINES: i64 = 3;

    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let delta = event.delta.pixel_delta(line_height);
    self.emit_backend_action(EditorUserAction::Scroll {
      delta_x: delta.x.as_f64() as f32,
      delta_y: delta.y.as_f64() as f32,
    });

    // No-wrap mode: a horizontal wheel / trackpad pan scrolls the text
    // sideways, and so does a vertical wheel with Shift held.
    //
    // The platform reports a positive delta for content that should move
    // right/down, i.e. for scrolling *back*. `scroll_x` counts pixels from the
    // start of the lines, so it moves by `-delta` — the same inversion the
    // vertical branch applies through `-ticks * SCROLL_LINES`.
    if !self.soft_wrap {
      let shift = event.modifiers.shift;
      let horizontal = if delta.x.as_f32().abs() > 0.01 {
        Some(-delta.x)
      } else if shift && delta.y.as_f32().abs() > 0.01 {
        Some(-delta.y)
      } else {
        None
      };

      if let Some(delta_x) = horizontal {
        let before = self.scroll_x;
        self.set_scroll_x(self.scroll_x + delta_x, cx);
        if self.scroll_x != before {
          cx.stop_propagation();
          cx.notify();
        }
        return;
      }
    }

    let delta_px = delta.y.as_f32();
    if delta_px.abs() < 0.01 {
      return;
    }

    let line_height_px = line_height.as_f32();
    let ticks = (delta_px / line_height_px).round() as i64;
    let delta_rows = if ticks == 0 {
      if delta_px > 0.0 {
        -SCROLL_LINES
      } else {
        SCROLL_LINES
      }
    } else {
      -ticks * SCROLL_LINES
    };

    if self.scroll_rows(delta_rows, line_height) {
      cx.stop_propagation();
      cx.notify();
    }

    self.diagnostic_popover = None;
  }

  /// Scroll to make the given offset visible.
  ///
  /// When `direction` is `Some`, keeps the edges at the same side.
  pub(crate) fn scroll_to(
    &mut self, offset: usize, direction: Option<MoveDirection>, cx: &mut Context<Self>,
  ) {
    let Some(last_layout) = self.last_layout.as_ref() else {
      return;
    };
    let display_point = self
      .text_wrapper
      .offset_to_display_point(offset.min(self.text.len()));
    let viewport_rows = self.viewport_rows(last_layout.line_height);
    let margin_rows = if direction.is_some() {
      self.scroll_margin_rows
    } else {
      1
    };

    let mut new_top_row = self.top_row;
    if display_point.row < self.top_row.saturating_add(margin_rows) {
      new_top_row = display_point.row.saturating_sub(margin_rows);
    } else if display_point.row.saturating_add(margin_rows)
      >= self.top_row.saturating_add(viewport_rows)
    {
      let keep_rows = viewport_rows.saturating_sub(1);
      new_top_row = display_point
        .row
        .saturating_add(margin_rows)
        .saturating_sub(keep_rows);
    }

    if self.set_top_row(new_top_row, last_layout.line_height) {
      cx.notify();
    }

    self.scroll_to_horizontal(offset, cx);
  }

  /// Scroll horizontally so the cursor (or `offset`) is inside the viewport.
  ///
  /// A no-op while soft wrap is on, because every line then fits the viewport
  /// width.
  fn scroll_to_horizontal(&mut self, offset: usize, cx: &mut Context<Self>) {
    if self.soft_wrap {
      return;
    }

    let Some(last_layout) = self.last_layout.as_ref() else {
      return;
    };
    let margin = CURSOR_SCROLL_MARGIN_X;

    // The caret is `CURSOR_WIDTH` wide, so scrolling it into view means
    // keeping that much room on the right edge.
    let (_, _, Some(position)) = self.line_and_position_for_offset(offset) else {
      return;
    };

    let x = position.x - last_layout.line_number_width + last_layout.scroll_x;
    self.scroll_x_to_range(x, crate::CURSOR_WIDTH, margin, cx);
  }

  pub(crate) fn show_character_palette(
    &mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>,
  ) {
    window.show_character_palette();
  }

  pub(crate) fn on_drag_move(
    &mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>,
  ) {
    if self.text.len() == 0 {
      return;
    }

    if self.last_layout.is_none() {
      return;
    }

    if !self.focus_handle.is_focused(window) {
      return;
    }

    if !self.selecting {
      return;
    }

    self.drag_position = event.position;
    // Beyond the viewport edges the drag keeps going: scroll at a rate
    // proportional to the overshoot and keep extending the selection from the
    // tick loop, even when the pointer stops moving.
    self.update_drag_autoscroll(event.position, window, cx);

    let offset = self.index_for_mouse_position(event.position);
    if offset == self.cursor() {
      return;
    }
    self.select_to_drag(offset, cx);
  }
}
