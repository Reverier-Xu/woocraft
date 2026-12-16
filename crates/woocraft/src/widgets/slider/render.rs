//! The rail geometry and the `Slider` component: how the rail is split into
//! spans, where the ticks land, and the `RenderOnce` that paints it all.

use super::{
  input::{DragThumb, PreviewHover, ThumbKind},
  *,
};

/// Geometry and colour of one thumb pill.
#[derive(Clone, Copy)]
struct ThumbPill {
  main: Pixels,
  cross: Pixels,
  radius: gpui::Rems,
  color: gpui::Hsla,
}

/// What one span of the rail means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TrackSegment {
  /// Nothing fills it: the rail's own recess colour.
  Track,
  /// From the origin to the committed thumb.
  Primary,
  /// From the committed thumb to the thumb a deferred drag previews.
  Warning,
}

/// One painted stretch of the rail, as fractions of the travel range.
///
/// The pieces are contiguous: each one starts where the previous ended, so they
/// tile the range exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct RailSpan {
  pub(super) from: f32,
  pub(super) to: f32,
  pub(super) kind: TrackSegment,
}

/// Sizes an element along the rail by `main`, and across it by `cross`.
fn axis_size<T: Styled>(
  axis: Axis, element: T, main: impl Into<Length> + Clone, cross: impl Into<Length> + Clone,
) -> T {
  match axis {
    Axis::Horizontal => element.w(main).h(cross),
    Axis::Vertical => element.w(cross).h(main),
  }
}

/// The painted stretches of the rail, in order.
///
/// Every value is a cut: the origin, the committed value and the dragged value
/// split the range into spans. The cuts have no fixed order, so the spans come
/// from sorting them, and neighbouring spans of one colour are merged so a cut
/// that changes nothing does not leave a seam.
pub(super) fn rail_spans(origin: f32, actual: f32, drag: Option<f32>) -> Vec<RailSpan> {
  let mut cuts = vec![0.0_f32, 1.0, origin, actual];
  if let Some(drag) = drag {
    cuts.push(drag);
  }
  cuts.sort_by(f32::total_cmp);
  cuts.dedup_by(|a, b| (*a - *b).abs() < f32::EPSILON);

  let inside = |value: f32, a: f32, b: f32| {
    let (low, high) = if a <= b { (a, b) } else { (b, a) };
    value >= low - f32::EPSILON && value <= high + f32::EPSILON
  };

  let mut spans: Vec<RailSpan> = Vec::with_capacity(cuts.len());
  for pair in cuts.windows(2) {
    let (from, to) = (pair[0], pair[1]);
    if to - from <= f32::EPSILON {
      continue;
    }

    let middle = (from + to) * 0.5;
    // The warning wins where both could claim an interval: a drag towards an
    // end origin lands inside the fill, and the pending value must stay
    // visible.
    let kind = if drag.is_some_and(|drag| inside(middle, actual, drag)) {
      TrackSegment::Warning
    } else if inside(middle, origin, actual) {
      TrackSegment::Primary
    } else {
      TrackSegment::Track
    };
    match spans.last_mut() {
      Some(RailSpan {
        to: previous_to,
        kind: previous_kind,
        ..
      }) if *previous_kind == kind => *previous_to = to,
      _ => spans.push(RailSpan { from, to, kind }),
    }
  }
  spans
}

/// One child of the rail's linear layout, in flow order.
#[derive(Clone, Copy, Debug, PartialEq)]
enum RailPart {
  /// A span of the travel range, as fractions of it.
  Span {
    from: f32,
    to: f32,
    kind: TrackSegment,
  },
  /// The zero-width slot a thumb hangs off, at a fraction of the travel range.
  Thumb { at: f32 },
}

