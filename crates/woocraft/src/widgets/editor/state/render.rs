//! Scrollbar rendering for the editor viewport.
use super::*;

impl InputState {
  pub(crate) fn drag_scrollbar_to(&mut self, position: Point<Pixels>, window: &Window) -> bool {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let viewport_rows = self.viewport_rows(line_height);
    let local_y = position.y - self.input_bounds.origin.y;
    let row = viewport::scrollbar_y_to_top_row(
      local_y,
      self.display_row_count(),
      viewport_rows,
      self.input_bounds.size.height,
    );

    self.set_top_row(row, line_height)
  }

  /// Requests the preview strip for the current scroll position.
  ///
  /// Fit regime (`total <= capacity`): the whole document is requested and
  /// the editor scales it up to fill the track. Windowed regime: a
  /// `capacity`-row window anchored on the thumb's top edge, so the preview
  /// content scrolls up in real time while the thumb stays the global
  /// scrollbar. The window is expressed in the backend's own row space; the
  /// returned strip carries the backend-chosen geometry (width/position).
  fn preview_content(
    &self, backend: &dyn EditorBackend, capacity: usize, thumb_y: Pixels,
  ) -> Option<ScrollbarPreview> {
    if capacity == 0 {
      return None;
    }
    let total = self
      .current_backend_snapshot()
      .map(|snapshot| snapshot.line_count() as usize)
      .unwrap_or(0);
    let anchor = self
      .text_wrapper
      .display_row_to_line_row(self.top_row)
      .map(|(line, _)| line)
      .unwrap_or(0);
    let window = viewport::preview_window(total, capacity, anchor, f32::from(thumb_y));
    Some(backend.scrollbar_preview(window.start as u64..window.end as u64))
  }

  pub(super) fn render_vertical_scrollbar(
    &self, window: &mut Window, cx: &mut Context<Self>,
  ) -> gpui::AnyElement {
    let line_height = self
      .last_layout
      .as_ref()
      .map(|layout| layout.line_height)
      .unwrap_or(window.line_height());
    let total_rows = self.display_row_count();
    let viewport_rows = self.viewport_rows(line_height);
    let track_height = self.input_bounds.size.height;
    let entity = cx.entity().clone();
    let theme = cx.theme();

    // Track geometry, all derived from the size ladder so the bar lines up with
    // the rest of the design system instead of using hand-picked pixels:
    //
    // - the track is as wide as a container is tall,
    // - its inner padding is the container padding,
    // - the thumb is as wide as a component is tall.
    let rem_size = window.rem_size();
    let size = self.size;
    let track_width = size.container_height().to_pixels(rem_size);
    let track_padding = size.container_padding().map(|p| p.to_pixels(rem_size));
    let thumb_width = size.component_height().to_pixels(rem_size);
    let thumb_radius = size.component_radius().to_pixels(rem_size);
    let content_width = (track_width - track_padding.left - track_padding.right).max(px(1.));

    // The rail the thumb travels on is the track minus its padding. Measuring
    // against the padded box is what keeps the thumb inside the rail: the
    // travel distance is `content_height - thumb_h`, so a thumb computed from
    // the unpadded height overshoots the bottom by exactly one padding.
    let content_height = (track_height - track_padding.top - track_padding.bottom).max(px(1.));
    let (thumb_y, thumb_h) =
      viewport::compute_scrollbar_thumb(self.top_row, viewport_rows, total_rows, content_height);

    // A scrollbar borrows a button's states: it rests on the hover layer, and
    // everything from the pointer reaching the bar onward is the pressed one.
    // There is no step past that, because a bar is dragged rather than clicked
    // and released.
    let (indicator_bg, track_bg, track_border) =
      scrollbar_chrome(theme, self.scrollbar_dragging, self.scrollbar_hovered);

    let mut scrollbar = div()
      .id("editor-v-scrollbar")
      .w(track_width)
      .h_full()
      .flex_shrink_0()
      .bg(track_bg)
      .border_l_1()
      .border_color(track_border)
      .relative()
      .px(track_padding.left)
      .py(track_padding.top)
      .on_hover({
        let entity = cx.entity().clone();
        move |hovered, _, cx| {
          entity.update(cx, |this, cx| {
            if this.scrollbar_hovered != *hovered {
              this.scrollbar_hovered = *hovered;
              cx.notify();
            }
          });
        }
      })
      .on_mouse_down(
        MouseButton::Left,
        move |event: &MouseDownEvent, window, cx| {
          entity.update(cx, |this, cx| {
            this.scrollbar_dragging = true;
            if this.drag_scrollbar_to(event.position, window) {
              cx.notify();
            }
            cx.stop_propagation();
          });
        },
      )
      .on_mouse_move({
        let entity = cx.entity().clone();
        move |event: &MouseMoveEvent, window, cx| {
          if !event.dragging() {
            return;
          }

          entity.update(cx, |this, cx| {
            if !this.scrollbar_dragging {
              return;
            }

            if this.drag_scrollbar_to(event.position, window) {
              cx.notify();
            }
            cx.stop_propagation();
          });
        }
      });

    // Preview strip (minimap): the backend provides one line per preview row
    // for a window selected by `preview_window`, plus the strip's own
    // geometry (width/position) so several status strips can share the track.
    // The editor scales the lines to fill the track with cumulative rounding
    // (fit stretches, windowed is 1px per row). The thumb stays the global
    // scrollbar overlaid on top.
    let preview_capacity = f32::from(content_height).ceil().max(0.0) as usize;
    if preview_capacity > 0
      && let Some(backend) = self.backend.as_ref()
      && let Some(preview) = self.preview_content(&**backend, preview_capacity, thumb_y)
      && !preview.lines.is_empty()
    {
      let count = preview.lines.len().min(preview_capacity);
      let scale = preview_capacity as f32 / count.max(1) as f32;
      let heights = viewport::tile_preview_rows(count, scale);
      let mut y = 0usize;
      for (row, line) in preview.lines.iter().take(count).enumerate() {
        let height = heights[row];
        // Fully transparent rows are invisible; skip the element but keep
        // their slot so tiling stays aligned.
        if line.color.a > 0.0 {
          scrollbar = scrollbar.child(
            div()
              .absolute()
              .left(preview.left)
              .w(preview.width)
              .top(px(y as f32))
              .h(px(height as f32))
              .bg(line.color),
          );
        }
        y += height;
      }
    }

    // Minimap-style markers injected by the backend, laid out by
    // `resolve_scrollbar_markers` (priority-based pixel resolution). Backends
    // report logical rows, so translate them through soft-wrap to display
    // rows before mapping onto the track.
    if total_rows > 0
      && let Some(backend_markers) = self.backend.as_ref().map(|b| b.scrollbar_markers())
      && !backend_markers.is_empty()
    {
      let markers: Vec<ScrollbarMarker> = backend_markers
        .into_iter()
        .map(|mut marker| {
          let start = self.text_wrapper.line_row_to_display_row(marker.row) as u64;
          if marker.kind == ScrollbarMarkerKind::Bar {
            let end = self.text_wrapper.line_row_to_display_row(marker.end_row)
              + self.text_wrapper.line_display_rows(marker.end_row);
            marker.row = start;
            marker.end_row = end.saturating_sub(1) as u64;
          } else {
            marker.row = start;
            marker.end_row = start;
          }
          marker
        })
        .collect();
      let resolved =
        marker::resolve_scrollbar_markers(&markers, total_rows, content_width, content_height);
      for item in resolved {
        scrollbar = scrollbar.child(
          div()
            .absolute()
            .left(item.left)
            .top(item.top)
            .w(item.width)
            .h(item.height)
            .rounded_full()
            .bg(item.color),
        );
      }
    }

    if total_rows > viewport_rows {
      // Centre the thumb in the padded track, so it reads as a capsule floating
      // on the rail rather than filling it.
      let thumb_left = track_padding.left + (content_width - thumb_width).max(px(0.)) / 2.;
      scrollbar = scrollbar.child(
        div()
          .id("editor-v-scrollbar-thumb")
          .absolute()
          .left(thumb_left)
          .w(thumb_width)
          .top(track_padding.top + thumb_y)
          .h(thumb_h)
          .rounded(thumb_radius)
          .bg(indicator_bg)
          // Hovering the pill itself emphasises it, not just the track: the
          // shared bar grows and brightens the thumb under the pointer, and
          // pointing at a thumb reads as "grab this", not as "the track is
          // under the pointer".
          .on_hover({
            let entity = cx.entity().clone();
            move |hovered, _, cx| {
              entity.update(cx, |this, cx| {
                if this.scrollbar_hovered != *hovered {
                  this.scrollbar_hovered = *hovered;
                  cx.notify();
                }
              });
            }
          }),
      );
    }

    scrollbar.into_any_element()
  }

