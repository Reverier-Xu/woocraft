use gpui::Rems;
use serde::{Deserialize, Serialize};

use super::rems_serde;

/// Opacity multipliers for de-emphasised states.
///
/// A *factor* to multiply a colour's existing alpha by, not a replacement
/// alpha: a colour that is already translucent keeps being translucent, so a
/// disabled flat control that never painted a border still does not grow one.
pub mod opacity {
  /// How far a disabled control is dimmed.
  pub const DISABLED: f32 = 0.6;
  /// A control that is present but quiet — a muted mark, a de-emphasised icon.
  pub const QUIET: f32 = 0.8;
  /// A faint wash — a ghost button, a placeholder track.
  pub const FAINT: f32 = 0.4;
}

/// Device-pixel border widths.
///
/// Borders are the one length kept in pixels rather than `rem` (see
/// `base/style.rs`): a hairline has to stay one device pixel to remain crisp,
/// whatever the root font size.
pub mod border {
  /// The standard 1px hairline every bordered control uses.
  pub const HAIRLINE: f32 = 1.0;
  /// A 2px emphasis border (a focus ring fallback, a drag border).
  pub const THICK: f32 = 2.0;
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

/// The spacing scale, as named `rem` steps.
///
/// This is the single home for the design system's layout spacing, so the
/// follow-up metric migration can replace the raw `rems(0.25)` / `rems(1.5)` /
/// `rems(6.)` literals scattered across widgets with these names. Every value
/// is a `rem` and therefore scales with the window root font size.
///
/// The steps are not a linear progression: `2xs..md` are the fine grid a
/// control's internal padding and gaps live on, `lg..3xl` are the coarse grid
/// between components, and `6xl` is the one large well a top-level layout
/// (notification, tree guide) reserves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThemeSpacing {
  /// `0.25rem` — the fine grid (container padding, hairline gaps).
  #[serde(with = "rems_serde")]
  pub x2s: Rems,
  /// `0.5rem` — a small gap or inset.
  #[serde(with = "rems_serde")]
  pub xs: Rems,
  /// `0.75rem` — a component-to-component gap.
  #[serde(with = "rems_serde")]
  pub sm: Rems,
  /// `1rem` — the base step, one line of breathing room.
  #[serde(with = "rems_serde")]
  pub md: Rems,
  /// `1.5rem` — a paragraph or section gap.
  #[serde(with = "rems_serde")]
  pub lg: Rems,
  /// `2rem` — a top-level margin.
  #[serde(with = "rems_serde")]
  pub xl: Rems,
  /// `2.5rem` — a large margin.
  #[serde(with = "rems_serde")]
  pub x2l: Rems,
  /// `3rem` — a page-level inset.
  #[serde(with = "rems_serde")]
  pub x3l: Rems,
  /// `6rem` — a reserved large well (notification width, tree guide).
  #[serde(with = "rems_serde")]
  pub x6l: Rems,
}

impl Default for ThemeSpacing {
  fn default() -> Self {
    Self {
      x2s: gpui::rems(0.25),
      xs: gpui::rems(0.5),
      sm: gpui::rems(0.75),
      md: gpui::rems(1.0),
      lg: gpui::rems(1.5),
      xl: gpui::rems(2.0),
      x2l: gpui::rems(2.5),
      x3l: gpui::rems(3.0),
      x6l: gpui::rems(6.0),
    }
  }
}

/// One elevation level of the shadow ramp.
///
/// Shadows are geometric (offset/blur/spread) plus an ink opacity; the ink is
/// taken from the active mode when the shadow is resolved, so the ramp is the
/// same shape in both modes. Offsets and radii are `rem` and convert to
/// device pixels through [`super::Theme::box_shadow`], keeping them in step
/// with the rest of the rem-based geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThemeShadow {
  /// Vertical offset, in `rem` (shadows cast downward).
  #[serde(with = "rems_serde")]
  pub offset_y: Rems,
  /// Blur radius, in `rem`.
  #[serde(with = "rems_serde")]
  pub blur_radius: Rems,
  /// Spread radius, in `rem`.
  #[serde(with = "rems_serde")]
  pub spread_radius: Rems,
  /// Opacity of the shadow's ink (black in light mode, white in dark mode).
  pub ink_alpha: f32,
}

/// The named elevation levels: `sm` < `md` < `lg` < `xl`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThemeShadows {
  /// Small elevation: a popover or tooltip.
  pub sm: ThemeShadow,
  /// Medium elevation: a menu or a dropdown.
  pub md: ThemeShadow,
  /// Large elevation: a dialog panel.
  pub lg: ThemeShadow,
  /// Extra-large elevation: a modal or a full-screen overlay.
  pub xl: ThemeShadow,
}

impl Default for ThemeShadows {
  fn default() -> Self {
    Self {
      sm: ThemeShadow {
        offset_y: gpui::rems(0.0625),
        blur_radius: gpui::rems(0.1875),
        spread_radius: gpui::rems(0.0),
        ink_alpha: 0.1,
      },
      md: ThemeShadow {
        offset_y: gpui::rems(0.25),
        blur_radius: gpui::rems(0.375),
        spread_radius: gpui::rems(-0.0625),
        ink_alpha: 0.1,
      },
      lg: ThemeShadow {
        offset_y: gpui::rems(0.625),
        blur_radius: gpui::rems(0.9375),
        spread_radius: gpui::rems(-0.1875),
        ink_alpha: 0.1,
      },
      xl: ThemeShadow {
        offset_y: gpui::rems(1.25),
        blur_radius: gpui::rems(1.5625),
        spread_radius: gpui::rems(-0.3125),
        ink_alpha: 0.25,
      },
    }
  }
}

/// A named elevation level in [`ThemeShadows`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShadowLevel {
  Sm,
  Md,
  Lg,
  Xl,
}

impl ThemeShadows {
  /// The shadow config for a named [`ShadowLevel`].
  pub fn get(&self, level: ShadowLevel) -> ThemeShadow {
    match level {
      ShadowLevel::Sm => self.sm,
      ShadowLevel::Md => self.md,
      ShadowLevel::Lg => self.lg,
      ShadowLevel::Xl => self.xl,
    }
  }
}
