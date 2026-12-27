//! `ColorPickerState`: the picker's value, drag and cache state.

use super::{
  model::{
    ChannelGradient, ChannelGradientStop, ColorPickerEvent, ColorPickerHct, ColorPickerValue,
    PickerChannel, build_channel_gradient, hct_from_rgba, is_complete_eight_hex_input,
    is_enter_committable_hex_input, parse_complete_eight_hex_color, parse_hex_color, resolve_value,
    rgba_to_hex, sanitize_hct,
  },
  plane::{Plane, PlaneKind, PlaneRequest, plane_key, plane_sizes},
  render::channel_pointer_travel,
  *,
};

impl Default for ColorPickerState {
  fn default() -> Self {
    Self::new()
  }
}

impl ColorPickerState {
  /// Creates a new color picker state with a default blue color.
  ///
  /// Default color is a medium-saturation blue at body-text tone
  /// (`ColorPickerHct { hue: 248, chroma: 48, tone: 45, alpha: 1 }`).
  pub fn new() -> Self {
    let value = ColorPickerHct::default();
    Self {
      value,
      resolved: resolve_value(value),
      channel_bounds: [Bounds::default(); 4],
      dragging: None,
      plane_kind: PlaneKind::HueChroma,
      gradient_cache: [None, None, None, None],
      plane_cache: [None, None, None],
      pending_plane: [None, None, None],
      plane_worker_running: [false, false, false],
      hex_input: None,
      hex_input_dirty: false,
      _hex_input_subscription: None,
    }
  }

  /// Sets the initial color value in HCT color space.
  ///
  /// Call before rendering to start with a specific color. Values are clamped
  /// to valid ranges (lightness 0..1, chroma 0..0.4, hue 0..360, alpha 0..1).
  pub fn default_value(mut self, value: ColorPickerHct) -> Self {
    self.value = sanitize_hct(value);
    self.resolved = resolve_value(self.value);
    self
  }

  /// Updates the color to the specified HCT value, emitting Change event.
  ///
  /// Use this to programmatically set the color (e.g., from external input).
  /// If the value hasn't changed, no event is emitted. All values are clamped
  /// to valid ranges.
  pub fn set_hct(&mut self, value: ColorPickerHct, cx: &mut Context<Self>) {
    let next = sanitize_hct(value);
    if self.value == next {
      return;
    }
    self.value = next;
    self.resolved = resolve_value(next);
    cx.emit(ColorPickerEvent::Change(self.value()));
    cx.notify();
  }

  /// Returns the current color in HCT color space.
  pub fn hct(&self) -> ColorPickerHct {
    self.value
  }

  /// Returns the complete current color with all color space representations.
  ///
  /// Includes RGBA hex (8-digit), RGBA normalized values, HCT, and HSLA.
  /// Clones the cache maintained by [`Self::set_hct`] instead of re-running
  /// color space conversions.
  pub fn value(&self) -> ColorPickerValue {
    self.resolved.value.clone()
  }

  /// Returns the opt hex input field entity (if it has been created).
  pub fn hex_input(&self) -> Option<Entity<InputState>> {
    self.hex_input.clone()
  }

  pub(super) fn ensure_hex_input(
    &mut self, window: &mut Window, cx: &mut Context<Self>,
  ) -> Entity<InputState> {
    if let Some(hex_input) = &self.hex_input {
      return hex_input.clone();
    }

    let initial_hex = self.resolved.value.rgba_hex.to_string();
    let hex_input = cx.new(|cx| {
      InputState::text_field(cx)
        .placeholder(t!("color_picker.hex_placeholder"))
        .default_value(initial_hex.clone())
    });
    // Subscribing in-window lets the input event handler sync the display
    // right after a committed hex value is applied.
    let subscription = cx.subscribe_in(&hex_input, window, Self::on_hex_input_event);
    self.hex_input = Some(hex_input.clone());
    self._hex_input_subscription = Some(subscription);
    hex_input
  }

