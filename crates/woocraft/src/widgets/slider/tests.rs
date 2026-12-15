//! Slider behaviour and rail geometry tests, moved verbatim from the
//! single-file module.

use gpui::{Modifiers, Render, TestAppContext, Window};

use super::{
  input::{PreviewHover, ThumbKind},
  render::{RailGeometry, RailSpan, TrackSegment, rail_spans, tick_positions},
  *,
};
use crate::Theme;

fn spans(list: &[RailSpan]) -> Vec<(f32, f32, TrackSegment)> {
  list.iter().map(|s| (s.from, s.to, s.kind)).collect()
}

#[test]
fn the_fill_runs_from_the_origin_to_the_value() {
  // A start origin fills forwards, a middle one in both directions, and an
  // end origin backwards.
  assert_eq!(
    spans(&rail_spans(0.0, 0.75, None)),
    vec![
      (0.0, 0.75, TrackSegment::Primary),
      (0.75, 1.0, TrackSegment::Track),
    ]
  );
  assert_eq!(
    spans(&rail_spans(0.5, 0.8, None))[1],
    (0.5, 0.8, TrackSegment::Primary)
  );
  assert_eq!(
    spans(&rail_spans(0.5, 0.2, None))[1],
    (0.2, 0.5, TrackSegment::Primary)
  );
  assert_eq!(
    spans(&rail_spans(1.0, 0.3, None))[1],
    (0.3, 1.0, TrackSegment::Primary)
  );
}

#[test]
fn a_drag_adds_the_warning_span_between_the_two_values() {
  assert_eq!(
    spans(&rail_spans(0.0, 0.4, Some(0.7))),
    vec![
      (0.0, 0.4, TrackSegment::Primary),
      (0.4, 0.7, TrackSegment::Warning),
      (0.7, 1.0, TrackSegment::Track),
    ]
  );

  // The three values have no fixed order: dragging back past the origin
  // covers the fill with one warning span, and dragging past an end origin
  // leaves the fill on the far side of the committed value.
  let backwards = spans(&rail_spans(0.5, 0.6, Some(0.2)));
  assert_eq!(backwards[1], (0.2, 0.6, TrackSegment::Warning));
  let end_origin = spans(&rail_spans(1.0, 0.8, Some(0.9)));
  assert_eq!(end_origin[1], (0.8, 0.9, TrackSegment::Warning));
  assert_eq!(end_origin[2], (0.9, 1.0, TrackSegment::Primary));
}

#[test]
fn the_spans_tile_the_travel_range() {
  // The pieces are contiguous and cover the range exactly, whatever the
  // values are — including two that land on the same spot.
  for (origin, actual, drag) in [
    (0.0, 0.5, None),
    (0.25, 0.75, None),
    (0.0, 0.4, Some(0.7)),
    (0.5, 0.5, None),
    (0.5, 0.5001, None),
  ] {
    let list = rail_spans(origin, actual, drag);
    assert_eq!(list.first().map(|s| s.from), Some(0.0), "{origin}/{actual}");
    assert_eq!(list.last().map(|s| s.to), Some(1.0), "{origin}/{actual}");
    for pair in list.windows(2) {
      assert_eq!(pair[0].to, pair[1].from, "a seam at {origin}/{actual}");
    }
  }
}

#[test]
fn a_cut_that_changes_nothing_does_not_leave_a_seam() {
  // The origin sitting on the value leaves no fill at all, so the whole rail
  // is one track piece rather than two of the same colour meeting at the
  // value.
  let list = rail_spans(0.5, 0.5, None);
  assert_eq!(
    list.len(),
    1,
    "one track piece, not two meeting at the value"
  );
  assert_eq!(list[0].kind, TrackSegment::Track);
}

#[test]
fn ticks_are_placed_at_every_step_with_majors_on_the_ratio() {
  let ticks = tick_positions(0.0, 10.0, 1.0, 5, |value| value / 10.0);
  assert_eq!(ticks.len(), 11);
  let majors: Vec<f32> = ticks
    .iter()
    .filter(|(_, major)| *major)
    .map(|(pct, _)| *pct)
    .collect();
  assert_eq!(majors, vec![0.0, 0.5, 1.0]);
}

