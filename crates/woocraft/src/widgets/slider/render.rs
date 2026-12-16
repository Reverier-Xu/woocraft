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

/// Every length the rail derives from the thumb, resolved once per frame.
///
/// The rail's own geometry, resolved once per frame.
///
/// Every position on the rail comes from here, so a piece never has to agree
/// with its neighbours: it is pinned by distance, not sized.
#[derive(Clone, Copy, Debug)]
pub(super) struct RailGeometry {
  /// The travel range's length along the rail, as of the last layout.
  travel: Pixels,
  /// The clear space a pill takes on each side: its own overhang plus the gap.
  pub(super) clearance: Pixels,
  /// The rail's own length, edges included.
  pub(super) length: Pixels,
  /// The distance from the rail's edge to where a thumb's centre stops.
  pub(super) inset: Pixels,
}

impl RailGeometry {
  /// The geometry of a rail `travel` long, with the given pill clearance.
  ///
  /// The travel range is inset by exactly the clearance on each side, so a
  /// thumb at 0% or 100% has its own edge flush with the rail's and the track
  /// reaches both edges of the component.
  pub(super) fn new(travel: Pixels, clearance: Pixels) -> Self {
    let inset = clearance;
    Self {
      travel,
      clearance,
      length: inset * 2.0 + travel,
      inset,
    }
  }

  /// The painted extent of a span, as distances from the rail's leading edge.
  ///
  /// Where a span sits and which of its ends are the rail's own.
  ///
  /// `from` and `to` are shares of the travel range. An end that lands on a
  /// thumb gives back the pill's clearance, so the track never runs under a
  /// pill. A span with no thumb at an end reaches the rail's edge instead, and
  /// that end is the one that gets a rounded cap — so the extent and the caps
  /// come from one decision rather than two that could disagree.
  ///
  /// At an extreme the two rules meet exactly: the travel range is inset by the
  /// clearance, so a pill at 0% has its own edge on the rail's edge and the
  /// span beside it starts at the pill's other edge.
  pub(super) fn span_extent(
    self, from: f32, to: f32, at_thumb: impl Fn(f32) -> bool,
  ) -> ((Pixels, Pixels), (bool, bool)) {
    let first = from <= f32::EPSILON;
    let last = to >= 1.0 - f32::EPSILON;

    let start = if at_thumb(from) {
      self.inset + self.boundary(from) + self.clearance
    } else if first {
      px(0.)
    } else {
      self.inset + self.boundary(from)
    };
    let end = if at_thumb(to) {
      self.inset + self.boundary(to) - self.clearance
    } else if last {
      self.length
    } else {
      self.inset + self.boundary(to)
    };

    // An end is capped when it is the rail's own edge, which is exactly when no
    // pill sits on it.
    let caps = (first && !at_thumb(from), last && !at_thumb(to));
    ((start, end.max(start)), caps)
  }

  /// The painted position of a share along the travel range.
  ///
  /// Spans are pinned between two of these, so a span's end sits exactly where
  /// its neighbour starts. Rounding each span's own width instead leaves the
  /// accumulated error at the end of the row, which reads as a gap between the
  /// track and the trailing stub.
  pub(super) fn boundary(self, share: f32) -> Pixels {
    let at = self.travel * share;
    px(at.as_f32().round())
  }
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

