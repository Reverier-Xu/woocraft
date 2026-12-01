//! Color system for interactive component states: [`InteractionColors`] gives
//! every interactive element the same set of states (hover, active, disabled),
//! and [`ColorExt`] adds the blend and alpha operations used at the `Hsla`
//! boundary.
//!
//! A filled style steps along the tone axis, because the surface under it is
//! known. A flat style has no fill of its own, so its states are translucent
//! layers that composite onto whatever it is placed on — the page, a card, a
//! toolbar, a tinted notification header. See
//! [`crate::base::theme::InteractionStates`].

use gpui::Hsla;

use crate::base::theme::{step, toward_surface};

/// Color palette for interactive components across all states.
///
/// Carries the base, foreground and border colours of a control plus the two
/// layers it paints when hovered or pressed.
#[derive(Debug, Clone, Copy)]
pub struct InteractionColors {
  /// Base/background color for the component.
  pub base: Hsla,
  /// Foreground/text color.
  pub foreground: Hsla,
  /// Border color.
  pub border: Hsla,
  /// Color on hover (typically lighter/more opaque version of base).
  pub hover: Hsla,
  /// Color when active/pressed (typically darker/more opaque version of base).
  pub active: Hsla,
}

impl InteractionColors {
  /// Creates interactive colors for a solid (filled) style.
  ///
  /// `surface` is what the control sits on, so hover and press can step the
  /// fill back toward it by a stated fraction of the gap. The fill keeps its
  /// hue and chroma; only its distance from the surface changes, so the same
  /// fraction means the same thing in a light and a dark theme.
  pub fn solid(surface: Hsla, color: Hsla, foreground: Hsla) -> Self {
    Self {
      base: color,
      foreground,
      border: color,
      hover: toward_surface(surface, color, step::TOWARD),
      active: toward_surface(surface, color, step::PRESSED),
    }
  }

  /// A flat style: no fill of its own, only a foreground and the translucent
  /// layers it paints on hover and press. The layers come from the theme
  /// ([`state.hover`](crate::Theme::state)), so every flat surface shares one
  /// weight and composites correctly wherever it is painted.
  pub fn flat(foreground: Hsla, hover: Hsla, active: Hsla) -> Self {
    Self {
      base: Hsla::transparent_black(),
      foreground,
      border: Hsla::transparent_black(),
      hover,
      active,
    }
  }

  /// Overrides the border color while keeping other colors unchanged.
  pub fn with_border(mut self, border: Hsla) -> Self {
    self.border = border;
    self
  }
}

/// Extension trait for color manipulation on Hsla colors at the Hsla boundary.
pub trait ColorExt: Sized {
  /// Sets the alpha value (0.0 = transparent, 1.0 = opaque).
  fn opacity(self, alpha: f32) -> Self;

  /// Blends `overlay` onto `self` with standard source-over alpha
  /// compositing.
  fn blend(self, overlay: Self) -> Self;
}

impl ColorExt for Hsla {
  fn opacity(mut self, alpha: f32) -> Self {
    self.a = alpha.clamp(0.0, 1.0);
    self
  }

  fn blend(self, overlay: Self) -> Self {
    let bg = self.to_rgb();
    let fg = overlay.to_rgb();

    let out_a = fg.a + bg.a * (1.0 - fg.a);
    if out_a <= 0.0 {
      return Hsla::transparent_black();
    }

    let out_r = (fg.r * fg.a + bg.r * bg.a * (1.0 - fg.a)) / out_a;
    let out_g = (fg.g * fg.a + bg.g * bg.a * (1.0 - fg.a)) / out_a;
    let out_b = (fg.b * fg.a + bg.b * bg.a * (1.0 - fg.a)) / out_a;

    gpui::Rgba {
      r: out_r.clamp(0.0, 1.0),
      g: out_g.clamp(0.0, 1.0),
      b: out_b.clamp(0.0, 1.0),
      a: out_a.clamp(0.0, 1.0),
    }
    .into()
  }
}
