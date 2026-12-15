//! The channel slider rows and the 1-D gradient tracks they paint, plus the
//! window-level listeners that keep an in-flight channel gesture alive.

use super::{
  model::{
    ChannelGradientStop, ColorPickerHct, PickerChannel, format_channel_value, is_out_of_gamut,
    to_hct,
  },
  plane::{ROW_GAP_EM, TRACK_PAD_EM},
  *,
};

pub(super) fn render_channel_row(
  channel: PickerChannel, state: &Entity<ColorPickerState>, size: Size, cx: &mut App,
) -> impl IntoElement {
  // Refresh (or reuse) the cached gradient color table for this channel so
  // painting below never re-runs color space conversions.
  let (current_hct, value, stops) = state.update(cx, |state, _| {
    let current_hct = state.hct();
    (
      current_hct,
      channel.value(current_hct),
      state.channel_gradient(channel),
    )
  });
  let out_of_gamut = is_out_of_gamut(current_hct);

  // Only the channel that was actually clamped says so. A channel whose value
  // survived the gamut mapping keeps its single figure: showing an arrow with
  // the same number on both sides would suggest a change that did not happen.
  let achieved = out_of_gamut.then(|| {
    // `to_hct` re-reads the produced color, so its chroma is what the display
    // can actually show; hue and tone come through unchanged.
    let produced = to_hct(current_hct);
    channel.value(ColorPickerHct {
      hue: produced.hue() as f32,
      chroma: produced.chroma() as f32,
      tone: produced.tone().value() as f32,
      alpha: current_hct.alpha,
    })
  });
  let clamped = achieved.filter(|achieved| (achieved - value).abs() > 0.5);

  // One label per row: either the value, or `requested → achieved` when the
  // gamut forced it down.
  let label = match clamped {
    Some(achieved) => format!(
      "{} → {}",
      format_channel_value(channel, value),
      format_channel_value(channel, achieved),
    ),
    None => format_channel_value(channel, value),
  };

  let state_for_bounds = state.clone();
  let state_for_down = state.clone();
  let state_for_idle_move = state.clone();
  let state_for_paint = state.clone();
  let entity_id = state.entity_id();
  let channel_id = ElementId::from(("color-picker-channel", entity_id));
  let ratio = channel.normalized_value(current_hct);

  v_flex()
    .gap(rems(ROW_GAP_EM))
    .child(
      h_flex()
        .w_full()
        .justify_between()
        .text_size(size.text_size())
        .text_color(cx.theme().muted_foreground)
        .child(t!(channel.i18n_key()))
        .child(
          h_flex().items_center().gap(rems(0.375)).child(
            div()
              .text_color(if clamped.is_some() {
                cx.theme().warning
              } else {
                cx.theme().muted_foreground
              })
              .child(SharedString::from(label)),
          ),
        ),
    )
    .child(
      div()
        .id((channel_id, channel.id_label()))
        .relative()
        .h(size.track_height() + rems(TRACK_PAD_EM))
        .w_full()
        .rounded(cx.theme().radius)
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .on_prepaint(move |bounds, _, cx| {
          state_for_bounds.update(cx, |state, _| {
            state.set_channel_bounds(channel, bounds);
          });
        })
        .on_mouse_down(
          MouseButton::Left,
          move |event: &MouseDownEvent, window, cx| {
            state_for_down.update(cx, |state, cx| {
              state.begin_channel_drag(channel, event.position, window, cx);
            });
            cx.stop_propagation();
          },
        )
        // Safety net: if the release itself was missed (e.g. it happened
        // outside the window), clear the gesture on the next unpressed move
        // over the track.
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx| {
          if event.pressed_button.is_none() {
            state_for_idle_move.update(cx, |state, cx| state.end_channel_drag(cx));
          }
        })
        .child(
          canvas(
            move |_, _, _| {},
            move |bounds, _, window, cx| {
              paint_channel(&stops, ratio, bounds, window, cx);
              paint_channel_drag_listeners(channel, &state_for_paint, window, cx);
            },
          )
          .absolute()
          .size_full(),
        ),
    )
}