    // `Range` is not `Copy`, so clone the (8-byte) value out of the state.
    let (percentage, is_range, active_thumb_start, origin_pct, drag_pct, tick_marks, preview) = {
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
      (
        state.percentage.clone(),
        state.value.is_range(),
        state.active_thumb_start,
        state.origin_percentage(),
        drag_pct,
        tick_marks,
        preview,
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
    // plus the gap that separates it from the track. The travel range starts
    // and ends this far from the component's edges, so a thumb at 0% or 100%
    // has its own edge flush with the rail's.
    let clearance = thumb_clearance(thumb_main_hover);
    let travel_inset = clearance;

    // The travel range's length as of the last layout, so every position on the
    // rail is an exact pixel offset. The layout never reads it back: pieces are
    // pinned by distance, not sized.
    let travel = {
      let state = self.state.read(cx);
      state.travel_length(axis)
    };
    let geometry = RailGeometry::new(travel, clearance);
    let rail_length = geometry.length;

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

    // The pills, each positioned by the centre of the value it stands on.
    let pills: Vec<AnyElement> = thumb_kinds
      .iter()
      .map(|(at, kind)| {
        let centre = travel_inset + geometry.boundary(*at);
        let at = centre - thumb_main / 2.0;
        match kind {
          ThumbKind::Pending => {
            rail_pill(axis, self.thumb_pill(axis, pending_pill), at, thumb_cross).into_any_element()
          }
          ThumbKind::RangeStart => rail_pill(
            axis,
            self.thumb(axis, pill, true, self.state.clone(), preview_hover.clone()),
            at,
            thumb_cross,
          )
          .into_any_element(),
          ThumbKind::Value => rail_pill(
            axis,
            self.thumb(axis, pill, false, self.state.clone(), preview_hover.clone()),
            at,
            thumb_cross,
          )
          .into_any_element(),
        }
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
    let rail = RailShape {
      length: rail_length,
      thickness,
      radius,
      debug: "SLIDER-SPAN",
    };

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

    let mut travel_range: Vec<AnyElement> = Vec::with_capacity(spans.len() + 1);
    // Ticks are marks rather than spans: they overlay the rail at the same
    // positions the values stand on, painted before the spans so the fill reads
    // over them.
    if !tick_marks.is_empty() {
      travel_range.push(
        div()
          .absolute()
          .inset_0()
          .children({
            let minor = self.size.em(TICK_HEIGHT_EM).to_pixels(rem);
            let major = self.size.em(MAJOR_TICK_HEIGHT_EM).to_pixels(rem);
            let border = cx.theme().muted_foreground.opacity(opacity::FAINT);
            tick_marks
              .into_iter()
              .map(|(pct, is_major)| {
                let height = if is_major { major } else { minor };
                // A tick stands where the value stands, which is the same
                // `inset + boundary` a pill uses — not a fraction of the whole
                // track, whose edges are further out.
                let at = travel_inset + geometry.boundary(pct);
                div()
                  .absolute()
                  .w(px(TICK_WIDTH_PX))
                  .h(height)
                  .bg(border)
                  .when(matches!(axis, Axis::Horizontal), |this| {
                    this
                      .left(at)
                      .ml(-px(TICK_WIDTH_PX / 2.0))
                      .top(relative(0.5))
                      .mt(-height / 2.0)
                  })
                  .when(matches!(axis, Axis::Vertical), |this| {
                    this
                      .bottom(at)
                      .mb(-px(TICK_WIDTH_PX / 2.0))
                      .left(relative(0.5))
                      .ml(-height / 2.0)
                      .w(height)
                      .h(px(TICK_WIDTH_PX))
                  })
                  .into_any_element()
              })
              .collect::<Vec<_>>()
          })
          .into_any_element(),
      );
    }

    // The rail first, then the pills on top of it.
    //
    // A pill must never be painted over by the track, and the spans and pills
    // used to be pushed in flow order — so a thumb near an end had the span
    // after it drawn over the top. Drawing all the spans before any pill
    // removes the question entirely.
    let at_thumb = |value: f32| {
      thumb_kinds
        .iter()
        .any(|(at, _)| (at - value).abs() < f32::EPSILON)
    };
    for span in &spans {
      let ((start, end), caps) = geometry.span_extent(span.from, span.to, at_thumb);
      travel_range
        .push(rail_span(axis, start, end, rail, color_of(span.kind), caps).into_any_element());
    }
    travel_range.extend(pills);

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
          // Everything on the rail is positioned against this box, so it is the
          // only thing that needs a size.
          .relative()
          .when(matches!(axis, Axis::Horizontal), |this| {
            this.h(self.size.thumb_size()).w_full()
          })
          .when(matches!(axis, Axis::Vertical), |this| {
            this.w(self.size.thumb_size()).h_full()
          })
          .when(!self.disabled, |this| this.cursor_pointer())
          .on_prepaint({
            let state = self.state.clone();
            move |bounds, _, cx| {
              // Only dragging reads the geometry: the layout is the flow's.
              state.update(cx, |state, _cx| state.set_geometry(bounds, travel_inset));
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