/// The rail's children in flow order, with `thumbs` sorted by position.
///
/// Every span boundary and every thumb is a cut: spans tile the range between
/// them, and a thumb is a zero-width slot inserted before the span that starts
/// at its position, so the flow places the pill on its value. Thumbs at the
/// maximum have no span to precede and are appended at the end.
fn rail_parts(spans: &[RailSpan], thumbs: &[f32]) -> Vec<RailPart> {
  let mut boundaries = vec![0.0_f32, 1.0];
  for span in spans {
    boundaries.push(span.from.clamp(0.0, 1.0));
    boundaries.push(span.to.clamp(0.0, 1.0));
  }
  boundaries.extend(thumbs.iter().map(|at| at.clamp(0.0, 1.0)));
  boundaries.sort_by(f32::total_cmp);
  boundaries.dedup_by(|a, b| (*a - *b).abs() < f32::EPSILON);

  let mut intervals: Vec<(f32, f32, TrackSegment)> = Vec::with_capacity(boundaries.len());
  for pair in boundaries.windows(2) {
    let (from, to) = (pair[0], pair[1]);
    if to - from <= f32::EPSILON {
      continue;
    }
    let middle = (from + to) * 0.5;
    let kind = spans
      .iter()
      .find(|span| middle >= span.from - f32::EPSILON && middle <= span.to + f32::EPSILON)
      .map(|span| span.kind)
      .unwrap_or(TrackSegment::Track);
    intervals.push((from, to, kind));
  }

  let mut parts = Vec::with_capacity(intervals.len() + thumbs.len());
  let mut pending = thumbs.iter().copied().peekable();
  for (from, to, kind) in intervals {
    while let Some(at) = pending.next_if(|at| *at <= from + f32::EPSILON) {
      parts.push(RailPart::Thumb { at });
    }
    parts.push(RailPart::Span { from, to, kind });
  }
  parts.extend(pending.map(|at| RailPart::Thumb { at }));
  parts
}

/// The rail's children with the pixel length each takes in the linear layout.
struct RailLayout {
  /// The stub in front of the travel range.
  lead: Pixels,
  /// One length per [`RailPart`], in the same order.
  widths: Vec<Pixels>,
  /// The stub behind the travel range: what the subtraction left over.
  trail: Pixels,
}

/// Computes exact pixel widths for the rail's flow children from its measured
/// length.
///
/// Every span is `travel * share` wide; a thumb is a zero-width slot and takes
/// none of the range. The trailing stub takes the subtraction remainder so the
/// row fills the measured rail exactly with no accumulated rounding error.
fn rail_layout(parts: &[RailPart], rail: Pixels, inset: Pixels) -> RailLayout {
  let travel = (rail - inset * 2.0).max(px(0.));
  let lead = inset.min(rail);
  let widths: Vec<Pixels> = parts
    .iter()
    .map(|part| match part {
      RailPart::Span { from, to, .. } => (travel * (to - from).max(0.0)).min(rail),
      RailPart::Thumb { .. } => px(0.),
    })
    .collect();
  let trail = (rail
    - lead
    - widths
      .iter()
      .copied()
      .fold(px(0.), |sum, width| sum + width))
  .max(px(0.));
  RailLayout {
    lead,
    widths,
    trail,
  }
}

/// One span of the rail as a fixed pixel length in the linear layout.
fn rail_flow_span(
  axis: Axis, length: Pixels, thickness: Rems, color: Hsla, debug: &'static str,
) -> Div {
  let span = div().flex_shrink_0().bg(color);
  axis_size(axis, span, length, thickness).debug_selector(move || debug.into())
}

/// The fixed end of the rail in front of or behind the travel range.
///
/// It continues the colour of the adjacent span so a value at an extreme does
/// not leave a notch, and only its outer corners are rounded so the whole rail
/// still reads as one pill.
fn rail_stub(
  axis: Axis, length: Pixels, thickness: Rems, radius: Rems, color: Hsla, leading: bool,
) -> Div {
  let stub = div().flex_shrink_0().bg(color);
  let stub = axis_size(axis, stub, length, thickness);
  match (leading, matches!(axis, Axis::Horizontal)) {
    (true, true) => stub.rounded_l(radius),
    (false, true) => stub.rounded_r(radius),
    (true, false) => stub.rounded_b(radius),
    (false, false) => stub.rounded_t(radius),
  }
}