/// Installs the window-level listeners that keep a channel gesture alive while
/// the pointer is anywhere — outside the track, outside the popover, even
/// outside the window.
///
/// An element's own `on_mouse_move` only fires while it is hovered, so a drag
/// used to stop the moment the pointer left the track. These listeners are
/// registered during paint and only while a gesture is in flight, so no cost is
/// paid while the picker is idle, and they see every move the window receives
/// for the rest of the gesture.
fn paint_channel_drag_listeners(
  channel: PickerChannel, state: &Entity<ColorPickerState>, window: &mut Window, cx: &mut App,
) {
  if state.read(cx).dragging != Some(channel) {
    return;
  }

  window.on_mouse_event({
    let state = state.clone();
    move |event: &MouseMoveEvent, phase, window, cx| {
      if phase != DispatchPhase::Bubble {
        return;
      }

      if event.pressed_button == Some(MouseButton::Left) {
        state.update(cx, |state, cx| {
          state.drag_channel_to(channel, event.position, window, cx);
        });
        cx.stop_propagation();
      } else {
        // A release outside the window never reaches the track: the first
        // move without a pressed button ends the gesture instead.
        state.update(cx, |state, cx| state.end_channel_drag(cx));
      }
    }
  });

  window.on_mouse_event({
    let state = state.clone();
    move |_: &MouseUpEvent, phase, _, cx| {
      if phase != DispatchPhase::Bubble {
        return;
      }

      state.update(cx, |state, cx| state.end_channel_drag(cx));
    }
  });

  // A gesture cannot survive a new press somewhere else. This also clears a
  // gesture left behind when the popover closed mid-drag, so it cannot steer a
  // channel from a later, unrelated drag. A press on the owning track is left
  // alone: the track itself restarts the gesture there.
  window.on_mouse_event({
    let state = state.clone();
    move |event: &MouseDownEvent, phase, _, cx| {
      if phase != DispatchPhase::Bubble {
        return;
      }

      let bounds = state.read(cx).channel_bounds[channel.index()];
      if bounds.contains(&event.position) {
        return;
      }

      state.update(cx, |state, cx| state.end_channel_drag(cx));
    }
  });
}

/// The x-range the indicator's centre travels over.
///
/// Inset by half the painted indicator width (bar plus outline) on each side,
/// so the indicator never leaves the track at either end while the pointer can
/// still reach both ends of the range.
pub(super) fn channel_pointer_travel(bounds: Bounds<Pixels>, rem_size: Pixels) -> Bounds<Pixels> {
  let inset = pointer_half_width(rem_size);
  let travel_width = bounds.size.width - inset * 2.0;
  Bounds::new(
    point(bounds.origin.x + inset, bounds.origin.y),
    size(travel_width.max(px(0.)), bounds.size.height),
  )
}

/// Half the painted width of the indicator: the bar plus its outline on either
/// side.
fn pointer_half_width(rem_size: Pixels) -> Pixels {
  POINTER_WIDTH.to_pixels(rem_size) / 2.0 + POINTER_OUTLINE
}

/// The indicator for `ratio`: its colour-filled bar and its outline.
///
/// The outline colour is picked from `outline`, which callers pass as the
/// neutral grey most distinct from the bar's own colour — the indicator sits on
/// an arbitrary colour from the gradient, so a fixed theme foreground would
/// vanish over parts of the track.
fn channel_indicator(
  stops: &[ChannelGradientStop], ratio: f32, bounds: Bounds<Pixels>, rem_size: Pixels,
  outline: Hsla,
) -> (PaintQuad, PaintQuad) {
  let bar_width = POINTER_WIDTH.to_pixels(rem_size);
  let outline_width = POINTER_OUTLINE;
  let radius = POINTER_RADIUS.to_pixels(rem_size);
  let travel = channel_pointer_travel(bounds, rem_size);
  let center_x = travel.origin.x + travel.size.width * ratio;

  // The whole indicator — bar plus outline — is `track height - 0.25em` tall
  // and vertically centred, so the bar itself is the outline width shorter at
  // each end.
  let total_height = (bounds.size.height - POINTER_INSET.to_pixels(rem_size) * 2.0).max(px(0.));
  let bar_height = (total_height - outline_width * 2.0).max(px(0.));
  let bar = Bounds::new(
    point(
      center_x - bar_width / 2.0,
      bounds.center().y - bar_height / 2.0,
    ),
    size(bar_width, bar_height),
  );
  let ring = Bounds::new(
    point(bar.origin.x - outline_width, bar.origin.y - outline_width),
    size(
      bar.size.width + outline_width * 2.0,
      bar.size.height + outline_width * 2.0,
    ),
  );

  // Each quad is clamped on its own: the outline is larger than the bar, so it
  // takes a larger radius, and both stay pill-shaped at any track height.
  let bar_radius = Corners::all(radius).clamp_radii_for_quad_size(bar.size);
  let ring_radius = Corners::all(radius + outline_width).clamp_radii_for_quad_size(ring.size);

  (
    fill(bar, channel_color_at(stops, ratio)).corner_radii(bar_radius),
    fill(ring, Hsla::transparent_black())
      .corner_radii(ring_radius)
      .border_widths(outline_width)
      .border_color(outline),
  )
}

