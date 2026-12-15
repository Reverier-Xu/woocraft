//! Color picker behaviour tests, moved verbatim from the single-file module.

use std::ops::Deref as _;

use gpui::{
  Context, IntoElement, Modifiers, MouseButton, Pixels, Render, TestAppContext, VisualTestContext,
  Window, point, px,
};

use super::{
  model::{
    PickerChannel, build_channel_gradient, parse_complete_eight_hex_color, parse_hex_color,
    resolve_value, rgba_to_hex,
  },
  plane::{Plane, PlaneAxis, PlaneKind, capped_plane_size, plane_key},
  render::render_channel_row,
  *,
};
use crate::Theme;

fn sample_hct() -> ColorPickerHct {
  ColorPickerHct {
    hue: 248.0,
    chroma: 48.0,
    tone: 45.0,
    alpha: 1.0,
  }
}

fn gradient_channels() -> [PickerChannel; 4] {
  [
    PickerChannel::Tone,
    PickerChannel::Chroma,
    PickerChannel::Hue,
    PickerChannel::Alpha,
  ]
}

#[test]
fn plane_follows_the_dragged_slider() {
  // The plane explains the two axes the dragged slider does not control.
  assert_eq!(
    PlaneKind::for_channel(PickerChannel::Tone),
    PlaneKind::HueChroma
  );
  assert_eq!(
    PlaneKind::for_channel(PickerChannel::Chroma),
    PlaneKind::HueTone
  );
  assert_eq!(
    PlaneKind::for_channel(PickerChannel::Hue),
    PlaneKind::ChromaTone
  );
  // Alpha has no plane; it keeps the default view.
  assert_eq!(
    PlaneKind::for_channel(PickerChannel::Alpha),
    PlaneKind::HueChroma
  );
}

#[test]
fn the_plane_shown_during_a_drag_explains_the_other_two_axes() {
  // Dragging an axis shows the plane of the two axes it is *not* setting, so
  // the chart answers "where does this value sit" for the dimensions the drag
  // leaves alone.
  for (channel, kind) in [
    (PickerChannel::Tone, PlaneKind::HueChroma),
    (PickerChannel::Chroma, PlaneKind::HueTone),
    (PickerChannel::Hue, PlaneKind::ChromaTone),
    // Alpha has no plane of its own.
    (PickerChannel::Alpha, PlaneKind::HueChroma),
  ] {
    assert_eq!(PlaneKind::for_channel(channel), kind);
  }
}

#[test]
fn a_plane_is_reused_until_its_fixed_axis_moves() {
  let mut state = ColorPickerState::new();

  // Idle, the plane is hue/chroma and holds tone.
  let kind = state.shown_plane();
  assert_eq!(kind, PlaneKind::HueChroma);
  assert_eq!(kind.fixed_axis(), PlaneAxis::Tone);
  let first = state.plane_at(kind, 64, 64);

  // Moving a drawn axis leaves the bitmap valid: the plane sweeps it.
  state.value.hue += 30.0;
  state.value.chroma += 10.0;
  let after_drawn = state.plane_at(kind, 64, 64);
  assert!(
    Arc::ptr_eq(&first, &after_drawn),
    "moving a drawn axis must not resample"
  );

  // Moving the fixed axis invalidates it: that is a different slice.
  state.value.tone += 5.0;
  let after_fixed = state.plane_at(kind, 64, 64);
  assert!(
    !Arc::ptr_eq(&first, &after_fixed),
    "moving the fixed axis must resample"
  );
}

#[test]
fn the_plane_stays_after_a_drag_ends() {
  let mut state = ColorPickerState::new();
  assert_eq!(state.shown_plane(), PlaneKind::HueChroma);

  // Dragging hue switches to chroma/tone...
  state.dragging = Some(PickerChannel::Hue);
  let kind = state.shown_plane();
  let dragged = state.plane_at(kind, 64, 64);
  assert_eq!(kind, PlaneKind::ChromaTone);

  // ...and releasing keeps it, so the user is not thrown back to the default
  // view the moment they let go.
  state.dragging = None;
  let kind = state.shown_plane();
  let released = state.plane_at(kind, 64, 64);
  assert_eq!(kind, PlaneKind::ChromaTone);
  assert!(
    Arc::ptr_eq(&dragged, &released),
    "releasing must not rebuild the plane"
  );

  // A later drag of another slider moves the view again.
  state.dragging = Some(PickerChannel::Chroma);
  assert_eq!(state.shown_plane(), PlaneKind::HueTone);
}

