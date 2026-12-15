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

#[derive(Clone)]
struct DragThumb((EntityId, bool));

impl Render for DragThumb {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    Empty
  }
}

/// Numeric value: one thumb, or two kept in order (`start <= end`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SliderValue {
  /// One thumb.
  Single(f32),
  /// Two thumbs, kept in order.
  Range(f32, f32),
}

impl Default for SliderValue {
  fn default() -> Self {
    Self::Single(0.0)
  }
}

impl From<f32> for SliderValue {
  fn from(value: f32) -> Self {
    Self::Single(value)
  }
}

impl From<(f32, f32)> for SliderValue {
  fn from(value: (f32, f32)) -> Self {
    Self::Range(value.0, value.1)
  }
}

impl SliderValue {
  pub fn is_range(&self) -> bool {
    matches!(self, Self::Range(_, _))
  }

  pub fn start(&self) -> f32 {
    match self {
      Self::Single(value) => *value,
      Self::Range(start, _) => *start,
    }
  }

  pub fn end(&self) -> f32 {
    match self {
      Self::Single(value) => *value,
      Self::Range(_, end) => *end,
    }
  }

  fn set_start(&mut self, value: f32) {
    match self {
      Self::Single(current) => *current = value,
      Self::Range(_, end) => *self = Self::Range(value.min(*end), *end),
    }
  }

  fn set_end(&mut self, value: f32) {
    match self {
      Self::Single(current) => *current = value,
      Self::Range(start, _) => *self = Self::Range(*start, value.max(*start)),
    }
  }
}

/// Linear values are evenly spaced across the track, logarithmic ones
/// exponentially (for audio and other exponential data; needs `min > 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SliderScale {
  /// Evenly spaced. Default.
  #[default]
  Linear,
  /// Exponential spacing (min must be > 0).
  Logarithmic,
}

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

#[derive(Clone)]
/// What a drag reports.
pub enum SliderEvent {
  /// The value moved: an immediate drag, or a programmatic
  /// [`SliderState::set_value`].
  Change(SliderValue),
  /// A non-immediate drag is in progress; render the pending thumb from
  /// [`SliderState::drag_value`]. The value itself is unchanged until release.
  Preview(SliderValue),
  /// A non-immediate drag ended; the value is now the previewed one.
  Commit(SliderValue),
}

/// Where the primary track starts: the fill runs from here to the thumb.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderOrigin {
  /// The fill grows from the minimum.
  #[default]
  Start,
  /// The fill grows from the middle of the track.
  Middle,
  /// The fill grows from the maximum.
  End,
}

impl SliderOrigin {
  /// The origin as a percentage of the track.
  fn percentage(self) -> f32 {
    match self {
      Self::Start => 0.0,
      Self::Middle => 0.5,
      Self::End => 1.0,
    }
  }
}

/// What shows a slider's preview.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SliderPreviewTrigger {
  /// Hovering anywhere on the rail (default), so the preview follows the
  /// pointer.
  #[default]
  Rail,
  /// Only hovering a thumb, or dragging one.
  Thumb,
}

/// What a preview is asked to show.
///
/// It describes one point of the slider: the value under the pointer while the
/// rail is hovered, a thumb's own value while it is hovered, or the value a
/// gesture is moving — the pending one of a deferred drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliderPreview {
  /// The value at the previewed position, snapped and clamped.
  pub value: f32,
  /// Where that value sits, as a fraction of the travel range.
  pub percentage: f32,
  /// Whether a drag rather than a hover is showing the preview.
  pub dragging: bool,
}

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

impl Default for SliderState {
  fn default() -> Self {
    Self::new()
  }
}

impl SliderState {
  /// Create a new slider with default range (0-100), step 1, and linear scale.
  pub fn new() -> Self {
    let mut this = Self {
      min: 0.0,
      max: 100.0,
      step: 1.0,
      value: SliderValue::default(),
      percentage: 0.0..0.0,
      bounds: Bounds::default(),
      travel_inset: px(0.),
      scale: SliderScale::Linear,
      active_thumb_start: false,
      dragging: false,
      origin: SliderOrigin::default(),
      ticks: false,
      major_tick_ratio: DEFAULT_MAJOR_TICK_RATIO,
      immediate: true,
      drag_value: None,
    };
    this.sync_percentage();
    this
  }

  /// The minimum value (default `0.0`); must be `> 0` on a logarithmic scale.
  pub fn min(mut self, min: f32) -> Self {
    self.min = min;
    self.sync_percentage();
    self
  }

  /// The maximum value (default `100.0`); must be greater than [`Self::min`].
  pub fn max(mut self, max: f32) -> Self {
    self.max = max;
    self.sync_percentage();
    self
  }