  /// Rewrites the hex input display to the canonical hex of the current value
  /// unless the user is mid-edit. Guards by comparing the displayed text with
  /// the expected value, so programmatic writes need no event bookkeeping.
  pub fn sync_hex_input_display(&mut self, window: &mut Window, cx: &mut Context<Self>) {
    let expected = self.resolved.value.rgba_hex.to_string();
    let hex_input = self.ensure_hex_input(window, cx);
    let current = hex_input.read(cx).value().to_string();
    if current == expected {
      self.hex_input_dirty = false;
      return;
    }
    // Preserve raw text while user is still editing.
    if self.hex_input_dirty {
      return;
    }

    hex_input.update(cx, |input, cx| {
      input.set_value(expected, window, cx);
    });
  }

  /// Returns the gradient color table for `channel`, rebuilding it only when
  /// an HCT component the gradient depends on has changed.
  pub(super) fn channel_gradient(&mut self, channel: PickerChannel) -> Arc<[ChannelGradientStop]> {
    let cache_key = channel.gradient_cache_key(self.value);
    let current = self.value;
    let cache = &mut self.gradient_cache[channel.index()];
    match cache {
      Some(entry) if entry.key == cache_key => entry.colors.clone(),
      _ => {
        let colors: Arc<[ChannelGradientStop]> =
          build_channel_gradient(channel, current, &self.resolved).into();
        *cache = Some(ChannelGradient {
          key: cache_key,
          colors: colors.clone(),
        });
        colors
      }
    }
  }

  /// Returns the 2-D plane to paint for `kind`, sampling off the UI thread.
  ///
  /// A cache hit returns the existing bitmap. On a miss the previous slice for
  /// the slot stays on screen while the new one is built; only the first paint
  /// before any slice exists is transparent. Requests are coalesced per slot
  /// (the latest slice replaces any not-yet-started one) and dragging samples
  /// at a lower resolution, so pointer moves never queue a backlog of full
  /// sweeps and the chart updates continuously until the drag ends.
  pub(super) fn request_plane(
    &mut self, kind: PlaneKind, width: usize, height: usize, cx: &mut Context<Self>,
  ) -> Arc<Plane> {
    let preview = self.dragging.is_some();
    let ((width, height), (sample_width, sample_height)) = plane_sizes(width, height, preview);
    let (key, slot) = plane_key(kind, &self.value, width, height, preview);

    if let Some((cached, plane)) = &self.plane_cache[slot]
      && *cached == key
    {
      return plane.clone();
    }

    // Keep the last slice for this slot visible while the new one is sampled;
    // dragging must never blank the chart between pointer moves.
    let fallback = self.plane_cache[slot]
      .as_ref()
      .map(|(_, plane)| plane.clone())
      .unwrap_or_else(|| Arc::new(Plane::empty(width, height)));

    let request = PlaneRequest {
      kind,
      key,
      current: self.value,
      width,
      height,
      sample_width,
      sample_height,
    };
    let already_pending = self.pending_plane[slot]
      .as_ref()
      .is_some_and(|pending| pending.key == key);
    if !already_pending {
      // Replace any not-yet-started request: only the latest slice matters.
      self.pending_plane[slot] = Some(request);
      if !self.plane_worker_running[slot] {
        self.plane_worker_running[slot] = true;
        spawn_plane_worker(cx, slot);
      }
    }

    fallback
  }

  /// Which plane is shown right now.
  ///
  /// A drag switches the view to the plane of the axes it is *not* changing, so
  /// the chart answers "where am I" for the axis in motion; the view then stays
  /// put until another slider is dragged.
  pub(super) fn shown_plane(&mut self) -> PlaneKind {
    if let Some(channel) = self.dragging {
      self.plane_kind = PlaneKind::for_channel(channel);
    }
    self.plane_kind
  }

  pub(super) fn set_channel_bounds(&mut self, channel: PickerChannel, bounds: Bounds<Pixels>) {
    self.channel_bounds[channel.index()] = bounds;
  }

