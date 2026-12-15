//! Input bookkeeping: the drag handle, the hover state that drives a preview,
//! and which thumb of a range slider a pill is.

use super::*;

#[derive(Clone)]
pub(super) struct DragThumb(pub(super) (EntityId, bool));

impl Render for DragThumb {
  fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
    Empty
  }
}

/// Where the pointer stands for a preview.
///
/// This is keyed window state rather than slider state: a slider that stops
/// rendering — a floating bar that hides itself — forgets a hover it can no
/// longer see, instead of resurrecting a stale preview when it comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct PreviewHover {
  /// The snapped value under the pointer over the rail.
  pub(super) value: Option<f32>,
  /// The thumb pill the pointer is over.
  pub(super) thumb: Option<ThumbKind>,
}

impl PreviewHover {
  /// Records the value under the pointer; returns whether a preview would now
  /// show another value.
  pub(super) fn set_value(&mut self, value: Option<f32>) -> bool {
    if self.value == value {
      return false;
    }
    self.value = value;
    true
  }

  /// Records the thumb pill under the pointer; returns whether it changed.
  pub(super) fn set_thumb(&mut self, thumb: Option<ThumbKind>) -> bool {
    if self.thumb == thumb {
      return false;
    }
    self.thumb = thumb;
    true
  }
}

/// Which thumb of the slider one pill is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ThumbKind {
  /// The low end of a range.
  RangeStart,
  /// The committed value.
  Value,
  /// The value a non-immediate drag is previewing.
  Pending,
}