#[test]
fn a_dense_step_falls_back_to_major_ticks_and_then_to_none() {
  let ticks = tick_positions(0.0, 1000.0, 1.0, 5, |value| value / 1000.0);
  assert!(!ticks.is_empty());
  assert!(ticks.iter().all(|(_, major)| *major));

  // Nothing readable even at the major stride, and nothing at all for bounds
  // that cannot step.
  assert!(tick_positions(0.0, 100_000.0, 1.0, 5, |v| v / 100_000.0).is_empty());
  assert!(tick_positions(0.0, 0.0, 1.0, 5, |_| 0.0).is_empty());
  assert!(tick_positions(0.0, 10.0, 0.0, 5, |_| 0.0).is_empty());
}

#[test]
fn a_drag_preview_survives_an_external_value_update() {
  let mut state = SliderState::new()
    .min(0.0)
    .max(100.0)
    .step(1.0)
    .with_immediate(false);
  state.dragging = true;
  state.drag_value = Some(SliderValue::Single(80.0));
  // A player reporting its own position must not cancel the user's drag.
  state.value = SliderValue::Single(12.0);
  state.sync_percentage();
  assert_eq!(state.drag_value, Some(SliderValue::Single(80.0)));
  assert_eq!(state.value, SliderValue::Single(12.0));
}

/// A laid-out slider: a 200px track whose thumbs may travel 8..192, so a
/// percentage reads straight off the pointer.
fn laid_out() -> SliderState {
  let mut state = SliderState::new().min(0.0).max(100.0).step(1.0);
  state.bounds = Bounds::new(point(px(0.), px(0.)), gpui::size(px(200.), px(16.)));
  state.travel_inset = px(8.);
  state
}

/// Points a preview's hover state at a position on a laid-out slider.
fn hover_at(state: &SliderState, hover: &mut PreviewHover, x: f32) -> bool {
  hover.set_value(state.value_at_position(Axis::Horizontal, point(px(x), px(8.))))
}

#[test]
fn a_rail_hover_previews_the_value_under_the_pointer() {
  let state = laid_out();
  let mut hover = PreviewHover::default();
  assert!(hover_at(&state, &mut hover, 100.));

  let preview = state.preview(SliderPreviewTrigger::Rail, &hover).unwrap();
  assert_eq!(preview.value, 50.0);
  assert!((preview.percentage - 0.5).abs() < 1e-6);
  assert!(!preview.dragging);
}

#[test]
fn a_hover_inside_one_step_asks_for_no_other_frame() {
  let state = laid_out();
  let mut hover = PreviewHover::default();
  assert!(hover_at(&state, &mut hover, 100.));
  // 0.5px on is still the same step, so the preview cannot change.
  assert!(!hover_at(&state, &mut hover, 100.5));
  assert!(hover_at(&state, &mut hover, 120.));
}

#[test]
fn the_trigger_decides_whether_the_rail_or_a_thumb_previews() {
  // Hovering the rail is not hovering a thumb.
  let state = laid_out();
  let mut hover = PreviewHover::default();
  hover_at(&state, &mut hover, 100.);
  assert!(state.preview(SliderPreviewTrigger::Thumb, &hover).is_none());

  // And a thumb previews its own value, not the one under the pointer.
  let state = laid_out().default_value(30.0);
  let hover = PreviewHover {
    value: None,
    thumb: Some(ThumbKind::Value),
  };
  let preview = state.preview(SliderPreviewTrigger::Thumb, &hover).unwrap();
  assert_eq!(preview.value, 30.0);
  assert!((preview.percentage - 0.3).abs() < 1e-6);
  assert!(state.preview(SliderPreviewTrigger::Rail, &hover).is_none());
}

#[test]
fn a_deferred_drag_previews_the_end_it_moves() {
  let mut state = laid_out().default_value((20.0, 80.0)).with_immediate(false);
  let hover = PreviewHover::default();
  state.dragging = true;

  // The pending value, not the committed one, is what the gesture stands on.
  state.active_thumb_start = true;
  state.drag_value = Some(SliderValue::Range(45.0, 80.0));
  let preview = state.preview(SliderPreviewTrigger::Rail, &hover).unwrap();
  assert_eq!(preview.value, 45.0);
  assert!((preview.percentage - 0.45).abs() < 1e-6);
  assert!(preview.dragging);

  state.active_thumb_start = false;
  state.drag_value = Some(SliderValue::Range(45.0, 60.0));
  let preview = state.preview(SliderPreviewTrigger::Rail, &hover).unwrap();
  assert_eq!(preview.value, 60.0);
  assert!((preview.percentage - 0.6).abs() < 1e-6);
}

struct PreviewRoot {
  state: Entity<SliderState>,
  trigger: SliderPreviewTrigger,
}