  /// The quantum the value snaps to (default `1.0`).
  pub fn step(mut self, step: f32) -> Self {
    self.step = step.max(0.000_001);
    self
  }

  /// Linear (default) or logarithmic spacing.
  pub fn scale(mut self, scale: SliderScale) -> Self {
    if matches!(scale, SliderScale::Logarithmic) {
      assert!(self.min > 0.0, "min must be > 0 for logarithmic slider");
      assert!(
        self.max > self.min,
        "max must be > min for logarithmic slider"
      );
    }
    self.scale = scale;
    self.sync_percentage();
    self
  }

  pub fn default_value(mut self, value: impl Into<SliderValue>) -> Self {
    self.value = value.into();
    self.sync_percentage();
    self
  }

  pub fn set_value(&mut self, value: impl Into<SliderValue>, cx: &mut Context<Self>) {
    self.value = self.snap_and_clamp(value.into());
    self.sync_percentage();
    cx.emit(SliderEvent::Change(self.value));
    cx.notify();
  }

  pub fn value(&self) -> SliderValue {
    self.value
  }

  /// The value a non-immediate drag is previewing, if one is in progress.
  pub fn drag_value(&self) -> Option<SliderValue> {
    self.drag_value
  }

  /// Where the primary track starts (default [`SliderOrigin::Start`]).
  pub fn with_origin(mut self, origin: SliderOrigin) -> Self {
    self.origin = origin;
    self
  }

  pub fn set_origin(&mut self, origin: SliderOrigin, cx: &mut Context<Self>) {
    if self.origin != origin {
      self.origin = origin;
      cx.notify();
    }
  }

  /// Draw a tick at every step, every `major_tick_ratio`-th one longer.
  pub fn with_ticks(mut self, ticks: bool) -> Self {
    self.ticks = ticks;
    self
  }

  /// How many ticks apart the long ones are; `0` is treated as `1`.
  pub fn with_major_tick_ratio(mut self, ratio: u32) -> Self {
    self.major_tick_ratio = ratio.max(1);
    self
  }

  pub fn set_ticks(&mut self, ticks: bool, cx: &mut Context<Self>) {
    if self.ticks != ticks {
      self.ticks = ticks;
      cx.notify();
    }
  }

  /// Whether a drag moves the value immediately (default) or only on release,
  /// with the dragged value previewed and [`SliderEvent::Preview`] emitted
  /// until [`SliderEvent::Commit`] on release.
  pub fn with_immediate(mut self, immediate: bool) -> Self {
    self.immediate = immediate;
    self
  }

  pub fn set_immediate(&mut self, immediate: bool, cx: &mut Context<Self>) {
    if self.immediate != immediate {
      self.immediate = immediate;
      if immediate {
        self.drag_value = None;
      }
      cx.notify();
    }
  }

  /// The origin as a percentage of the track.
  fn origin_percentage(&self) -> f32 {
    self.origin.percentage()
  }

  fn sync_percentage(&mut self) {
    match self.value {
      SliderValue::Single(value) => {
        let p = self.value_to_percentage(value.clamp(self.min, self.max));
        self.percentage = 0.0..p;
      }
      SliderValue::Range(start, end) => {
        let start = start.clamp(self.min, self.max);
        let end = end.clamp(self.min, self.max);
        self.percentage = self.value_to_percentage(start)..self.value_to_percentage(end);
      }
    }
  }

  /// Records where the rail was laid out, for mapping pointer positions back to
  /// values and for placing the pieces of the rail.
  ///
  /// The rail is drawn from the previous frame's bounds: every position on it
  /// is an absolute pixel offset, so the first frame has no rail and the next
  /// one does. Nothing asks for that extra frame, which is fine — it arrives on
  /// the next paint of the same control, and a slider that has just appeared is
  /// not being dragged.
  fn set_geometry(&mut self, bounds: Bounds<Pixels>, travel_inset: Pixels) {
    self.bounds = bounds;
    self.travel_inset = travel_inset;
  }

  /// The travel range's length along `axis`; zero before the first layout.
  fn travel_length(&self, axis: Axis) -> Pixels {
    let total = match axis {
      Axis::Horizontal => self.bounds.size.width,
      Axis::Vertical => self.bounds.size.height,
    };
    (total - self.travel_inset * 2.0).max(px(0.))
  }

