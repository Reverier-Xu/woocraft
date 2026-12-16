//! Numeric slider with one thumb (a value) or two (a range).
//!
//! Every piece of the rail is pinned between two absolute positions derived
//! from the travel range: a span knows where it starts and ends, and a pill
//! stands on its value's position. Nothing is sized by the layout, so no piece
//! has to agree with its neighbours and a rounding error cannot accumulate into
//! a gap.
//!
//! The travel range is inset from the component's edges by the pill's
//! clearance, so a thumb at 0% or 100% has its own edge flush with the rail's.
//!
//! A preview ([`Slider::preview`]) is not a tooltip bound to a pill: it is an
//! overlay anchored to the value under the pointer, or to the thumb a drag is
//! moving, and its content is any element. That is what a media player's seek
//! bar needs — a frame thumbnail for the second the pointer names — so the
//! builder is asked again on every frame of the gesture, and the overlay is
//! deferred to paint over the frame behind the slider rather than under it.
//!
//! # Example
//! ```no_run
//! use gpui::AppContext as _;
//! use woocraft::{SliderState, gpui::TestAppContext};
//!
//! let app = TestAppContext::single();
//! app.update(|cx| {
//!   let volume = cx.new(|_| SliderState::new().min(0.0).max(100.0).step(1.0));
//!   let price = cx.new(|_| {
//!     SliderState::new()
//!       .min(0.0)
//!       .max(100.0)
//!       .default_value((25.0, 75.0))
//!   });
//! });
//! ```

use gpui::{
  Anchor, AnyElement, App, AppContext as _, Axis, Bounds, Context, Div, DragMoveEvent, ElementId,
  Empty, Entity, EntityId, EventEmitter, Hsla, InteractiveElement as _, IntoElement, Length,
  MouseButton, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Rems, Render, RenderOnce,
  Stateful, StatefulInteractiveElement as _, StyleRefinement, Styled, Window, anchored, deferred,
  div, point, prelude::FluentBuilder as _, px, relative, rems,
};

use crate::{
  ActiveTheme, Easing, ElementExt, Size, StyledExt, Transition, duration, h_flex, opacity,
  transition,
};

/// Every n-th tick is drawn longer unless the caller overrides it.
const DEFAULT_MAJOR_TICK_RATIO: u32 = 5;
/// Height of a minor tick, in ems of the slider's size tier.
const TICK_HEIGHT_EM: f32 = 0.3;
/// Gap between a preview and the rail it stands over.
const PREVIEW_GAP_PX: f32 = 4.0;
/// How far a preview keeps clear of the window's edges, so it is never cut off.
const PREVIEW_MARGIN_PX: f32 = 8.0;
/// Height of a major tick: only a little taller, so the marks read as a ruler
/// rather than as a second track.
const MAJOR_TICK_HEIGHT_EM: f32 = 0.5;
/// Tick thickness in device pixels: a hairline, like a border.
const TICK_WIDTH_PX: f32 = 1.0;
/// Above this many ticks per track they are skipped: a 0.01 step over 0..=100
/// would otherwise paint ten thousand lines nobody can read.
const MAX_TICKS: u32 = 200;

mod input;
mod render;
mod state;

mod value;

pub use value::{
  SliderEvent, SliderOrigin, SliderPreview, SliderPreviewTrigger, SliderScale, SliderValue,
};

/// The clear space kept between the track and the pill on each side.
///
/// Shared with the switch, which paints the same pill on a filled track: there
/// the gap is the sliver of track left unpainted beside the thumb.
pub(crate) const TRACK_THUMB_GAP: Pixels = px(2.);

/// Default length of a vertical slider's track, in rems.
const DEFAULT_VERTICAL_HEIGHT: Rems = rems(8.);

/// The room a pill takes on each side of its own centre.
///
/// Its overhang at the widest it ever gets, plus the gap that separates it from
/// the track. Measured from the hover width rather than the current one, so a
/// pill that grows under the pointer does not push the track around.
///
/// Both controls place their travel range with this one quantity — the slider's
/// rail insets by it, the switch's fill stops by it — which is what makes a
/// pill stand the same distance from its track on either.
pub(crate) fn thumb_clearance(thumb_main_hover: Pixels) -> Pixels {
  thumb_main_hover / 2.0 + TRACK_THUMB_GAP
}

/// The pill's length along its rail at rest, as a fraction of the size tier.
pub(crate) const THUMB_REST_EM: f32 = 0.25;
/// The pill's length along its rail on hover.
pub(crate) const THUMB_HOVER_EM: f32 = 0.5;
/// The pill's corner radius, as a fraction of the size tier.
pub(crate) const THUMB_RADIUS_EM: f32 = 0.125;
/// How solid the pill is at rest, and how much more solid it gets on hover.
///
/// Translucent enough that the rail's fill reads through it, so the pill
/// belongs to the track it stands on rather than covering it. At rest it sits
/// at the disabled opacity and lifts to the quiet opacity on hover, keeping
/// the ramp on the design-token scale instead of a private alpha table.
pub(crate) const THUMB_OPACITY_REST: f32 = opacity::DISABLED;
pub(crate) const THUMB_OPACITY_HOVER: f32 = opacity::QUIET - opacity::DISABLED;

/// The rail's fixed shape: everything about it that does not move.
///
/// Grouped so a span can be asked for by the two positions that matter, instead
/// of every call repeating the rail's length, thickness and corner radius.
///
/// Shared with the switch, whose rail is this one with the origin fixed at
/// zero: the two controls paint the same line, so a thickness or a radius that
/// differs between them is a bug in one of them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RailShape {
  /// The rail's thickness across the axis it runs along.
  pub(crate) thickness: Rems,
  /// The corner radius of the rail's own ends.
  pub(crate) radius: Rems,
  /// The selector the rail's spans are recorded under, for tests.
  pub(crate) debug: &'static str,
}