/// The zero-width slot a thumb hangs off.
///
/// Because the slot takes no room, two values that land on one position share
/// the same flow point instead of pushing each other apart.
fn thumb_slot(axis: Axis, cross: Pixels) -> Div {
  match axis {
    Axis::Horizontal => div().flex_shrink_0().w(px(0.)).h(cross),
    Axis::Vertical => div().flex_shrink_0().w(cross).h(px(0.)),
  }
}

/// Centres a pill on the slot it hangs off.
fn centre_on_slot<T: Styled>(axis: Axis, pill: T, main: Pixels) -> T {
  match axis {
    Axis::Horizontal => pill.ml(-main / 2.0),
    Axis::Vertical => pill.mt(-main / 2.0),
  }
}

/// The track positions of the ticks, as `(percentage, is_major)`.
///
/// Above [`MAX_TICKS`] marks only the long ones are drawn, and above that none
/// at all: a slider is a control, not a ruler.
pub(super) fn tick_positions(
  min: f32, max: f32, step: f32, major_ratio: u32, to_percentage: impl Fn(f32) -> f32,
) -> Vec<(f32, bool)> {
  if step <= 0.0 || max <= min {
    return Vec::new();
  }
  let ratio = major_ratio.max(1);
  let count = ((max - min) / step).floor() as u32;
  if count == 0 {
    return Vec::new();
  }

  let stride = if count > MAX_TICKS {
    if count / ratio > MAX_TICKS {
      return Vec::new();
    }
    ratio
  } else {
    1
  };

  (0..=count)
    .step_by(stride as usize)
    .map(|index| {
      let value = (min + index as f32 * step).min(max);
      (to_percentage(value), index % ratio == 0)
    })
    .collect()
}

impl Slider {
  /// Creates a slider bound to `state`. The element id is derived from the
  /// state's entity id, so two sliders over distinct states never collide.
  /// Use [`Slider::id`] to override.
  pub fn new(state: &Entity<SliderState>) -> Self {
    Self {
      id: ("slider", state.entity_id()).into(),
      state: state.clone(),
      style: StyleRefinement::default(),
      size: Size::default(),
      disabled: false,
      axis: Axis::Horizontal,
      preview: None,
      preview_trigger: SliderPreviewTrigger::default(),
    }
  }

  /// Overrides the element id derived from the state's entity id.
  pub fn id(mut self, id: impl Into<ElementId>) -> Self {
    self.id = id.into();
    self
  }

