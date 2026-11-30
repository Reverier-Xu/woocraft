//! Color system for interactive component states.
//!
//! Provides InteractionColors for consistent styling of interactive elements
//! across different states (hover, active, disabled). Includes ColorExt trait
//! for color manipulation operations (blend, alpha).
//!
//! States step along the tone axis rather than through alpha wherever the
//! surface under the control is known: a step of `t` is the same fraction of
//! the same tone gap in both modes, while an alpha is a fraction of a composite
//! that is linear in luminance. The one exception is a state that has to work
//! over an *unknown* backdrop — a ghost button can be painted on the page, on a
//! card or on a toolbar — so those stay washes; see
//! [`crate::base::theme::opacity::overlay`].

use gpui::Hsla;

use crate::base::theme::{opacity, step, toward_surface};

/// Color palette for interactive components across all states.
///
/// Defines base, foreground, border, hover, and active colors for consistent
/// interactive element styling. Supports solid, transparent, and outline color
/// modes.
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
  /// Creates interactive colors for a solid (filled) button style.
  ///
  /// `surface` is what the button sits on, so hover and press can step the fill
  /// back toward it by a stated fraction of the gap. The fill keeps its hue and
  /// chroma; only its distance from the surface changes, and the same fraction
  /// means the same thing in a light and a dark theme.
  pub fn solid(surface: Hsla, color: Hsla, foreground: Hsla) -> Self {
    Self {
      base: color,
      foreground,
      border: color,
      hover: toward_surface(surface, color, step::TOWARD),
      active: toward_surface(surface, color, step::PRESSED),
    }
  }

  /// Creates interactive colors for a transparent (ghost) button style.
  ///
  /// Base is transparent, foreground is visible. Hover and press are washes of
  /// the foreground, because a ghost button's backdrop is whatever it was
  /// placed on and cannot be solved for in advance.
  pub fn transparent(foreground: Hsla) -> Self {
    Self {
      base: Hsla::transparent_black(),
      foreground,
      border: Hsla::transparent_black(),
      hover: Hsla {
        a: opacity::overlay::HOVER,
        ..foreground
      },
      active: Hsla {
        a: opacity::overlay::ACTIVE,
        ..foreground
      },
    }
  }

  /// Overrides the border color while keeping other colors unchanged.
  pub fn with_border(mut self, border: Hsla) -> Self {
    self.border = border;
    self
  }
}

/// Extension trait for color manipulation on Hsla colors.
///
/// Convenience color operations used at the Hsla boundary.
pub trait ColorExt: Sized {
  /// Sets the alpha value (0.0 = transparent, 1.0 = opaque).
  fn opacity(self, alpha: f32) -> Self;

  /// Blends this color with an overlay color using alpha compositing.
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