/// A point on a rail resolved by layout: a share of the rail plus a fixed
/// pixel offset.
///
/// Using a relative share and a margin keeps absolute-positioned rail pieces
/// correct on the very first frame, before the rail's bounds are known.
#[derive(Clone, Copy, Debug)]
pub(crate) struct RailPoint {
  pub(crate) share: f32,
  pub(crate) offset: Pixels,
}

fn rail_span_base(axis: Axis, rail: RailShape, color: Hsla, caps: (bool, bool)) -> Div {
  let RailShape { radius, debug, .. } = rail;
  let span = div()
    .absolute()
    .bg(color)
    .debug_selector(move || debug.into());
  match (caps, matches!(axis, Axis::Horizontal)) {
    ((true, true), true) => span.rounded_l(radius).rounded_r(radius),
    ((true, false), true) => span.rounded_l(radius),
    ((false, true), true) => span.rounded_r(radius),
    ((true, true), false) => span.rounded_b(radius).rounded_t(radius),
    ((true, false), false) => span.rounded_b(radius),
    ((false, true), false) => span.rounded_t(radius),
    _ => span,
  }
}

/// One span of the track, pinned between two pixel positions on a rail of
/// `length`.
///
/// Used by fixed-size rails such as the switch, where the length is known
/// before layout. `caps` says which ends are the rail's own ends: those are
/// rounded, and only those.
pub(crate) fn rail_span(
  axis: Axis, from: Pixels, to: Pixels, length: Pixels, rail: RailShape, color: Hsla,
  caps: (bool, bool),
) -> Div {
  let span = rail_span_base(axis, rail, color, caps);
  let half = rail.thickness / 2.0;
  match axis {
    Axis::Horizontal => span
      .left(from)
      .right(length - to)
      .h(rail.thickness)
      .top(relative(0.5))
      .mt(-half),
    Axis::Vertical => span
      .bottom(from)
      .top(length - to)
      .w(rail.thickness)
      .left(relative(0.5))
      .ml(-half),
  }
}

/// One span of a rail whose length is only known by layout.
///
/// Both ends are `RailPoint`s, so the span paints the right place on the first
/// frame without waiting for a measurement pass.
pub(crate) fn rail_span_relative(
  axis: Axis, from: RailPoint, to: RailPoint, rail: RailShape, color: Hsla, caps: (bool, bool),
) -> Div {
  let span = rail_span_base(axis, rail, color, caps);
  let half = rail.thickness / 2.0;
  match axis {
    Axis::Horizontal => span
      .left(relative(from.share))
      .ml(from.offset)
      .right(relative(1.0 - to.share))
      .mr(-to.offset)
      .h(rail.thickness)
      .top(relative(0.5))
      .mt(-half),
    Axis::Vertical => span
      .bottom(relative(from.share))
      .mb(from.offset)
      .top(relative(1.0 - to.share))
      .mt(-to.offset)
      .w(rail.thickness)
      .left(relative(0.5))
      .ml(-half),
  }
}

/// A pill positioned on the rail.
///
/// The pill already carries its own size, so this only says where it stands:
/// its leading edge goes at `at` on the rail, and it is centred across the
/// rail. Positioning rather than sizing is what keeps a pill's own width out
/// of the rail's layout.
pub(crate) fn rail_pill<T: Styled>(axis: Axis, pill: T, at: RailPoint, cross: Pixels) -> T {
  let half = cross / 2.0;
  match axis {
    Axis::Horizontal => pill
      .absolute()
      .left(relative(at.share))
      .ml(at.offset)
      .top(relative(0.5))
      .mt(-half),
    Axis::Vertical => pill
      .absolute()
      .bottom(relative(at.share))
      .mb(at.offset)
      .left(relative(0.5))
      .ml(-half),
  }
}

/// Builds a preview from what the slider is pointing at.
type SliderPreviewBuilder = Box<dyn Fn(SliderPreview, &mut Window, &mut App) -> AnyElement>;

/// The slider's value, bounds and drag state.
pub struct SliderState {
  min: f32,
  max: f32,
  step: f32,
  value: SliderValue,
  percentage: std::ops::Range<f32>,
  /// Where the rail was laid out, for mapping pointer positions back to values.
  bounds: Bounds<Pixels>,
  /// Half a thumb's cross size: a thumb's centre travels that far in from
  /// either end of the rail, so this is where the travel range starts.
  travel_inset: Pixels,
  scale: SliderScale,
  active_thumb_start: bool,
  /// Whether a pointer is pressed on the slider: keeps the thumb expanded for
  /// the whole gesture, even when the pointer leaves the hover area mid-drag.
  dragging: bool,
  /// Where the primary track starts.
  origin: SliderOrigin,
  /// Draw a tick at every step.
  ticks: bool,
  /// Every n-th tick is drawn longer; `0` is treated as `1`.
  major_tick_ratio: u32,
  /// Whether dragging moves the value immediately. When false the value follows
  /// on release instead, and the drag is previewed separately.
  immediate: bool,
  /// The value a non-immediate drag is previewing, cleared when it commits.
  drag_value: Option<SliderValue>,
}

#[derive(IntoElement)]
pub struct Slider {
  id: ElementId,
  state: Entity<SliderState>,
  style: StyleRefinement,
  size: Size,
  disabled: bool,
  axis: Axis,
  preview: Option<SliderPreviewBuilder>,
  preview_trigger: SliderPreviewTrigger,
}