#[test]
fn plane_resolution_is_capped_for_high_dpi_displays() {
  // A 2×/3× display asks for the plot in device pixels; the sampler caps
  // both axes so the sweep is bounded regardless of scale, while preserving
  // the aspect ratio of the requested box.
  assert_eq!(capped_plane_size(64, 64), (64, 64));
  assert_eq!(capped_plane_size(451, 451), (256, 256));
  assert_eq!(capped_plane_size(902, 902), (256, 256));
  assert_eq!(capped_plane_size(512, 256), (256, 128));
  assert_eq!(capped_plane_size(1, 1), (1, 1));
  assert_eq!(capped_plane_size(0, 0), (1, 1));

  // A capped request produces a bitmap no larger than the cap, which paint
  // then upscales to the plot.
  let plane = Plane::sample(
    PlaneKind::HueChroma,
    sample_hct(),
    capped_plane_size(900, 900).0,
    capped_plane_size(900, 900).1,
  );
  assert_eq!(plane.width, 256);
  assert_eq!(plane.height, 256);
  assert_eq!(plane.rgba.len(), 256 * 256 * 4);
}

#[test]
fn plane_cache_key_depends_only_on_the_fixed_axis() {
  let current = sample_hct();
  let (key, slot) = plane_key(PlaneKind::HueChroma, &current, 64, 64);
  assert_eq!(slot, 0);

  // Sweeping a drawn axis (hue/chroma) keeps the key: the plane already
  // sweeps it.
  let mut drawn = current;
  drawn.hue += 30.0;
  drawn.chroma += 10.0;
  assert_eq!(plane_key(PlaneKind::HueChroma, &drawn, 64, 64).0, key);

  // Moving the fixed axis (tone) is a different slice.
  let mut fixed = current;
  fixed.tone += 5.0;
  assert_ne!(plane_key(PlaneKind::HueChroma, &fixed, 64, 64).0, key);
}

#[test]
fn marker_matches_the_gamut_it_is_drawn_in() {
  // The reported bug: #22F583 is a legal sRGB colour, but its marker sat
  // outside the sRGB boundary because the plane sampled with tone passed as
  // CAM16's J.
  let conditions = ViewingConditions::default();
  let srgb = woocraft_colors::Srgb::from_hex("#22F583FF").unwrap();
  let hct = Hct::from_srgb(srgb);

  // The colour itself is inside both gamuts.
  let cam = Cam16::from_srgb(srgb, &conditions);
  assert!(woocraft_colors::in_srgb(cam.to_xyz(&conditions)));

  // And the same coordinates, sampled the way the plane samples them, land
  // in the same place.
  let xyz = Cam16::xyz_from_hct(hct.tone().value(), hct.chroma(), hct.hue(), &conditions);
  assert!(
    woocraft_colors::in_srgb(xyz),
    "the plane's own sampling puts {} outside sRGB, so its marker would drift out",
    srgb.to_hex()
  );
  assert!(woocraft_colors::in_p3(xyz));
}

#[test]
fn plane_marks_both_gamuts() {
  let plane = Plane::sample(
    PlaneKind::HueChroma,
    ColorPickerHct {
      hue: 0.0,
      chroma: 0.0,
      tone: 50.0,
      alpha: 1.0,
    },
    96,
    96,
  );
  let srgb_out = plane.outside_srgb.iter().filter(|v| **v == 1).count();
  let p3_out = plane.outside_p3.iter().filter(|v| **v == 1).count();

  assert!(
    srgb_out > 0,
    "the plane should show colours sRGB cannot hold"
  );
  assert!(
    p3_out < srgb_out,
    "P3 is wider than sRGB, so fewer samples may fall outside it"
  );
  assert!(p3_out > 0, "very saturated requests should still leave P3");
  assert_eq!(plane.rgba.len(), plane.width * plane.height * 4);
}