  /// Show a preview for the point the pointer names, or for the thumb a drag is
  /// moving: the content is any element, not only a text tooltip. A media
  /// player's seek bar is the typical case — render a frame thumbnail for
  /// [`SliderPreview::value`] and the slider places it over the rail.
  ///
  /// The builder is asked again on every render while the preview is visible,
  /// so it sees a drag's live value; and since a slider is a `RenderOnce`
  /// element with no state of its own, prefer plain elements over a new view
  /// unless the content needs state that outlives one frame.
  ///
  /// The overlay is deferred, so it paints over whatever stands behind the
  /// slider — an ancestor that hides its own overflow still clips it. It is
  /// laid out inside the slider's track, so auto-width content is measured
  /// against that: one em wide on a vertical slider, where the content should
  /// bring a width of its own.
  pub fn preview<E, F>(mut self, builder: F) -> Self
  where
    E: IntoElement,
    F: Fn(SliderPreview, &mut Window, &mut App) -> E + 'static, {
    self.preview = Some(Box::new(move |preview, window, cx| {
      builder(preview, window, cx).into_any_element()
    }));
    self
  }

  /// What shows the preview: anywhere on the rail (the default) or only on a
  /// thumb. A drag shows it either way.
  pub fn preview_trigger(mut self, trigger: SliderPreviewTrigger) -> Self {
    self.preview_trigger = trigger;
    self
  }

  pub fn horizontal(mut self) -> Self {
    self.axis = Axis::Horizontal;
    self
  }

  pub fn vertical(mut self) -> Self {
    self.axis = Axis::Vertical;
    self
  }

  /// The pill a thumb is drawn as, without any interaction. It knows nothing
  /// about where the thumb is: the flow places it.
  fn thumb_pill(&self, axis: Axis, pill: ThumbPill) -> Div {
    let ThumbPill {
      main,
      cross,
      radius,
      color,
    } = pill;
    axis_size(
      axis,
      div()
        .flex_shrink_0()
        .rounded(radius)
        .bg(color)
        .debug_selector(|| "SLIDER-THUMB".into()),
      main,
      cross,
    )
  }

  /// A draggable thumb: the pill plus the gesture that moves it. `is_start`
  /// selects the element id and which thumb the drag belongs to.
  fn thumb(
    &self, axis: Axis, pill: ThumbPill, is_start: bool, state: Entity<SliderState>,
    preview_hover: Option<Entity<PreviewHover>>,
  ) -> Stateful<Div> {
    let thumb_id = if is_start {
      "slider-thumb-start"
    } else {
      "slider-thumb-end"
    };
    let entity_id = state.entity_id();
    self
      .thumb_pill(axis, pill)
      .id((thumb_id, entity_id.as_u64()))
      .when(!self.disabled, |this| {
        this
          .cursor_pointer()
          .on_mouse_down(MouseButton::Left, {
            let state = state.clone();
            move |_, _, cx| {
              cx.stop_propagation();
              state.update(cx, |state, cx| {
                state.dragging = true;
                cx.notify();
              });
            }
          })
          .on_drag(DragThumb((entity_id, is_start)), |drag, _, _, cx| {
            cx.stop_propagation();
            cx.new(|_| drag.clone())
          })
          .on_drag_move({
            let state = state.clone();
            move |e: &DragMoveEvent<DragThumb>, _, cx| {
              let DragThumb((id, drag_is_start)) = e.drag(cx).clone();
              if id != entity_id || drag_is_start != is_start {
                return;
              }

              let position = e.event.position;
              state.update(cx, |state, cx| {
                state.update_by_position(axis, position, is_start, cx);
              });
            }
          })
          // A thumb-scoped preview is about the pill, not about the rail under
          // it, so the pill's own hitbox decides.
          .when_some(
            preview_hover.filter(|_| self.preview_trigger == SliderPreviewTrigger::Thumb),
            |this, hover| {
              let thumb = if is_start {
                ThumbKind::RangeStart
              } else {
                ThumbKind::Value
              };
              this.on_hover({
                move |hovered, _, cx| {
                  let thumb = hovered.then_some(thumb);
                  hover.update(cx, |hover, cx| {
                    if hover.set_thumb(thumb) {
                      cx.notify();
                    }
                  });
                }
              })
            },
          )
      })
  }
}

impl_disableable!(Slider);
impl_sizable!(Slider);
impl_styled!(Slider);

impl RenderOnce for Slider {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let axis = self.axis;
    let entity_id = self.state.entity_id();

    // Where the pointer stands, for a preview. Keyed state, so it dies with the
    // element: a slider that leaves the frame has no hover either.
    let preview_hover = self.preview.is_some().then(|| {
      window.use_keyed_state(("slider-preview", entity_id.as_u64()), cx, |_, _| {
        PreviewHover::default()
      })
    });

