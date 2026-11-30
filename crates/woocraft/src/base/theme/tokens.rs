pub mod opacity {
  pub const DISABLED: f32 = 0.6;

  pub mod overlay {
    /// Hover wash for a control that has to adapt to an unknown backdrop.
    ///
    /// The palette itself carries no alpha: every color that sits on a known
    /// surface is solved for a contrast ratio instead, because compositing a
    /// translucent color is linear in luminance and therefore means different
    /// things on a light and a dark page. A hovered ghost button is the one
    /// case a ratio cannot answer — it may be painted on the page, on a card,
    /// or on a toolbar, so the color has to be a wash over whatever is under
    /// it. These two are that exception, and they are the same fraction in both
    /// modes so the wash at least keeps its weight.
    pub const HOVER: f32 = 0.05;
    pub const ACTIVE: f32 = 0.1;
  }
}

/// The fractions a state steps by, as a fraction of the gap between the color
/// and the surface it sits on.
///
/// Steps in tone, not in alpha: a hover or a press moves the color a fixed
/// fraction of the way toward (or away from) its surface, which is the same
/// amount of movement in either mode. The alpha it replaces was a fraction of
/// the *colour*, so the same number read as a faint shift on a light page and a
/// strong one on a dark page.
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