#[test]
fn parse_hex_color_supports_short_and_long_forms() {
  let white = parse_hex_color("#FFFFFFFF").expect("8-digit hex parses");
  assert_eq!(
    white,
    ColorPickerRgba {
      r: 1.0,
      g: 1.0,
      b: 1.0,
      a: 1.0
    }
  );

  let black = parse_hex_color("000").expect("3-digit hex parses");
  assert_eq!(
    black,
    ColorPickerRgba {
      r: 0.0,
      g: 0.0,
      b: 0.0,
      a: 1.0
    }
  );

  assert!(parse_hex_color("11223344").is_some());
  assert!(parse_hex_color("11223").is_none(), "wrong digit count");
  assert!(parse_hex_color("gggggggg").is_none(), "invalid digits");
}

#[test]
fn parse_complete_eight_hex_color_requires_full_rgba() {
  assert!(parse_complete_eight_hex_color("#AABBCCDD").is_some());
  assert!(parse_complete_eight_hex_color("aabbccdd").is_some());
  assert!(parse_complete_eight_hex_color("#AABBCC").is_none());
  assert!(parse_complete_eight_hex_color("AABBCCDDA").is_none());
  assert!(parse_complete_eight_hex_color("AABBCCGG").is_none());
}

#[test]
fn parse_hex_color_rejects_invalid_and_multibyte_input() {
  // Multi-byte input has a byte length that differs from its character
  // count, so slicing it like ASCII would panic; parsing must reject it.
  assert!(
    parse_hex_color("你好").is_none(),
    "multi-byte chars are not hex"
  );
  assert!(
    parse_hex_color("#éééééé").is_none(),
    "must not slice multi-byte input"
  );
  assert!(
    parse_hex_color("1234567").is_none(),
    "7 digits are unsupported"
  );
  assert!(parse_hex_color("").is_none(), "empty input is not a color");
  assert!(parse_hex_color("#").is_none(), "a lone hash is not a color");
  assert!(
    parse_hex_color("  ").is_none(),
    "whitespace-only input is not a color"
  );
}

#[test]
fn canonical_hex_round_trips_through_parse() {
  // The hex echo guard in `on_hex_input_event` relies on programmatic sync
  // values parsing back to the exact same RGBA components.
  for byte in [0u8, 1, 17, 127, 128, 200, 254, 255] {
    let value = byte as f32 / 255.0;
    let rgba = ColorPickerRgba {
      r: value,
      g: value,
      b: value,
      a: value,
    };
    let parsed = parse_hex_color(&rgba_to_hex(rgba)).expect("canonical hex parses");
    assert_eq!(parsed, rgba);
  }
}

#[test]
fn gradient_cache_key_tracks_dependency_components_only() {
  let base = sample_hct();

  // Sweeping the channel's own component keeps the key stable.
  for channel in gradient_channels() {
    let mut swept = base;
    channel.assign(&mut swept, channel.value_from_ratio(0.75));
    assert_eq!(
      channel.gradient_cache_key(base),
      channel.gradient_cache_key(swept),
      "{channel:?} key must ignore its own component"
    );
  }

  // Any other component change invalidates the key.
  for channel in gradient_channels() {
    for other in gradient_channels() {
      if other == channel {
        continue;
      }
      let mut changed = base;
      other.assign(&mut changed, other.value_from_ratio(0.75));
      assert_ne!(
        channel.gradient_cache_key(base),
        channel.gradient_cache_key(changed),
        "{channel:?} key must depend on {other:?}"
      );
    }
  }
}

