//! Theme system for managing colors, tokens, and appearance settings.
//!
//! Provides global Theme configuration including light/dark mode, color
//! palette, sizing tokens (radius, fonts, icons), and scrollbar behavior. The
//! theme system auto-syncs with system appearance (light/dark mode) and can be
//! programmatically updated. All UI components automatically inherit theme
//! colors via the ActiveTheme trait.
//!
//! # Example
//! ```rust,ignore
//! use woocraft::{Theme, ThemeMode, ActiveTheme};
//! use gpui::App;
//!
//! let theme = Theme::global(&cx);
//! Theme::set_mode(ThemeMode::Dark, &mut cx);
//! Theme::sync_system_appearance(&mut cx);
//! ```

use gpui::{App, Global, Rems, WindowAppearance, rems};
use serde::{Deserialize, Serialize};

mod color;
mod tokens;

pub use color::*;
pub use tokens::*;

/// Scrollbar visibility mode.
///
/// Scrollbars can be hidden until scrolling is needed, shown on hover, or
/// always visible.
/// - Scrolling: Hidden by default, appears only while scrolling
/// - Hover: Appears on mouse hover
/// - Always: Always visible
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Hash, Default)]
pub enum ScrollbarShow {
  #[default]
  Scrolling,
  Hover,
  Always,
}

impl ScrollbarShow {
  pub fn is_hover(self) -> bool {
    matches!(self, Self::Hover)
  }

  pub fn is_always(self) -> bool {
    matches!(self, Self::Always)
  }
}

/// Light or dark theme mode.
///
/// Affects the entire color palette of the application. Can sync automatically
/// with system settings or be set explicitly via Theme::set_mode().
/// - Light: Bright background, dark text (default)
/// - Dark: Dark background, bright text
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeMode {
  #[default]
  Light,
  Dark,
}

impl ThemeMode {
  pub fn is_dark(self) -> bool {
    matches!(self, Self::Dark)
  }
}

impl From<WindowAppearance> for ThemeMode {
  fn from(value: WindowAppearance) -> Self {
    match value {
      WindowAppearance::Light | WindowAppearance::VibrantLight => Self::Light,
      WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::Dark,
    }
  }
}

/// Global application theme configuration.
///
/// Contains all theme settings: color palette for light/dark modes, sizing
/// tokens (fonts, icons, radii), and UI behavior settings (scrollbar
/// visibility). Available globally via Theme::global(cx) and accessible through
/// ActiveTheme trait. Colors update automatically when mode changes or tokens
/// are reloaded.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Theme {
  pub mode: ThemeMode,
  pub tokens: ThemeTokens,
  pub colors: ThemeColors,
  #[serde(with = "rems_serde")]
  pub font_size: Rems,
  #[serde(with = "rems_serde")]
  pub icon_size: Rems,
  #[serde(with = "rems_serde")]
  pub radius: Rems,
  #[serde(with = "rems_serde")]
  pub radius_lg: Rems,
  #[serde(with = "rems_serde")]
  pub radius_container: Rems,
  #[serde(with = "rems_serde")]
  pub tile_grid_size: Rems,
  #[serde(with = "rems_serde")]
  pub tile_radius: Rems,
  pub scrollbar_show: ScrollbarShow,
}

/// Serde adapter for [`Rems`], which GPUI does not implement `Serialize`/
/// `Deserialize` for. Sizes are persisted as the plain `f32` number of rems.
mod rems_serde {
  use gpui::{Rems, rems};
  use serde::{Deserialize, Deserializer, Serialize, Serializer};

  pub fn serialize<S: Serializer>(value: &Rems, serializer: S) -> Result<S::Ok, S::Error> {
    value.0.serialize(serializer)
  }

  pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rems, D::Error> {
    Ok(rems(f32::deserialize(deserializer)?))
  }
}

impl Default for Theme {
  fn default() -> Self {
    let tokens = ThemeTokens::default();
    Self {
      mode: ThemeMode::Light,
      colors: ThemeColors::from_tokens(tokens, false),
      tokens,
      font_size: rems(1.),
      icon_size: rems(1.),
      radius: rems(0.25),
      radius_lg: rems(0.5),
      radius_container: rems(0.375),
      tile_grid_size: rems(0.625),
      tile_radius: rems(0.375),
      scrollbar_show: ScrollbarShow::default(),
    }
  }
}

impl Global for Theme {}

/// Trait providing access to the global active theme.
///
/// Implemented for App context, allowing easy access to theme colors, tokens,
/// and settings. All components use this trait to fetch theme values for
/// rendering.
pub trait ActiveTheme {
  /// Returns a reference to the global active theme.
  fn theme(&self) -> &Theme;
}

