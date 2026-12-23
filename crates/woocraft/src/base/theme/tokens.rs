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
  /// A drag ghost — the translucent copy of a small item (a tree row, a table
  /// column) while it is dragged. Dimmed just enough that the real item
  /// underneath still reads through.
  pub const DRAG_GHOST: f32 = 0.9;
  /// A dragged dock panel's ghost — a full panel moved between docks, dimmed a
  /// little further than [`DRAG_GHOST`] because it overlaps more content.
  pub const DRAG_PANEL: f32 = 0.75;
  /// How much of the semantic fill (`success` / `danger`) a diff line layers
  /// over the editor background. The composite is then the surface against
  /// which the line's text is solved.
  pub const DIFF_LINE: f32 = 0.12;
  /// The stronger in-line emphasis wash inside a diff line.
  pub const DIFF_EMPHASIS: f32 = 0.36;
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
  /// Tooltip fade-in when shown.
  pub const TOOLTIP_ENTER: Duration = Duration::from_millis(100);
  /// Notification item slide-in on push.
  pub const NOTIFICATION_ENTER: Duration = Duration::from_millis(200);
  /// Notification item fade-out and collapse on close.
  pub const NOTIFICATION_EXIT: Duration = Duration::from_millis(160);
  /// Chat message header timestamp cross-fade when the message is hovered.
  pub const CHAT_MESSAGE_TIMESTAMP: Duration = Duration::from_millis(300);
  /// Avatar group spread: the overlap opens to a gap and the alternating
  /// stagger levels out on hover, and both close up again on leave.
  pub const AVATAR_GROUP_SPREAD: Duration = Duration::from_millis(160);
}

/// The spacing scale, as named `rem` steps.
///
/// This is the single home for the design system's layout spacing, so the
/// follow-up metric migration can replace the raw `rems(0.25)` / `rems(1.5)` /
/// `rems(6.)` literals scattered across widgets with these names. Every value
/// is a `rem` and therefore scales with the window root font size.
///
/// The steps are not a linear progression: `3xs..md` are the fine grid a
/// control's internal padding and gaps live on, `lg..3xl` are the coarse grid
/// between components, and `6xl` is the one large well a top-level layout
/// (notification, tree guide) reserves.
///
/// Three nearby values are *not* duplicated here because they already have a
/// single owner elsewhere: `0.375rem` is [`super::Theme::radius_container`]
/// (the container/tile radius), `0.625rem` is [`super::Theme::tile_grid_size`],
/// and `1.25rem` is [`crate::Size::Large`]'s text size.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ThemeSpacing {
  /// `0.125rem` — the smallest fine step (guide lines, hairline gaps, small
  /// offsets).
  #[serde(with = "rems_serde")]
  pub x3s: Rems,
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
      x3s: gpui::rems(0.125),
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
/// Shadows are geometric (offset/blur/spread) plus a black ink opacity; the
/// ink stays black in both light and dark modes, so the ramp is the same shape
/// and colour in both modes. Offsets and radii are `rem` and convert to device
/// pixels through [`super::Theme::box_shadow`], keeping them in step with the
/// rest of the rem-based geometry.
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
  /// Opacity of the shadow's black ink.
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

#[cfg(test)]
mod tests {
  use super::{ShadowLevel, ThemeShadows, ThemeSpacing};

  #[test]
  fn spacing_defaults_match_the_documented_grid() {
    let s = ThemeSpacing::default();
    assert_eq!(s.x3s, gpui::rems(0.125));
    assert_eq!(s.x2s, gpui::rems(0.25));
    assert_eq!(s.xs, gpui::rems(0.5));
    assert_eq!(s.sm, gpui::rems(0.75));
    assert_eq!(s.md, gpui::rems(1.0));
    assert_eq!(s.lg, gpui::rems(1.5));
    assert_eq!(s.xl, gpui::rems(2.0));
    assert_eq!(s.x2l, gpui::rems(2.5));
    assert_eq!(s.x3l, gpui::rems(3.0));
    assert_eq!(s.x6l, gpui::rems(6.0));
  }

  /// A custom spacing scale round-trips through serde, so a themed app can
  /// override any step without losing it on reload.
  #[test]
  fn spacing_round_trips_through_serde() {
    let s = ThemeSpacing {
      x3s: gpui::rems(0.2),
      ..ThemeSpacing::default()
    };
    let json = serde_json::to_string(&s).expect("spacing should serialize");
    let round_tripped: ThemeSpacing =
      serde_json::from_str(&json).expect("spacing should deserialize");
    assert_eq!(round_tripped, s);
  }

  /// The elevation ramp is strictly increasing in both offset and blur, so the
  /// named levels read in order (`sm` < `md` < `lg` < `xl`).
  #[test]
  fn shadows_increase_with_level() {
    let shadows = ThemeShadows::default();
    let levels = [
      shadows.get(ShadowLevel::Sm),
      shadows.get(ShadowLevel::Md),
      shadows.get(ShadowLevel::Lg),
      shadows.get(ShadowLevel::Xl),
    ];
    for pair in levels.windows(2) {
      assert!(pair[1].offset_y.0 > pair[0].offset_y.0);
      assert!(pair[1].blur_radius.0 > pair[0].blur_radius.0);
    }
  }
}