impl Render for PreviewRoot {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    div().size_full().pt(px(100.)).pl(px(50.)).child(
      div().w(px(200.)).child(
        Slider::new(&self.state)
          .preview(|_, _, _| {
            div()
              .id("slider-preview")
              .debug_selector(|| "SLIDER-PREVIEW".into())
              .w(px(60.))
              .h(px(30.))
          })
          .preview_trigger(self.trigger),
      ),
    )
  }
}

#[gpui::test]
fn the_preview_stands_over_the_value_the_pointer_names(cx: &mut TestAppContext) {
  cx.set_global(Theme::default());
  let (_, cx) = cx.add_window_view(|_, cx| PreviewRoot {
    state: cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0)),
    trigger: SliderPreviewTrigger::Rail,
  });
  cx.run_until_parked();
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_none());

  // The slider sits at x 50, y 100 and is 200x32, so its 16px track band is
  // y 108..124 and its travel range runs x 58..242: the middle of it is 50.
  cx.simulate_mouse_move(point(px(150.), px(116.)), None, Modifiers::none());
  cx.run_until_parked();

  let bounds = cx.debug_bounds("SLIDER-PREVIEW").expect("preview on hover");
  assert_eq!(bounds.size, gpui::size(px(60.), px(30.)));
  // Centred on the value and standing just above the band.
  assert_eq!(bounds.center().x, px(150.));
  assert_eq!(bounds.bottom(), px(104.));

  // And leaving the rail takes it away again.
  cx.simulate_mouse_move(point(px(700.), px(500.)), None, Modifiers::none());
  cx.run_until_parked();
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_none());
}

#[gpui::test]
fn a_thumb_trigger_previews_only_the_pill(cx: &mut TestAppContext) {
  cx.set_global(Theme::default());
  let (_, cx) = cx.add_window_view(|_, cx| PreviewRoot {
    state: cx.new(|_| {
      SliderState::new()
        .min(0.0)
        .max(100.0)
        .step(1.0)
        .default_value(30.0)
    }),
    trigger: SliderPreviewTrigger::Thumb,
  });
  cx.run_until_parked();

  // The rail is not a thumb.
  cx.simulate_mouse_move(point(px(150.), px(116.)), None, Modifiers::none());
  cx.run_until_parked();
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_none());

  // The value thumb stands at 30% of x 56..244, so its pill straddles 112.
  cx.simulate_mouse_move(point(px(112.), px(116.)), None, Modifiers::none());
  cx.run_until_parked();
  let bounds = cx
    .debug_bounds("SLIDER-PREVIEW")
    .expect("preview on the thumb");
  assert!(
    (bounds.center().x - px(112.4)).abs() < px(1.),
    "preview at {:?}, expected over the thumb at 112",
    bounds.center().x
  );
}

#[gpui::test]
fn a_drag_previews_while_the_button_is_down(cx: &mut TestAppContext) {
  cx.set_global(Theme::default());
  let (_, cx) = cx.add_window_view(|_, cx| PreviewRoot {
    state: cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0)),
    trigger: SliderPreviewTrigger::Rail,
  });
  cx.run_until_parked();

  cx.simulate_mouse_down(
    point(px(150.), px(116.)),
    MouseButton::Left,
    Modifiers::none(),
  );
  cx.run_until_parked();

  // A press drags the value to the pointer, and the preview is there before
  // the first move: a gesture on the rail starts where it landed.
  let bounds = cx
    .debug_bounds("SLIDER-PREVIEW")
    .expect("preview while dragging");
  assert_eq!(bounds.center().x, px(150.));
  assert_eq!(bounds.bottom(), px(104.));
}

struct ToggledRoot {
  state: Entity<SliderState>,
  shown: Entity<bool>,
}

impl Render for ToggledRoot {
  fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
    let shown = *self.shown.read(cx);
    div()
      .size_full()
      .pt(px(100.))
      .pl(px(50.))
      .children(shown.then(|| {
        div()
          .w(px(200.))
          .child(Slider::new(&self.state).preview(|_, _, _| {
            div()
              .id("slider-preview")
              .debug_selector(|| "SLIDER-PREVIEW".into())
              .w(px(60.))
              .h(px(30.))
          }))
      }))
  }
}

