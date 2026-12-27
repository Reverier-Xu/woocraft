//! `SliderState`: the value, bounds, scale and drag state, and every operation
//! that reads or moves a value along the rail.

use super::{
  input::{PreviewHover, ThumbKind},
  *,
};

impl Default for SliderState {
  fn default() -> Self {
    Self::new()
  }
}

impl SliderState {
  /// Create a new slider with default range (0-100), step 1, and linear scale.
  pub fn new() -> Self {
    Self {
      requested_bounds: (0.0, 100.0),
      requested_value: SliderValue::default(),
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
    }
  }

  /// Set both bounds together. Reversed or non-finite intervals are ignored.
  pub fn range(mut self, min: f32, max: f32) -> Self {
    if min.is_finite() && max.is_finite() && min <= max {
      self.requested_bounds = (min, max);
      self.min = min;
      self.max = max;
      self.normalize_value();
    }
    self
  }

  /// The minimum value (default `0.0`). May be set before or after the maximum.
  pub fn min(mut self, min: f32) -> Self {
    if min.is_finite() {
      self.requested_bounds.0 = min;
      self.min = min;
      self.max = self.requested_bounds.1.max(min);
      self.normalize_value();
    }
    self
  }

  /// The maximum value (default `100.0`). May be set before or after the
  /// minimum.
  pub fn max(mut self, max: f32) -> Self {
    if max.is_finite() {
      self.requested_bounds.1 = max;
      self.min = self.requested_bounds.0.min(max);
      self.max = max;
      self.normalize_value();
    }
    self
  }

  /// The quantum the value snaps to (default `1.0`, minimum `0.000001`).
  pub fn step(mut self, step: f32) -> Self {
    if step.is_finite() {
      self.step = step.max(0.000_001);
      self.normalize_value();
    }
    self
  }

  /// Linear (default) or logarithmic spacing. Logarithmic spacing falls back
  /// to linear until the minimum is positive and strictly below the maximum.
  pub fn scale(mut self, scale: SliderScale) -> Self {
    self.scale = scale;
    self.sync_percentage();
    self
  }

  /// Request an initial value. [`Self::value`] always returns the snapped,
  /// bounded result, independent of the order of the builder calls.
  pub fn default_value(mut self, value: impl Into<SliderValue>) -> Self {
    self.request_value(value.into());
    self
  }

  /// Snap and clamp a value and emit the committed result. Non-finite
  /// requests are ignored without emitting an event.
  pub fn set_value(&mut self, value: impl Into<SliderValue>, cx: &mut Context<Self>) {
    if self.request_value(value.into()) {
      cx.emit(SliderEvent::Change(self.value));
      cx.notify();
    }
  }

  fn request_value(&mut self, value: SliderValue) -> bool {
    if !value.start().is_finite() || !value.end().is_finite() {
      return false;
    }
    self.requested_value = value;
    self.normalize_value();
    true
  }

  fn normalize_value(&mut self) {
    self.value = self.snap_and_clamp(self.requested_value);
    self.sync_percentage();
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
  pub(super) fn origin_percentage(&self) -> f32 {
    self.origin.percentage()
  }

  fn sync_percentage(&mut self) {
    let start = match self.value {
      SliderValue::Single(_) => 0.0,
      SliderValue::Range(start, _) => self.value_to_percentage(start),
    };
    self.percentage = start..self.value_to_percentage(self.value.end());
  }

  /// Records where the rail was laid out, for mapping pointer positions back to
  /// values, anchoring previews, and computing the pixel widths of the linear
  /// rail layout.
  ///
  /// The first frame has no measured width and draws no rail; prepaint sets
  /// these bounds and requests one more frame when they change.
  pub(super) fn set_geometry(&mut self, bounds: Bounds<Pixels>, travel_inset: Pixels) {
    self.bounds = bounds;
    self.travel_inset = travel_inset;
  }

  /// The travel range's length along `axis`; zero before the first layout.
  pub(super) fn travel_length(&self, axis: Axis) -> Pixels {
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
    let snap = |raw: f32| {
      let raw = raw.clamp(self.min, self.max);
      let steps = (raw - self.min) / self.step;
      let snapped = self.min + steps.round() * self.step;
      // Widen before f32 loses sub-step precision, or on overflow. Keep
      // ordinary fractional steps in f32 so 20 steps of 0.05 from -1 land on
      // zero.
      if steps < 1.0 / f32::EPSILON && snapped.is_finite() {
        return snapped.clamp(self.min, self.max);
      }
      let min = f64::from(self.min);
      let step = f64::from(self.step);
      let steps = (f64::from(raw) - min) / step;
      if steps >= 1.0 / f64::EPSILON {
        return raw;
      }
      ((min + steps.round() * step) as f32).clamp(self.min, self.max)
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

  fn logarithmic(&self) -> bool {
    self.scale == SliderScale::Logarithmic && self.min > 0.0 && self.max > self.min
  }

  fn percentage_to_value(&self, percentage: f32) -> f32 {
    // The quotient of two positive finite f32 bounds can overflow f32.
    let (min, max, p) = (
      f64::from(self.min),
      f64::from(self.max),
      f64::from(percentage),
    );
    let value = if self.logarithmic() {
      min * (max / min).powf(p)
    } else {
      min * (1.0 - p) + max * p
    };
    (value as f32).clamp(self.min, self.max)
  }

  pub(super) fn value_to_percentage(&self, value: f32) -> f32 {
    if self.max == self.min {
      return 0.0;
    }
    let (min, max, value) = (f64::from(self.min), f64::from(self.max), f64::from(value));
    let percentage = if self.logarithmic() {
      (value / min).log(max / min)
    } else {
      (value - min) / (max - min)
    };
    percentage.clamp(0.0, 1.0) as f32
  }

  pub(super) fn choose_active_thumb(&mut self, axis: Axis, position: gpui::Point<Pixels>) {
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

  pub(super) fn update_by_position(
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
      self.requested_value = self.value;
      self.normalize_value();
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
  pub(super) fn value_at_position(&self, axis: Axis, position: gpui::Point<Pixels>) -> Option<f32> {
    self
      .percentage_at(axis, position)
      .map(|percentage| self.value_at(percentage))
  }

  /// Where a fraction of the travel range stands along the axis, in the track's
  /// own coordinates: the cross position is the track's edge, which is what an
  /// anchor on the rail is anchored to.
  pub(super) fn thumb_offset(&self, axis: Axis, percentage: f32) -> Pixels {
    let travelled = self.travel_length(axis) * percentage;
    match axis {
      Axis::Horizontal => self.travel_inset + travelled,
      Axis::Vertical => self.bounds.size.height - self.travel_inset - travelled,
    }
  }

  /// What a preview should show right now: a drag always previews, a hover does
  /// what the trigger allows.
  pub(super) fn preview(
    &self, trigger: SliderPreviewTrigger, hover: &PreviewHover,
  ) -> Option<SliderPreview> {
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
  pub(super) fn end_drag(&mut self, cx: &mut Context<Self>) {
    if !self.dragging {
      return;
    }
    self.dragging = false;
    if let Some(preview) = self.drag_value.take() {
      self.requested_value = preview;
      self.value = preview;
      self.sync_percentage();
      cx.emit(SliderEvent::Commit(self.value));
    }
    cx.notify();
  }
}

impl EventEmitter<SliderEvent> for SliderState {}
