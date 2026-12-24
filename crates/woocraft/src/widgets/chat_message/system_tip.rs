//! System tips shown among chat messages.
//!
//! A system tip is a non-message notice rendered as a labeled horizontal
//! divider. Plugins contribute tips through the composer: a tip attached to a
//! row renders ahead of that row, and replacing a row with a tip (for example
//! when a message was recalled) suppresses the row's normal layout.

use gpui::{AnyElement, App, IntoElement, ParentElement as _, SharedString, Styled as _};

use crate::{ActiveTheme as _, Divider, Size, v_flex};

/// A system notice displayed between chat messages.
///
/// The default renderer draws it as a horizontal [`Divider`] with the label
/// centered in the line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatMessageSystemTip {
  /// Text shown in the divider label.
  pub label: SharedString,
}

impl ChatMessageSystemTip {
  /// Creates a system tip with `label`.
  pub fn new(label: impl Into<SharedString>) -> Self {
    Self {
      label: label.into(),
    }
  }
}

impl From<SharedString> for ChatMessageSystemTip {
  fn from(label: SharedString) -> Self {
    Self { label }
  }
}

impl From<&str> for ChatMessageSystemTip {
  fn from(label: &str) -> Self {
    Self::new(label)
  }
}

impl From<String> for ChatMessageSystemTip {
  fn from(label: String) -> Self {
    Self::new(label)
  }
}

/// Renders a system tip as a full-width labeled divider aligned with the
/// message rows' horizontal padding.
pub(crate) fn render_system_tip(tip: &ChatMessageSystemTip, size: Size, cx: &App) -> AnyElement {
  let theme = cx.theme();
  v_flex()
    .w_full()
    .flex_shrink_0()
    .px(size.container_px())
    .py(theme.spacing.xs)
    .child(
      Divider::horizontal()
        .label(tip.label.clone())
        .label_opacity(0.6),
    )
    .into_any_element()
}