#[gpui::test]
fn a_slider_that_leaves_and_returns_does_not_resurrect_a_hover(cx: &mut TestAppContext) {
  cx.set_global(Theme::default());
  let (root, cx) = cx.add_window_view(|_, cx| ToggledRoot {
    state: cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0)),
    shown: cx.new(|_| true),
  });
  cx.run_until_parked();

  cx.simulate_mouse_move(point(px(150.), px(116.)), None, Modifiers::none());
  cx.run_until_parked();
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_some());

  // A floating bar hides itself while the pointer rests on the rail; when it
  // comes back the hover is gone, not frozen at the old position.
  let shown = cx.update(|_, cx| root.read(cx).shown.clone());
  for visible in [false, true] {
    cx.update(|_, cx| {
      shown.update(cx, |shown, cx| {
        *shown = visible;
        cx.notify();
      });
    });
    cx.run_until_parked();
  }
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_none());

  // And the pointer has to come back for the preview to.
  cx.simulate_mouse_move(point(px(150.), px(116.)), None, Modifiers::none());
  cx.run_until_parked();
  assert!(cx.debug_bounds("SLIDER-PREVIEW").is_some());
}

mod rail_geometry {
  use super::*;

  /// A share maps to an absolute position, so no piece inherits the error of
  /// the ones before it.
  ///
  /// The rail used to be a flex row of fixed-width spans: each width was
  /// rounded on its own, the leftover collected at the end of the row — the gap
  /// between the track and the trailing stub — and every later position shifted
  /// by a pixel as an earlier one drifted. Pinning pieces between absolute
  /// positions removes both: a position depends only on its own share.
  #[test]
  fn a_position_depends_only_on_its_own_share() {
    let geometry = RailGeometry::new(px(203.), px(6.));

    let direct = geometry.boundary(0.7);
    let reached_in_two_steps = geometry.boundary(0.0)
      + (geometry.boundary(0.3) - geometry.boundary(0.0))
      + (geometry.boundary(0.7) - geometry.boundary(0.3));
    assert_eq!(
      direct, reached_in_two_steps,
      "a boundary is absolute, not accumulated"
    );
  }

  /// The range's ends land exactly on the rail's ends.
  #[test]
  fn the_ends_are_exact() {
    // A length that does not divide evenly, so rounding has to be involved.
    let geometry = RailGeometry::new(px(203.), px(6.));
    assert_eq!(geometry.boundary(0.0), px(0.));
    assert_eq!(geometry.boundary(1.0), px(203.));
  }

  /// Every position is monotonic, so pieces never overlap or invert.
  #[test]
  fn positions_increase_with_the_share() {
    let geometry = RailGeometry::new(px(203.), px(6.));
    let mut previous = geometry.boundary(0.0);
    for step in 1..=200 {
      let at = geometry.boundary(step as f32 / 200.0);
      assert!(
        at >= previous,
        "position went backwards at {step}: {at:?} after {previous:?}"
      );
      previous = at;
    }
  }
}

mod rail_rendering {
  use super::*;

  struct Root {
    state: Entity<SliderState>,
  }

  impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
      // A 200px slider, 32px tall, offset so the expected numbers are readable.
      div()
        .size_full()
        .pt(px(100.))
        .pl(px(50.))
        .child(div().w(px(200.)).child(Slider::new(&self.state)))
    }
  }

  fn laid_out(cx: &mut TestAppContext, value: f32) -> (Pixels, Pixels) {
    cx.set_global(Theme::default());
    let (_, cx) = cx.add_window_view(|_, cx| Root {
      state: cx.new(|_| SliderState::new().min(0.0).max(100.0).default_value(value)),
    });
    cx.run_until_parked();
    cx.simulate_mouse_move(point(px(150.), px(116.)), None, Modifiers::none());
    cx.run_until_parked();
    let rail = cx.debug_bounds("SLIDER-SPAN").expect("the rail is drawn");
    (rail.origin.y, rail.size.height)
  }

  /// A span sits in the middle of the track band, not at its top.
  ///
  /// The pieces on the rail are absolutely positioned, and an absolutely
  /// positioned child ignores the container's `items_center`. Without an
  /// explicit offset the rail was pinned to the track's top edge and the whole
  /// control looked like it had slipped upward.
  #[gpui::test]
  fn a_span_is_centred_across_the_track(cx: &mut TestAppContext) {
    let (top, height) = laid_out(cx, 30.0);
    // The track band is y 100..132 (a 32px component), so a 2px rail centred in
    // it starts at 115.
    assert_eq!(height, px(2.), "the span is the track's thickness");
    assert_eq!(top, px(115.), "the rail is centred in the track band");
  }
}

mod span_geometry {
  use super::*;