    // `Range` is not `Copy`, so clone the (8-byte) value out of the state. The
    // rail's measured length comes out with everything else, because the
    // linear layout computes every span width from it.
    let (
      percentage,
      is_range,
      active_thumb_start,
      origin_pct,
      drag_pct,
      tick_marks,
      preview,
      rail,
      travel,
    ) = {
      let state = self.state.read(cx);
      let drag_pct = match state.drag_value {
        Some(value) if !state.value.is_range() => Some(state.value_to_percentage(value.start())),
        _ => None,
      };
      let tick_marks = if state.ticks {
        tick_positions(
          state.min,
          state.max,
          state.step,
          state.major_tick_ratio,
          |value| state.value_to_percentage(value),
        )
      } else {
        Vec::new()
      };

      // A preview is only resolved for an enabled slider with one configured:
      // without a builder the hover listeners are not wired either, so this is
      // the one place that decides.
      let preview = match preview_hover.as_ref() {
        Some(hover) if !self.disabled => state.preview(self.preview_trigger, hover.read(cx)),
        _ => None,
      };
      let rail = match axis {
        Axis::Horizontal => state.bounds.size.width,
        Axis::Vertical => state.bounds.size.height,
      };
      (
        state.percentage.clone(),
        state.value.is_range(),
        state.active_thumb_start,
        state.origin_percentage(),
        drag_pct,
        tick_marks,
        preview,
        rail,
        state.travel_length(axis),
      )
    };

    let rem = window.rem_size();

    // The hover flag behind the thumb's grow-and-brighten transition, fed by
    // the container's listener. One flag drives every thumb, and a pressed
    // thumb stays expanded for the whole gesture.
    let hover_state =
      window.use_keyed_state(("slider-thumb-hovered", entity_id.as_u64()), cx, |_, _| {
        false
      });
    let hover_t = transition(
      (("slider-thumb-hovered", entity_id.as_u64()), "t"),
      if *hover_state.read(cx) || self.state.read(cx).dragging {
        1.0
      } else {
        0.0
      },
      Transition::new(duration::THUMB_HOVER).easing(Easing::EaseOut),
      window,
      cx,
    );

    // The pill's cross size is one em; along the rail it is 0.25em at rest and
    // 0.5em on hover.
    let thumb_cross = self.size.thumb_size().to_pixels(rem);
    let thumb_main_rest = self.size.em(THUMB_REST_EM).to_pixels(rem);
    let thumb_main_hover = self.size.em(THUMB_HOVER_EM).to_pixels(rem);
    let thumb_main = thumb_main_rest + (thumb_main_hover - thumb_main_rest) * hover_t;

    // How much room a pill takes on each side of its centre: its own overhang
    // plus the gap that separates it from the rail's ends. The travel range is
    // inset by this much at each end, so the flow places a thumb at 0% or 100%
    // on the same centre line the state's pointer mapping uses.
    let travel_inset = thumb_clearance(thumb_main_hover);

    // The pill every thumb is drawn as, built once so a pending thumb differs
    // only in colour — and in particular is the same width, since the flow
    // places the spans around the slot the pill hangs off.
    let pill = ThumbPill {
      main: thumb_main,
      cross: thumb_cross,
      radius: self.size.em(THUMB_RADIUS_EM),
      // The control's own ink, tinted with the fill it belongs to — the same
      // thumb a switch draws, so the two controls cannot drift apart. The pill
      // is translucent so the rail's fill shows through it.
      color: crate::thumb_color(cx.theme().colors(), cx.theme().primary, hover_t)
        .opacity(THUMB_OPACITY_REST + THUMB_OPACITY_HOVER * hover_t),
    };

    // The same pill tinted with the warning colour, so a pending value reads as
    // a thumb rather than as a different kind of mark.
    let pending_pill = ThumbPill {
      color: crate::thumb_color(cx.theme().colors(), cx.theme().warning, hover_t)
        .opacity(THUMB_OPACITY_REST + THUMB_OPACITY_HOVER),
      ..pill
    };

    // A pending value equal to the committed one has nothing to show: it would
    // only repaint the same pill.
    let preview_pct = drag_pct.filter(|pct| *pct != percentage.end);

    // A range fills between its thumbs, so its low end takes the origin's part.
    let (origin, actual) = if is_range {
      (percentage.start, percentage.end)
    } else {
      (origin_pct, percentage.end)
    };
    // The thumbs in flow order. A later child draws over an earlier one, so a
    // stable sort keeps the pending thumb on top when two land on one spot.
    let mut thumb_kinds: Vec<(f32, ThumbKind)> = Vec::with_capacity(3);
    if is_range {
      thumb_kinds.push((percentage.start, ThumbKind::RangeStart));
    }
    thumb_kinds.push((percentage.end, ThumbKind::Value));
    if let Some(pct) = preview_pct {
      thumb_kinds.push((pct, ThumbKind::Pending));
    }
    thumb_kinds.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The painted stretches of the rail.
    let spans = rail_spans(origin, actual, drag_pct);