impl ActiveTheme for App {
  fn theme(&self) -> &Theme {
    Theme::global(self)
  }
}

impl std::ops::Deref for Theme {
  type Target = ThemeColors;

  fn deref(&self) -> &Self::Target {
    &self.colors
  }
}

impl Theme {
  /// Gets a reference to the global theme.
  pub fn global(cx: &App) -> &Theme {
    cx.global::<Theme>()
  }

  /// Gets a mutable reference to the global theme.
  pub fn global_mut(cx: &mut App) -> &mut Theme {
    cx.global_mut::<Theme>()
  }

  /// Changes the theme mode (light/dark) and refreshes all windows.
  pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.mode = mode;
    theme.colors = ThemeColors::from_tokens(theme.tokens, mode.is_dark());
    cx.refresh_windows();
  }

  /// Loads new theme tokens and recalculates all derived colors.
  pub fn load_tokens(tokens: ThemeTokens, mode: ThemeMode, cx: &mut App) {
    let theme = Theme::global_mut(cx);
    theme.tokens = tokens;
    theme.mode = mode;
    theme.colors = ThemeColors::from_tokens(tokens, mode.is_dark());
    cx.refresh_windows();
  }

  /// Syncs the theme mode with the system appearance (light/dark).
  pub fn sync_system_appearance(cx: &mut App) {
    Self::set_mode(cx.window_appearance().into(), cx);
  }

  /// Updates scrollbar visibility based on system settings.
  pub fn sync_scrollbar_appearance(cx: &mut App) {
    Theme::global_mut(cx).scrollbar_show = if cx.should_auto_hide_scrollbars() {
      ScrollbarShow::Scrolling
    } else {
      ScrollbarShow::Hover
    };
  }

  /// Returns a fully opaque fill color for `hue` at the active theme's fill
  /// tone and chroma.
  ///
  /// A fill, not text: the tone is solved for
  /// [`woocraft_colors::Contrast::FILL`] against the page's ink, so the color
  /// is a block of the theme's own prominence and clears the non-text floor
  /// against the page. For a color that is legible as glyphs, ask for a syntax
  /// color — those are solved for the body-text ratio against the page instead.
  ///
  /// # Example
  /// ```rust,ignore
  /// let accent = cx.theme().color_for_hue(130.0);
  /// ```
  #[inline]
  pub fn color_for_hue(&self, hue: f32) -> gpui::Hsla {
    self.tokens.fill_color_in_mode(hue, self.mode.is_dark())
  }

  /// A syntax-highlighting color for `hue` in the active mode.
  #[inline]
  pub fn syntax_color(&self, hue: f32) -> gpui::Hsla {
    self.tokens.syntax_color_in_mode(hue, self.mode.is_dark())
  }
}

/// Initializes the global theme and syncs with system appearance.
pub fn init(cx: &mut App) {
  if !cx.has_global::<Theme>() {
    cx.set_global(Theme::default());
  }
  Theme::sync_scrollbar_appearance(cx);
  Theme::sync_system_appearance(cx);
}

#[cfg(test)]
mod tests {
  use super::Theme;

  fn almost_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
  }

  fn same_color(a: gpui::Hsla, b: gpui::Hsla) -> bool {
    almost_eq(a.h, b.h) && almost_eq(a.s, b.s) && almost_eq(a.l, b.l) && almost_eq(a.a, b.a)
  }

  #[test]
  fn color_for_hue_uses_the_theme_fill_tone_and_chroma() {
    let theme = Theme::default();
    let hue = 130.0;

    // `color_for_hue` is the theme-level shortcut for a fill color, so it must
    // agree with the token-level derivation exactly.
    assert!(same_color(
      theme.color_for_hue(hue),
      theme.tokens.fill_color_in_mode(hue, theme.mode.is_dark())
    ));
  }

  /// A syntax color follows the mode: it is text, so its tone is the mode's
  /// text tone, not a constant.
  #[test]
  fn syntax_color_follows_the_mode() {
    let light = Theme::default();
    let dark = Theme {
      mode: crate::ThemeMode::Dark,
      ..Theme::default()
    };

    assert!(!same_color(
      light.syntax_color(258.0),
      dark.syntax_color(258.0)
    ));
    assert!(same_color(
      light.syntax_color(258.0),
      light.tokens.syntax_color_in_mode(258.0, false)
    ));
    assert!(same_color(
      dark.syntax_color(258.0),
      dark.tokens.syntax_color_in_mode(258.0, true)
    ));
  }
}