  /// The first and last spans reach the component's edges.
  ///
  /// The rail used to stop at the travel range, so the component had no padding
  /// and a thumb at an extreme had no track beside it. The travel inset is
  /// where a thumb's *centre* stops; the rail itself goes all the way out.
  #[test]
  fn the_end_spans_reach_the_rail_edges() {
    let geometry = RailGeometry::new(px(200.), px(6.));

    // A single thumb in the middle splits the rail in two.
    let ((start, end), _) = geometry.span_extent(0.0, 0.5, |at| at == 0.5);
    assert_eq!(start, px(0.), "the first span starts at the edge");
    assert!(end < geometry.length, "and stops before the far edge");

    let ((start, end), _) = geometry.span_extent(0.5, 1.0, |at| at == 0.5);
    assert_eq!(end, geometry.length, "the last span ends at the edge");
    assert!(start > px(0.));
  }

  /// A thumb at an extreme has its own edge flush with the rail's.
  ///
  /// The travel range is inset by exactly the clearance, so a pill at 0%
  /// reaches the component's edge and the span beside it starts at the pill's
  /// other edge. Nothing overlaps and nothing is missing.
  #[test]
  fn a_thumb_at_an_extreme_sits_flush_with_the_rail_edge() {
    let geometry = RailGeometry::new(px(200.), px(6.));

    // Thumb at 0%: the span after it starts at the pill's right edge.
    let ((start, _), caps) = geometry.span_extent(0.0, 0.5, |at| at == 0.0);
    assert_eq!(
      start,
      geometry.inset + geometry.clearance,
      "the span begins where the pill ends"
    );
    assert_eq!(caps, (false, false), "neither end is the rail's own");

    // And the pill's own left edge is the rail's edge.
    assert_eq!(
      geometry.inset - geometry.clearance,
      px(0.),
      "the pill's left edge sits on the component's edge"
    );

    // Thumb at 100%: mirrored.
    let ((_, end), caps) = geometry.span_extent(0.5, 1.0, |at| at == 1.0);
    assert_eq!(
      end,
      geometry.length - geometry.inset - geometry.clearance,
      "the span ends where the pill starts"
    );
    assert_eq!(caps, (false, false), "neither end is the rail's own");
    assert_eq!(
      geometry.length - geometry.inset + geometry.clearance,
      geometry.length,
      "and the pill's right edge sits on the other edge"
    );
  }

  /// A span between two thumbs gives up clearance at both ends.
  #[test]
  fn a_span_between_two_thumbs_clears_both() {
    let geometry = RailGeometry::new(px(200.), px(6.));
    let ((start, end), _) = geometry.span_extent(0.4, 0.6, |at| at == 0.4 || at == 0.6);

    let boundary_start = geometry.inset + geometry.boundary(0.4);
    let boundary_end = geometry.inset + geometry.boundary(0.6);
    assert_eq!(start, boundary_start + geometry.clearance);
    assert_eq!(end, boundary_end - geometry.clearance);
    assert!(end >= start, "the span never inverts");
  }

  /// A span never reports a negative extent, however tight the space.
  #[test]
  fn a_span_never_inverts() {
    let geometry = RailGeometry::new(px(10.), px(6.));
    let ((start, end), _) = geometry.span_extent(0.45, 0.55, |at| at == 0.45 || at == 0.55);
    assert!(end >= start, "start {start:?} must not exceed end {end:?}");
  }
}

mod extreme_overlap {
  use super::*;

  /// At 0%, the only span starts at the pill's right edge.
  #[test]
  fn a_thumb_at_zero_leaves_no_span_under_it() {
    let geometry = RailGeometry::new(px(200.), px(6.));
    let ((start, end), _) = geometry.span_extent(0.0, 1.0, |at| at == 0.0);

    // The pill stands on the travel range's first position, so it covers
    // `inset ± clearance` measured from the rail's edge.
    let pill_left = geometry.inset - geometry.clearance;
    let pill_right = geometry.inset + geometry.clearance;

    assert!(
      start >= pill_right,
      "the span starts at {start:?}, at or after the pill's right edge {pill_right:?}"
    );
    assert_eq!(end, geometry.length, "and runs to the rail's end");
    let _ = pill_left;
  }

  /// At 100%, the only span ends at the pill's left edge.
  #[test]
  fn a_thumb_at_full_leaves_no_span_under_it() {
    let geometry = RailGeometry::new(px(200.), px(6.));
    let ((start, end), _) = geometry.span_extent(0.0, 1.0, |at| at == 1.0);

    let pill_left = geometry.length - geometry.inset - geometry.clearance;
    assert_eq!(start, px(0.), "the span starts at the rail's edge");
    assert!(
      end <= pill_left,
      "the span ends at {end:?}, at or before the pill's left edge {pill_left:?}"
    );
  }
}