    // The rail's spans, with a zero-width slot for each thumb cut between them:
    // the linear layout places the pills where the spans meet.
    let thumb_positions: Vec<f32> = thumb_kinds.iter().map(|(at, _)| *at).collect();
    let parts = rail_parts(&spans, &thumb_positions);
    let span_kind = |part: &RailPart| match part {
      RailPart::Span { kind, .. } => Some(*kind),
      RailPart::Thumb { .. } => None,
    };
    let lead_kind = parts
      .iter()
      .find_map(span_kind)
      .unwrap_or(TrackSegment::Track);
    let tail_kind = parts
      .iter()
      .rev()
      .find_map(span_kind)
      .unwrap_or(TrackSegment::Track);

    // The pills, each hung off its zero-width slot. The pill overflows the slot
    // by half its own length, so its own hover growth never moves the layout;
    // it is deferred so pills paint above the rail spans.
    let pills: Vec<AnyElement> = thumb_kinds
      .iter()
      .map(|(_, kind)| {
        let pill: AnyElement = match kind {
          ThumbKind::Pending => {
            centre_on_slot(axis, self.thumb_pill(axis, pending_pill), thumb_main).into_any_element()
          }
          ThumbKind::RangeStart => centre_on_slot(
            axis,
            self.thumb(axis, pill, true, self.state.clone(), preview_hover.clone()),
            thumb_main,
          )
          .into_any_element(),
          ThumbKind::Value => centre_on_slot(
            axis,
            self.thumb(axis, pill, false, self.state.clone(), preview_hover.clone()),
            thumb_main,
          )
          .into_any_element(),
        };
        deferred(thumb_slot(axis, thumb_cross).child(pill)).into_any_element()
      })
      .collect();

    let primary = cx.theme().primary;
    let warning = cx.theme().warning;
    // The rail is the same hue as the fill it sits beside, stepped back toward
    // the surface so the filled part stays the strong one. The primary pair is
    // precomputed as a token.
    let track = cx.theme().primary_track;
    let color_of = |kind: TrackSegment| match kind {
      TrackSegment::Track => track,
      TrackSegment::Primary => primary,
      TrackSegment::Warning => warning,
    };

    let thickness = self.size.track_thickness();
    // The rail's ends are rounded as one pill: half its own thickness.
    let radius = rems(thickness.0 * 0.5);

    // The preview, if anything shows it: an overlay the flow does not see, hung
    // off the point it describes and anchored to whichever side has room, so a
    // preview near a window edge slides in instead of being cut off. It is
    // deferred because a preview over the frame behind the slider is the whole
    // point of having one. The anchor is a window position because the track's
    // own layout is the flow's business: a slot standing on it would leave the
    // overlay to whatever alignment the rail happens to use.
    let preview = preview.and_then(|preview| {
      let build = self.preview.as_ref()?;
      let content = build(preview, window, cx);
      let (anchor, position) = {
        let state = self.state.read(cx);
        let offset = state.thumb_offset(axis, preview.percentage);
        match axis {
          // Over the rail, centred on the value.
          Axis::Horizontal => (
            Anchor::BottomCenter,
            point(
              state.bounds.origin.x + offset,
              state.bounds.origin.y - px(PREVIEW_GAP_PX),
            ),
          ),
          // Beside the rail, centred on the value.
          Axis::Vertical => (
            Anchor::RightCenter,
            point(
              state.bounds.right() + px(PREVIEW_GAP_PX),
              state.bounds.origin.y + offset,
            ),
          ),
        }
      };
      Some(
        deferred(
          anchored()
            .anchor(anchor)
            .position(position)
            .snap_to_window_with_margin(px(PREVIEW_MARGIN_PX))
            .child(content),
        )
        .with_priority(1),
      )
    });

