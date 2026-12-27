//! The slider's value and configuration types: the value shape, scale, events,
//! origin, preview trigger and preview payload.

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

  pub(super) fn set_start(&mut self, value: f32) {
    match self {
      Self::Single(current) => *current = value,
      Self::Range(_, end) => *self = Self::Range(value.min(*end), *end),
    }
  }

  pub(super) fn set_end(&mut self, value: f32) {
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

#[derive(Clone)]
/// What a drag reports.
pub enum SliderEvent {
  /// The value moved: an immediate drag, or a programmatic
  /// [`crate::SliderState::set_value`].
  Change(SliderValue),
  /// A non-immediate drag is in progress; render the pending thumb from
  /// [`crate::SliderState::drag_value`]. The value is unchanged until release.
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
  pub(super) fn percentage(self) -> f32 {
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