  /// The percentage under a pointer position, or `None` with no geometry yet.
  fn percentage_at(&self, axis: Axis, position: gpui::Point<Pixels>) -> Option<f32> {
    let length = self.travel_length(axis);
    if length <= px(0.) {
      return None;
    }

    let offset = match axis {
      Axis::Horizontal => (position.x - self.bounds.origin.x) - self.travel_inset,
      Axis::Vertical => (self.bounds.bottom() - self.travel_inset) - position.y,
    };
    Some((offset / length).clamp(0.0, 1.0))
  }

  fn snap_and_clamp(&self, value: SliderValue) -> SliderValue {
    let snap = |mut raw: f32| {
      raw = raw.clamp(self.min, self.max);
      if self.step > 0.0 {
        let steps = ((raw - self.min) / self.step).round();
        raw = self.min + steps * self.step;
      }
      raw.clamp(self.min, self.max)
    };

    match value {
      SliderValue::Single(value) => SliderValue::Single(snap(value)),
      SliderValue::Range(start, end) => {
        let start = snap(start);
        let end = snap(end).max(start);
        SliderValue::Range(start, end)
      }
    }
  }

  fn percentage_to_value(&self, percentage: f32) -> f32 {
    match self.scale {
      SliderScale::Linear => self.min + (self.max - self.min) * percentage,
      SliderScale::Logarithmic => {
        let base = self.max / self.min;
        (base.powf(percentage) * self.min).clamp(self.min, self.max)
      }
    }
  }

  fn value_to_percentage(&self, value: f32) -> f32 {
    match self.scale {
      SliderScale::Linear => {
        let range = self.max - self.min;
        if range <= 0.0 {
          0.0
        } else {
          ((value - self.min) / range).clamp(0.0, 1.0)
        }
      }
      SliderScale::Logarithmic => {
        let base = self.max / self.min;
        (value / self.min).log(base).clamp(0.0, 1.0)
      }
    }
  }

  fn choose_active_thumb(&mut self, axis: Axis, position: gpui::Point<Pixels>) {
    if !self.value.is_range() {
      self.active_thumb_start = false;
      return;
    }

    let Some(percentage) = self.percentage_at(axis, position) else {
      self.active_thumb_start = false;
      return;
    };

    // Which thumb the gesture grabs is a question about the middle of the
    // range, so it is answered in percentages.
    let center = (self.percentage.start + self.percentage.end) * 0.5;
    self.active_thumb_start = percentage < center;
  }

  fn update_by_position(
    &mut self, axis: Axis, position: gpui::Point<Pixels>, is_start: bool, cx: &mut Context<Self>,
  ) {
    // A gesture on a pill carries its own end, so record it: otherwise the flag
    // still names the end the previous gesture moved.
    self.active_thumb_start = is_start;

    let Some(raw_percentage) = self.percentage_at(axis, position) else {
      return;
    };
    let percentage = if is_start {
      raw_percentage.clamp(0.0, self.percentage.end)
    } else {
      raw_percentage.clamp(self.percentage.start, 1.0)
    };

    let value = self.percentage_to_value(percentage);
    let value = match self.snap_and_clamp(SliderValue::Single(value)) {
      SliderValue::Single(v) => v,
      SliderValue::Range(..) => value,
    };

    if self.immediate {
      let old_value = self.value;
      if is_start {
        self.value.set_start(value);
      } else {
        self.value.set_end(value);
      }
      self.value = self.snap_and_clamp(self.value);
      self.sync_percentage();
      if self.value != old_value {
        cx.emit(SliderEvent::Change(self.value));
        cx.notify();
      }
      return;
    }

    // Non-immediate: the drag previews a value and the committed one follows on
    // release, so a host slow to apply a value does not fight the pointer.
    let mut preview = self.drag_value.unwrap_or(self.value);
    if is_start {
      preview.set_start(value);
    } else {
      preview.set_end(value);
    }
    let preview = self.snap_and_clamp(preview);
    if self.drag_value != Some(preview) {
      self.drag_value = Some(preview);
      cx.emit(SliderEvent::Preview(preview));
      cx.notify();
    }
  }

  /// The snapped value a fraction of the travel range stands for.
  fn value_at(&self, percentage: f32) -> f32 {
    let raw = self.percentage_to_value(percentage);
    match self.snap_and_clamp(SliderValue::Single(raw)) {
      SliderValue::Single(value) => value,
      SliderValue::Range(..) => raw,
    }
  }

  /// The snapped value the pointer at `position` names, or `None` with no
  /// geometry yet. Snapping here is what keeps a pointer that moves inside one
  /// step from re-rendering.
  fn value_at_position(&self, axis: Axis, position: gpui::Point<Pixels>) -> Option<f32> {
    self
      .percentage_at(axis, position)
      .map(|percentage| self.value_at(percentage))
  }