fn paint_channel(
  stops: &[ChannelGradientStop], ratio: f32, bounds: Bounds<Pixels>, window: &mut Window,
  cx: &mut App,
) {
  let rem_size = window.rem_size();
  let warning_line_thickness = WARNING_LINE_THICKNESS.to_pixels(rem_size);

  for (stop, segment) in stops
    .iter()
    .zip(channel_segments(stops.len(), bounds, rem_size))
  {
    let color = stop_color(stop);
    window.paint_quad(fill(segment, color));
    if stop.out_of_gamut {
      let warning_segment = Bounds::new(
        point(segment.origin.x, bounds.bottom() - warning_line_thickness),
        size(segment.size.width, warning_line_thickness),
      );
      window.paint_quad(fill(warning_segment, cx.theme().warning));
    }
  }

  // The indicator is a bar inset from the track's top and bottom, filled with
  // the color the track has at that spot so it reads as part of the gradient.
  // Its outline is a neutral grey chosen for contrast against that same color:
  // the bar sits on an arbitrary point of the gradient, so one fixed theme
  // colour would disappear over part of the track.
  let indicator_color = channel_color_at(stops, ratio);
  let outline = contrasting_neutral(indicator_color);
  let (indicator_fill, indicator_outline) =
    channel_indicator(stops, ratio, bounds, rem_size, outline);
  window.paint_quad(indicator_fill);
  window.paint_quad(indicator_outline);
}

/// The x-bounds of each gradient segment, laid out over the indicator's travel
/// range so a ratio maps to the same x for the gradient and the indicator.
///
/// The two outer segments are stretched past the track's ends: the track clips
/// that overhang, and the extra end color keeps its rounded corners from
/// leaving a sliver of background next to the indicator when it sits at an end.
fn channel_segments(steps: usize, bounds: Bounds<Pixels>, rem_size: Pixels) -> Vec<Bounds<Pixels>> {
  let steps = steps.max(1);
  let edge_padding = TRACK_EDGE_PADDING.to_pixels(rem_size);
  let travel = channel_pointer_travel(bounds, rem_size);

  (0..steps)
    .map(|ix| {
      let start_ratio = ix as f32 / steps as f32;
      let end_ratio = (ix + 1) as f32 / steps as f32;

      let mut x = travel.origin.x + travel.size.width * start_ratio;
      let mut next_x = travel.origin.x + travel.size.width * end_ratio;
      if ix == 0 {
        x = bounds.left() - edge_padding;
      }
      if ix + 1 == steps {
        next_x = bounds.right() + edge_padding;
      }

      Bounds::new(
        point(x, bounds.origin.y),
        size((next_x - x).max(px(1.)), bounds.size.height),
      )
    })
    .collect()
}

/// The gradient color at `ratio`, sampled from the same table the track paints
/// with, so the indicator matches the pixel under it.
fn channel_color_at(stops: &[ChannelGradientStop], ratio: f32) -> Hsla {
  let steps = stops.len().max(1);
  let index = (ratio.clamp(0.0, 1.0) * steps as f32) as usize;
  stop_color(&stops[index.min(steps - 1)])
}

fn stop_color(stop: &ChannelGradientStop) -> Hsla {
  Hsla::from(gpui::Rgba {
    r: stop.rgba.r,
    g: stop.rgba.g,
    b: stop.rgba.b,
    a: stop.rgba.a,
  })
}
