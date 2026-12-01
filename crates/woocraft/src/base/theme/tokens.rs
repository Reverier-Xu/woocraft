pub mod opacity {
  /// How far a disabled control is dimmed.
  pub const DISABLED: f32 = 0.6;
}

/// The fractions a *filled* state steps by, as a fraction of the gap between
/// the colour and the surface it sits on.
///
/// A filled control knows its surface, so a hover or a press moves the colour a
/// fixed fraction of the way toward (or away from) it — the same amount of
/// movement in either mode.
///
/// A *flat* control does not know its backdrop — it may be painted on the page,
/// a card, a toolbar or a tinted header — so it paints a translucent layer from
/// [`super::InteractionStates`] instead. These steps are not used for those.
pub mod step {
  /// A hover step back toward the surface.
  pub const TOWARD: f64 = 0.12;
  /// A press: twice the hover step, back toward the surface.
  pub const PRESSED: f64 = TOWARD * 2.0;
  /// A state that reads as *stronger*: the same fraction of the gap, taken away
  /// from the surface instead of toward it.
  pub const AWAY: f64 = 0.12;
}

pub mod duration {
  use std::time::Duration;

  pub const SPINNER: Duration = Duration::from_millis(800);
  pub const SWITCH_TOGGLE: Duration = Duration::from_millis(150);
  pub const NOTIFICATION_DEFAULT: Duration = Duration::from_secs(5);
  pub const ANIMATION_FRAME: Duration = Duration::from_millis(33);

  /// Checkbox indicator fade/color transition.
  pub const CHECKBOX_TOGGLE: Duration = Duration::from_millis(150);
  /// Radio indicator fill/border color transition.
  pub const RADIO_TOGGLE: Duration = Duration::from_millis(150);
  /// Slider/switch thumb grow and brighten on hover.
  pub const THUMB_HOVER: Duration = Duration::from_millis(150);
  /// Dialog backdrop fade + panel rise on open.
  pub const DIALOG_ENTER: Duration = Duration::from_millis(180);
  /// Popover content fade + slide on open.
  pub const POPOVER_ENTER: Duration = Duration::from_millis(120);
  /// Tooltip fade-in when shown.
  pub const TOOLTIP_ENTER: Duration = Duration::from_millis(100);
  /// Notification item slide-in on push.
  pub const NOTIFICATION_ENTER: Duration = Duration::from_millis(200);
  /// Notification item fade-out and collapse on close.
  pub const NOTIFICATION_EXIT: Duration = Duration::from_millis(160);
}