#[test]
fn channel_gradient_cache_reuses_matching_tables() {
  let mut state = ColorPickerState::new();

  let first = state.channel_gradient(PickerChannel::Tone);
  let second = state.channel_gradient(PickerChannel::Tone);
  assert!(
    Arc::ptr_eq(&first, &second),
    "unchanged value reuses the table"
  );

  // The tone gradient depends on chroma, so it must rebuild.
  state.value.chroma += 1.0;
  let third = state.channel_gradient(PickerChannel::Tone);
  assert!(!Arc::ptr_eq(&first, &third));

  // Moving the swept component itself must not invalidate the table.
  let chroma_table = state.channel_gradient(PickerChannel::Chroma);
  state.value.tone += 1.0;
  assert!(Arc::ptr_eq(
    &third,
    &state.channel_gradient(PickerChannel::Tone)
  ));
  assert!(!Arc::ptr_eq(
    &chroma_table,
    &state.channel_gradient(PickerChannel::Chroma)
  ));
}

#[test]
fn alpha_gradient_spans_full_range() {
  let colors = build_channel_gradient(PickerChannel::Alpha, sample_hct());
  assert_eq!(colors.len(), GRADIENT_STEPS);
  assert!(colors.first().unwrap().rgba.a < 0.1);
  assert!((colors.last().unwrap().rgba.a - 1.0).abs() < 0.05);
}

#[test]
fn hue_gradient_of_gray_is_uniform() {
  let gray = ColorPickerHct {
    hue: 0.0,
    chroma: 0.0,
    tone: 50.0,
    alpha: 1.0,
  };
  let colors = build_channel_gradient(PickerChannel::Hue, gray);
  assert_eq!(colors.len(), GRADIENT_STEPS);
  assert!(colors.iter().all(|stop| stop.rgba == colors[0].rgba));
  assert!(colors.iter().all(|stop| !stop.out_of_gamut));
}

#[gpui::test]
fn set_hct_keeps_resolved_cache_consistent(cx: &mut TestAppContext) {
  let state = cx.new(|_| ColorPickerState::new());
  cx.update(|app| {
    assert_eq!(
      state.read(app).value(),
      resolve_value(ColorPickerHct::default())
    );

    let next = ColorPickerHct {
      hue: 90.0,
      chroma: 30.0,
      tone: 80.0,
      alpha: 0.5,
    };
    state.update(app, |state, cx| state.set_hct(next, cx));

    let resolved = state.read(app).value();
    // Hue and tone survive the conversion; chroma is whatever the gamut
    // allowed at that hue and tone.
    assert!((resolved.hct.hue - next.hue).abs() < 2.0);
    assert!((resolved.hct.tone - next.tone).abs() < 1.0);
    assert!(resolved.hct.chroma <= next.chroma + 1.0);
    // The cached value must stay consistent with a fresh resolve.
    assert_eq!(resolved, resolve_value(next));
  });
}

/// Host that renders the given channel tracks of a color picker and pins
/// them to known rectangles, so a test can drive the pointer in absolute
/// window coordinates.
struct TrackHost {
  state: Entity<ColorPickerState>,
  channels: &'static [PickerChannel],
}

impl Render for TrackHost {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let mut tracks = Vec::with_capacity(self.channels.len());
    for channel in self.channels {
      tracks.push(render_channel_row(*channel, &self.state, Size::Medium, cx).into_any_element());
    }
    div().size_full().p_4().children(tracks)
  }
}

/// Opens a window with the given channel tracks and returns the window's
/// visual context, the picker state and the tracks' bounds in the same
/// order.
fn open_track_window(
  cx: &mut TestAppContext, channels: &'static [PickerChannel],
) -> (
  VisualTestContext,
  Entity<ColorPickerState>,
  Vec<Bounds<Pixels>>,
) {
  cx.set_global(Theme::default());

  let state = cx.new(|_| ColorPickerState::new());
  let state_for_host = state.clone();
  let window = cx.open_window(gpui::size(px(480.), px(320.)), move |_, _cx| TrackHost {
    state: state_for_host,
    channels,
  });

  let mut visual = VisualTestContext::from_window(*window.deref(), cx);
  visual.run_until_parked();

  let bounds: Vec<Bounds<Pixels>> = visual.update(|_, cx| {
    let state = state.read(cx);
    channels
      .iter()
      .map(|channel| state.channel_bounds[channel.index()])
      .collect()
  });
  for (channel, bounds) in channels.iter().zip(&bounds) {
    assert!(
      bounds.size.width > px(0.),
      "the {channel:?} track must be laid out before it is dragged"
    );
  }
  (visual, state, bounds)
}