  /// Where a fraction of the travel range stands along the axis, in the track's
  /// own coordinates: the cross position is the track's edge, which is what an
  /// anchor on the rail is anchored to.
  fn thumb_offset(&self, axis: Axis, percentage: f32) -> Pixels {
    let travelled = self.travel_length(axis) * percentage;
    match axis {
      Axis::Horizontal => self.travel_inset + travelled,
      Axis::Vertical => self.bounds.size.height - self.travel_inset - travelled,
    }
  }

  /// What a preview should show right now: a drag always previews, a hover does
  /// what the trigger allows.
  fn preview(&self, trigger: SliderPreviewTrigger, hover: &PreviewHover) -> Option<SliderPreview> {
    if self.dragging {
      // A deferred drag has not moved the value yet, so its pending value is
      // the one under the pointer; an immediate drag has already moved it.
      let start = self.value.is_range() && self.active_thumb_start;
      let (value, percentage) = match self.drag_value {
        Some(pending) if start => (pending.start(), self.value_to_percentage(pending.start())),
        Some(pending) => (pending.end(), self.value_to_percentage(pending.end())),
        None if start => (self.value.start(), self.percentage.start),
        None => (self.value.end(), self.percentage.end),
      };
      return Some(SliderPreview {
        value,
        percentage,
        dragging: true,
      });
    }

    match trigger {
      // Anywhere on the rail: the value the pointer names.
      SliderPreviewTrigger::Rail => hover.value.map(|value| SliderPreview {
        value,
        percentage: self.value_to_percentage(value),
        dragging: false,
      }),
      // Only a thumb, and then its own value rather than the pointer's.
      SliderPreviewTrigger::Thumb => {
        let (value, percentage) = match hover.thumb? {
          ThumbKind::RangeStart => (self.value.start(), self.percentage.start),
          ThumbKind::Value => (self.value.end(), self.percentage.end),
          ThumbKind::Pending => return None,
        };
        Some(SliderPreview {
          value,
          percentage,
          dragging: false,
        })
      }
    }
  }

  /// Ends a drag gesture, committing the preview in non-immediate mode.
  fn end_drag(&mut self, cx: &mut Context<Self>) {
    if !self.dragging {
      return;
    }
    self.dragging = false;
    if let Some(preview) = self.drag_value.take() {
      self.value = preview;
      self.sync_percentage();
      cx.emit(SliderEvent::Commit(self.value));
    }
    cx.notify();
  }
}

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
enum TrackSegment {
  /// Nothing fills it: the rail's own recess colour.
  Track,
  /// From the origin to the committed thumb.
  Primary,
  /// From the committed thumb to the thumb a deferred drag previews.
  Warning,
}

/// Where the pointer stands for a preview.
///
/// This is keyed window state rather than slider state: a slider that stops
/// rendering — a floating bar that hides itself — forgets a hover it can no
/// longer see, instead of resurrecting a stale preview when it comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct PreviewHover {
  /// The snapped value under the pointer over the rail.
  value: Option<f32>,
  /// The thumb pill the pointer is over.
  thumb: Option<ThumbKind>,
}

impl PreviewHover {
  /// Records the value under the pointer; returns whether a preview would now
  /// show another value.
  fn set_value(&mut self, value: Option<f32>) -> bool {
    if self.value == value {
      return false;
    }
    self.value = value;
    true
  }

  /// Records the thumb pill under the pointer; returns whether it changed.
  fn set_thumb(&mut self, thumb: Option<ThumbKind>) -> bool {
    if self.thumb == thumb {
      return false;
    }
    self.thumb = thumb;
    true
  }
}

/// Which thumb of the slider one pill is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ThumbKind {
  /// The low end of a range.
  RangeStart,
  /// The committed value.
  Value,
  /// The value a non-immediate drag is previewing.
  Pending,
}

/// One painted stretch of the rail, as fractions of the travel range.
///
/// The pieces are contiguous: each one starts where the previous ended, so they
/// tile the range exactly.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RailSpan {
  from: f32,
  to: f32,
  kind: TrackSegment,
}

/// Every length the rail derives from the thumb, resolved once per frame.
///
/// The rail's own geometry, resolved once per frame.
///
/// Every position on the rail comes from here, so a piece never has to agree
/// with its neighbours: it is pinned by distance, not sized.
#[derive(Clone, Copy, Debug)]
struct RailGeometry {
  /// The travel range's length along the rail, as of the last layout.
  travel: Pixels,
  /// The clear space a pill takes on each side: its own overhang plus the gap.
  clearance: Pixels,
  /// The rail's own length, edges included.
  length: Pixels,
  /// The distance from the rail's edge to where a thumb's centre stops.
  inset: Pixels,
}