    let state_for_down = self.state.clone();
    let drag_start = active_thumb_start;

    // The rail's children: the two end stubs and the spans between them, all
    // flex children of exact pixel width, plus zero-width thumb slots in flow
    // order. Until the rail has been measured there is no width to divide up,
    // so it draws nothing rather than laying itself out against a guess and
    // shifting on the next frame.
    let mut travel_range: Vec<AnyElement> = Vec::new();
    if rail > px(0.) && travel > px(0.) {
      // Ticks are decorative marks rather than spans: they overlay the rail at
      // computed pixel positions and paint before the spans, so the fill reads
      // over them.
      if !tick_marks.is_empty() {
        let minor = self.size.em(TICK_HEIGHT_EM).to_pixels(rem);
        let major = self.size.em(MAJOR_TICK_HEIGHT_EM).to_pixels(rem);
        let border = cx.theme().muted_foreground.opacity(opacity::FAINT);
        let cross = self.size.thumb_size().to_pixels(rem);
        travel_range.push(
          div()
            .absolute()
            .inset_0()
            .children(
              tick_marks
                .into_iter()
                .map(|(pct, is_major)| {
                  let height = if is_major { major } else { minor };
                  let at = travel_inset + travel * pct;
                  div()
                    .absolute()
                    .w(px(TICK_WIDTH_PX))
                    .h(height)
                    .bg(border)
                    .when(matches!(axis, Axis::Horizontal), |this| {
                      this
                        .left(at - px(TICK_WIDTH_PX / 2.0))
                        .top((cross - height) / 2.0)
                    })
                    .when(matches!(axis, Axis::Vertical), |this| {
                      this
                        .bottom(at - px(TICK_WIDTH_PX / 2.0))
                        .left((cross - height) / 2.0)
                        .w(height)
                        .h(px(TICK_WIDTH_PX))
                    })
                    .into_any_element()
                })
                .collect::<Vec<_>>(),
            )
            .into_any_element(),
        );
      }

      let layout = rail_layout(&parts, rail, travel_inset);
      let mut pills = pills.into_iter();

      travel_range.push(
        rail_stub(
          axis,
          layout.lead,
          thickness,
          radius,
          color_of(lead_kind),
          true,
        )
        .into_any_element(),
      );
      for (part, width) in parts.iter().zip(&layout.widths) {
        match part {
          RailPart::Span { kind, .. } => {
            travel_range.push(
              rail_flow_span(axis, *width, thickness, color_of(*kind), "SLIDER-SPAN")
                .into_any_element(),
            );
          }
          RailPart::Thumb { .. } => {
            if let Some(pill) = pills.next() {
              travel_range.push(pill);
            }
          }
        }
      }
      travel_range.push(
        rail_stub(
          axis,
          layout.trail,
          thickness,
          radius,
          color_of(tail_kind),
          false,
        )
        .into_any_element(),
      );
    }