#[gpui::test]
fn drag_keeps_steering_the_channel_outside_the_track(cx: &mut TestAppContext) {
  let (mut visual, state, bounds) = open_track_window(cx, &[PickerChannel::Tone]);
  let bounds = bounds[0];
  let center = bounds.center();

  visual.simulate_mouse_down(center, MouseButton::Left, Modifiers::default());
  visual.run_until_parked();

  // Dragging within the track moves the value as before.
  visual.simulate_mouse_move(
    point(bounds.origin.x + bounds.size.width * 0.75, center.y),
    MouseButton::Left,
    Modifiers::default(),
  );
  visual.run_until_parked();
  let inside = visual.update(|_, cx| state.read(cx).hct().tone);
  assert!(
    (inside - 75.0).abs() < 2.0,
    "pointer at 75% of the track selects tone {inside}"
  );

  // The pointer leaves the track but stays pressed: the value must keep
  // following it and saturate at the track's end.
  visual.simulate_mouse_move(
    point(bounds.origin.x + bounds.size.width * 3.0, center.y),
    MouseButton::Left,
    Modifiers::default(),
  );
  visual.run_until_parked();
  assert_eq!(
    visual.update(|_, cx| state.read(cx).hct().tone),
    TONE_MAX,
    "dragging past the right edge must still reach the maximum"
  );

  visual.simulate_mouse_move(
    point(bounds.origin.x - bounds.size.width * 3.0, center.y),
    MouseButton::Left,
    Modifiers::default(),
  );
  visual.run_until_parked();
  assert_eq!(
    visual.update(|_, cx| state.read(cx).hct().tone),
    0.0,
    "dragging past the left edge must still reach the minimum"
  );

  // Releasing ends the gesture: later moves must not steer the channel.
  visual.simulate_mouse_up(
    point(bounds.origin.x - bounds.size.width * 3.0, center.y),
    MouseButton::Left,
    Modifiers::default(),
  );
  visual.run_until_parked();

  visual.simulate_mouse_move(
    point(bounds.origin.x + bounds.size.width * 0.5, center.y),
    None,
    Modifiers::default(),
  );
  visual.run_until_parked();
  assert_eq!(
    visual.update(|_, cx| state.read(cx).hct().tone),
    0.0,
    "a released gesture must not keep following the pointer"
  );
}

#[gpui::test]
fn drag_steers_only_the_channel_it_started_on(cx: &mut TestAppContext) {
  let (mut visual, state, bounds) =
    open_track_window(cx, &[PickerChannel::Hue, PickerChannel::Alpha]);
  let (hue_track, alpha_track) = (bounds[0], bounds[1]);
  let alpha_before = visual.update(|_, cx| state.read(cx).hct().alpha);

  visual.simulate_mouse_down(hue_track.center(), MouseButton::Left, Modifiers::default());
  visual.run_until_parked();

  // The pointer travels over the alpha track: the hue channel owns the
  // gesture, so alpha must stay put while hue keeps following.
  visual.simulate_mouse_move(
    point(
      hue_track.origin.x + hue_track.size.width * 0.25,
      alpha_track.center().y,
    ),
    MouseButton::Left,
    Modifiers::default(),
  );
  visual.run_until_parked();

  let hct = visual.update(|_, cx| state.read(cx).hct());
  assert!(
    (hct.hue - 90.0).abs() < 5.0,
    "pointer at 25% of the hue track selects {}°",
    hct.hue
  );
  assert_eq!(
    hct.alpha, alpha_before,
    "the alpha track must not pick up a drag that began on hue"
  );
}