impl RailGeometry {
  /// The geometry of a rail `travel` long, with the given pill clearance.
  ///
  /// The travel range is inset by exactly the clearance on each side, so a
  /// thumb at 0% or 100% has its own edge flush with the rail's and the track
  /// reaches both edges of the component.
  fn new(travel: Pixels, clearance: Pixels) -> Self {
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
  fn span_extent(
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
}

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

impl RailGeometry {
  /// The painted position of a share along the travel range.
  ///
  /// Spans are pinned between two of these, so a span's end sits exactly where
  /// its neighbour starts. Rounding each span's own width instead leaves the
  /// accumulated error at the end of the row, which reads as a gap between the
  /// track and the trailing stub.
  fn boundary(self, share: f32) -> Pixels {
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
fn rail_spans(origin: f32, actual: f32, drag: Option<f32>) -> Vec<RailSpan> {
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
  /// The rail's own length, from its leading edge to its trailing one.
  pub(crate) length: Pixels,
  /// The rail's thickness across the axis it runs along.
  pub(crate) thickness: Rems,
  /// The corner radius of the rail's own ends.
  pub(crate) radius: Rems,
  /// The selector the rail's spans are recorded under, for tests.
  pub(crate) debug: &'static str,
}

/// One span of the track, pinned between two positions on the rail.
///
/// `from` and `to` are distances from the rail's leading edge. Setting both
/// ends means the span stretches to whatever the rail turns out to be: no span
/// carries a width, and none of them depend on the ones beside it. The
/// positions are rounded by the caller, so neighbours meet exactly.
///
/// `caps` says which ends are the rail's own ends: those are rounded, and only
/// those. A span in the middle meets its neighbours squarely.
pub(crate) fn rail_span(
  axis: Axis, from: Pixels, to: Pixels, rail: RailShape, color: Hsla, caps: (bool, bool),
) -> Div {
  let RailShape {
    length,
    thickness,
    radius,
    debug,
  } = rail;
  let half = thickness / 2.0;
  let span = div()
    .absolute()
    .bg(color)
    .debug_selector(move || debug.into());
  let span = match (caps, matches!(axis, Axis::Horizontal)) {
    ((true, true), true) => span.rounded_l(radius).rounded_r(radius),
    ((true, false), true) => span.rounded_l(radius),
    ((false, true), true) => span.rounded_r(radius),
    ((true, true), false) => span.rounded_b(radius).rounded_t(radius),
    ((true, false), false) => span.rounded_b(radius),
    ((false, true), false) => span.rounded_t(radius),
    _ => span,
  };
  match axis {
    Axis::Horizontal => span
      .left(from)
      .right(length - to)
      .h(thickness)
      .top(relative(0.5))
      .mt(-half),
    Axis::Vertical => span
      .bottom(from)
      .top(length - to)
      .w(thickness)
      .left(relative(0.5))
      .ml(-half),
  }
}

/// A pill positioned on the rail.
///
/// The pill already carries its own size, so this only says where it stands:
/// its leading edge goes `at` from the rail's start, and it is centred across
/// the rail. Positioning rather than sizing is what keeps a pill's own width
/// out of the rail's layout.
pub(crate) fn rail_pill<T: Styled>(axis: Axis, pill: T, at: Pixels, cross: Pixels) -> T {
  let half = cross / 2.0;
  match axis {
    Axis::Horizontal => pill.absolute().left(at).top(relative(0.5)).mt(-half),
    Axis::Vertical => pill.absolute().bottom(at).left(relative(0.5)).ml(-half),
  }
}

/// The track positions of the ticks, as `(percentage, is_major)`.
///
/// Above [`MAX_TICKS`] marks only the long ones are drawn, and above that none
/// at all: a slider is a control, not a ruler.
fn tick_positions(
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

impl EventEmitter<SliderEvent> for SliderState {}

/// Builds a preview from what the slider is pointing at.
type SliderPreviewBuilder = Box<dyn Fn(SliderPreview, &mut Window, &mut App) -> AnyElement>;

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
    // the surface so the filled part stays the strong one.
    let track = crate::fill_track_color(cx.theme(), primary);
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

#[cfg(test)]
mod tests {
  use gpui::{Modifiers, Render, TestAppContext, Window};

  use super::*;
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
}

#[cfg(test)]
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

#[cfg(test)]
mod rail_rendering {
  use gpui::{Modifiers, TestAppContext, point, px};

  use super::*;
  use crate::Theme;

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

#[cfg(test)]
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

#[cfg(test)]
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