  /// The horizontal scrollbar shown under the text in no-wrap mode.
  ///
  /// This reuses the shared [`Scrollbar`] element so the thumb, hover and drag
  /// behaviour match every other scroll region in the crate. The vertical bar
  /// stays hand-drawn, because it also carries the minimap-style backend
  /// markers and preview strip.
  pub(super) fn render_horizontal_scrollbar(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> Option<gpui::AnyElement> {
    if self.soft_wrap {
      return None;
    }

    // The widest line of the whole document, not the width measured from the
    // visible rows: in no-wrap mode the overflowing rows are the ones scrolled
    // off, so a per-frame measurement stops overflowing exactly when the bar is
    // needed most. `scroll_extent_x` is the high-water mark for the current
    // text (see `ViewportElement::paint`).
    let content_width = self.scroll_extent_x.max(
      self
        .last_layout
        .as_ref()
        .map(|layout| layout.visible_content_width)
        .unwrap_or(px(0.)),
    );
    if content_width <= self.content_viewport_width() {
      return None;
    }
    // A drag the user made on the thumb is reported back through the shared
    // cell, because `ScrollbarHandle` callbacks get no `App`. Consume it before
    // publishing, so the drag is not overwritten by this frame's value.
    if let Some(dragged) = self.h_scrollbar_handle.take_drag()
      && dragged != self.scroll_x
    {
      self.set_scroll_x(dragged, cx);
    }
    self.h_scrollbar_handle.sync(self.scroll_x, content_width);

    let handle = self.h_scrollbar_handle.clone();
    // Leave room for the vertical bar when it owns a column, so the two never
    // overlap in the corner.
    let has_vertical = self.vertical_scrollbar;
    let vertical_width = viewport::vertical_scrollbar_width(self.size, window.rem_size());

    Some(
      div()
        .id("editor-h-scrollbar")
        .absolute()
        .left_0()
        .right(if has_vertical { vertical_width } else { px(0.) })
        .bottom_0()
        .h(Scrollbar::width())
        // No `.relative()` here: it would overwrite the `absolute` above (both
        // set `position`), and an absolute box is already a positioned
        // ancestor for the bar inside it. As a relative box the wrapper stayed
        // at its static position below the text, where `overflow_hidden`
        // clipped the bar away entirely.
        .child(
          Scrollbar::horizontal(&handle)
            .id("editor-h-scrollbar-bar")
            .scroll_size(gpui::size(
              content_width,
              // The bar only reads the axis it draws, so the other dimension is
              // irrelevant; pass the viewport height for clarity.
              self.input_bounds.size.height,
            )),
        )
        .into_any_element(),
    )
  }
}