    h_flex()
      .id(self.id)
      .when(matches!(axis, Axis::Horizontal), |this| {
        this.h(self.size.component_height()).w_full()
      })
      .when(matches!(axis, Axis::Vertical), |this| {
        this
          .w(self.size.component_height())
          .h(DEFAULT_VERTICAL_HEIGHT)
      })
      .items_center()
      .justify_center()
      .when(!self.disabled, |this| {
        this
          .on_hover({
            let hover_state = hover_state.clone();
            move |hovered, _, cx| {
              hover_state.update(cx, |state, cx| {
                if *state != *hovered {
                  *state = *hovered;
                  cx.notify();
                }
              });
            }
          })
          // A release anywhere ends the gesture; if the release itself was
          // missed, the next unpressed move does.
          .on_mouse_up(MouseButton::Left, {
            let state = self.state.clone();
            move |_, _, cx| {
              state.update(cx, |state, cx| state.end_drag(cx));
            }
          })
          .on_mouse_up_out(MouseButton::Left, {
            let state = self.state.clone();
            move |_, _, cx| {
              state.update(cx, |state, cx| state.end_drag(cx));
            }
          })
          .on_mouse_move({
            let state = self.state.clone();
            move |e: &MouseMoveEvent, _, cx| {
              if e.pressed_button.is_none() && state.read(cx).dragging {
                state.update(cx, |state, cx| state.end_drag(cx));
              }
            }
          })
      })
      .child(
        // A band one em tall, not a hairline, so the pointer can land on it. It
        // is also the hit target for presses away from a thumb, which stop the
        // event before it gets here.
        div()
          .id(("slider-track", entity_id.as_u64()))
          .relative()
          .when(matches!(axis, Axis::Horizontal), |this| {
            this.h(self.size.thumb_size()).w_full()
          })
          .when(matches!(axis, Axis::Vertical), |this| {
            this.w(self.size.thumb_size()).h_full()
          })
          .flex()
          // Reversed on the vertical axis so the first child is at the bottom:
          // the flow order then means the same thing on both axes, a fraction
          // measured from the minimum.
          .when(matches!(axis, Axis::Horizontal), |this| {
            this.flex_row().items_center()
          })
          .when(matches!(axis, Axis::Vertical), |this| {
            this.flex_col_reverse().items_center()
          })
          .when(!self.disabled, |this| this.cursor_pointer())
          .on_prepaint({
            let state = self.state.clone();
            move |bounds, window, cx| {
              let changed = state.update(cx, |state, _cx| {
                let changed =
                  state.bounds.size != bounds.size || state.travel_inset != travel_inset;
                state.set_geometry(bounds, travel_inset);
                changed
              });
              // The rail is laid out from its measured length, so a first
              // measurement or a resize needs one more frame; only a real
              // change asks, so a settled rail never requests its successor.
              if changed {
                window.request_animation_frame();
              }
            }
          })
          .when(!self.disabled, |this| {
            this
              .on_mouse_down(MouseButton::Left, move |e: &MouseDownEvent, _, cx| {
                state_for_down.update(cx, |state, cx| {
                  state.dragging = true;
                  state.choose_active_thumb(axis, e.position);
                  state.update_by_position(axis, e.position, state.active_thumb_start, cx);
                  // Notify even when the value did not change: the rebuilt
                  // element must carry the fresh `active_thumb_start` for the
                  // drag below.
                  cx.notify();
                });
              })
              .on_drag(DragThumb((entity_id, drag_start)), |drag, _, _, cx| {
                cx.stop_propagation();
                cx.new(|_| drag.clone())
              })
              .on_drag_move({
                let state = self.state.clone();
                move |e: &DragMoveEvent<DragThumb>, _, cx| {
                  let DragThumb((id, is_start)) = e.drag(cx).clone();
                  if id != entity_id {
                    return;
                  }
                  let position = e.event.position;
                  state.update(cx, |state, cx| {
                    state.update_by_position(axis, position, is_start, cx);
                  });
                }
              })
          })
          .when_some(preview_hover.filter(|_| !self.disabled), |this, hover| {
            this
              .on_mouse_move({
                let state = self.state.clone();
                let hover = hover.clone();
                move |e: &MouseMoveEvent, _, cx| {
                  let value = state.read(cx).value_at_position(axis, e.position);
                  hover.update(cx, |hover, cx| {
                    if hover.set_value(value) {
                      cx.notify();
                    }
                  });
                }
              })
              .on_hover({
                move |hovered, _, cx| {
                  if *hovered {
                    return;
                  }
                  hover.update(cx, |hover, cx| {
                    if hover.set_value(None) {
                      cx.notify();
                    }
                  });
                }
              })
          })
          // Every piece on the rail is positioned against the track, so the
          // spans tile it and the pills stand on top of them.
          .children(travel_range)
          // The overlay is a child of the track so that its anchor is measured
          // from the same origin the thumb positions are.
          .children(preview),
      )
      .opacity(if self.disabled {
        opacity::DISABLED
      } else {
        1.0
      })
      .refine_style(&self.style)
  }
}