  fn set_channel_by_position(
    &mut self, channel: PickerChannel, position: Point<Pixels>, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let bounds = self.channel_bounds[channel.index()];
    let rem_size = window.rem_size();
    let travel = channel_pointer_travel(bounds, rem_size);
    if travel.size.width <= px(0.) {
      return;
    }

    let ratio = ((position.x - travel.left()) / travel.size.width).clamp(0.0, 1.0);
    let mut next = self.value;
    channel.assign(&mut next, channel.value_from_ratio(ratio));
    self.set_hct(next, cx);
    self.sync_hex_input_display(window, cx);
  }

  /// Starts a channel gesture: the channel takes the pressed pointer at
  /// `position` and keeps following it until the button is released, wherever
  /// the pointer goes.
  pub(super) fn begin_channel_drag(
    &mut self, channel: PickerChannel, position: Point<Pixels>, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    self.dragging = Some(channel);
    self.set_channel_by_position(channel, position, window, cx);
    // Notify unconditionally: the rebuilt track must know it owns the gesture
    // even when the value itself did not change.
    cx.notify();
  }

  /// Steers the dragged channel to `position`.
  ///
  /// The position may lie outside the track — including outside the window —
  /// in which case the value saturates at the corresponding end of the range.
  /// Moves for a channel that does not own the gesture are ignored, so a stale
  /// drag can never steer another channel.
  pub(super) fn drag_channel_to(
    &mut self, channel: PickerChannel, position: Point<Pixels>, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    if self.dragging != Some(channel) {
      return;
    }

    self.set_channel_by_position(channel, position, window, cx);
  }

  /// Ends the channel gesture, if one is in flight.
  pub(super) fn end_channel_drag(&mut self, cx: &mut Context<Self>) {
    if self.dragging.take().is_some() {
      cx.notify();
    }
  }

  fn on_hex_input_event(
    &mut self, state: &Entity<InputState>, event: &InputEvent, window: &mut Window,
    cx: &mut Context<Self>,
  ) {
    let input = state.read(cx).value().to_string();
    let parsed = match event {
      InputEvent::Change => {
        self.hex_input_dirty = true;
        if !is_complete_eight_hex_input(&input) {
          return;
        }
        parse_complete_eight_hex_color(&input)
      }
      InputEvent::PressEnter { .. } => {
        if !is_enter_committable_hex_input(&input) {
          return;
        }
        parse_hex_color(&input)
      }
      _ => return,
    };

    let Some(rgba) = parsed else {
      return;
    };

    // Skip edits that already denote the current color. Programmatic display
    // syncs write exactly the canonical hex of the current value, so this
    // swallows their echoes without an event counter.
    if rgba_to_hex(rgba) == *self.resolved.value.rgba_hex {
      self.hex_input_dirty = false;
      return;
    }

    self.hex_input_dirty = false;
    let next = hct_from_rgba(rgba, self.value.hue);
    self.set_hct(next, cx);
    self.sync_hex_input_display(window, cx);
  }
}

/// One background worker per slot drains the latest request, coalescing pointer
/// moves instead of spawning a new sweep for every event.
fn spawn_plane_worker(cx: &mut Context<ColorPickerState>, slot: usize) {
  cx.spawn(async move |this, cx| {
    loop {
      let Some(request) = this
        .update(cx, |state, _| state.pending_plane[slot].take())
        .ok()
        .flatten()
      else {
        let _ = this.update(cx, |state, _| state.plane_worker_running[slot] = false);
        break;
      };

      let PlaneRequest {
        kind,
        key,
        current,
        width,
        height,
        sample_width,
        sample_height,
      } = request;
      let plane = cx
        .background_executor()
        .spawn(async move {
          Arc::new(Plane::sample(kind, current, sample_width, sample_height).resized(width, height))
        })
        .await;

      let keep_running = this
        .update(cx, |state, cx| {
          state.plane_cache[slot] = Some((key, plane));
          cx.notify();
          if state.pending_plane[slot].is_some() {
            true
          } else {
            state.plane_worker_running[slot] = false;
            false
          }
        })
        .unwrap_or(false);
      if !keep_running {
        break;
      }
    }
  })
  .detach();
}

impl EventEmitter<ColorPickerEvent> for ColorPickerState {}
