//! Theme system for managing colors, tokens, and appearance settings.
//!
//! Provides the global [`Theme`]: light/dark mode, a colour palette derived
//! from hue/chroma/tone tokens, sizing tokens (radii, tile geometry), the
//! spacing and elevation scales, and scrollbar behaviour. The theme syncs with
//! system appearance and can be updated programmatically. Every component
//! inherits theme colours through the [`ActiveTheme`] trait.
//!
//! # Ownership
//!
//! - [`Theme`] owns *global* surface/container radii (`radius`,
//!   `radius_container`), layout/spacing tokens ([`ThemeSpacing`]), elevation
//!   ([`ThemeShadows`]) and the semantic token configuration ([`ThemeTokens`]).
//! - [`crate::Size`] owns *component and container tier* geometry — text size,
//!   control height, padding, gap, radius and border — per size step.
//!
//! The two stay coherent: `Theme::radius` equals `Size::Medium`'s component
//! radius and `Theme::radius_container` equals `Size::Medium`'s container
//! radius, so a component that opts out of the `Size` box model and paints a
//! theme radius still lands on the default tier's value.
//!
//! # Example
//! ```no_run
//! use woocraft::{ActiveTheme, Theme, ThemeMode};
//! use woocraft::gpui::TestAppContext;
//!
//! let app = TestAppContext::single();
//! app.update(|cx| {
//!   let is_dark = cx.theme().is_dark();
//!   Theme::set_mode(ThemeMode::Dark, cx);
//!   Theme::sync_system_appearance(cx);
//! });
//! ```

use std::sync::atomic::{AtomicU64, Ordering};

use gpui::{App, Global, Hsla, Pixels, Rems, WindowAppearance, rems};
use serde::{Deserialize, Deserializer, Serialize};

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

/// Serde adapter for [`Rems`], which GPUI does not implement `Serialize`/
/// `Deserialize` for. Sizes are persisted as the plain `f32` number of rems.
pub(crate) mod rems_serde {
  use gpui::{Rems, rems};
  use serde::{Deserialize, Deserializer, Serialize, Serializer};

  pub fn serialize<S: Serializer>(value: &Rems, serializer: S) -> Result<S::Ok, S::Error> {
    value.0.serialize(serializer)
  }

  pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Rems, D::Error> {
    Ok(rems(f32::deserialize(deserializer)?))
  }
}

/// One bounded slot per derived palette. Build without holding the lock: a
/// projection can request another projection (e.g. Markdown uses syntax).
/// A concurrent miss may redo the work but cannot return another key's value.
pub(crate) struct PaletteCache<V, K = u64>(std::sync::RwLock<Option<(K, V)>>);

impl<V: Clone, K: PartialEq> PaletteCache<V, K> {
  pub(crate) const fn new() -> Self {
    Self(std::sync::RwLock::new(None))
  }

  pub(crate) fn get_or_build(&self, key: K, build: impl FnOnce() -> V) -> V {
    {
      let slot = self
        .0
        .read()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
      if let Some((cached_key, value)) = slot.as_ref()
        && *cached_key == key
      {
        return value.clone();
      }
    }
    let value = build();
    *self
      .0
      .write()
      .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((key, value.clone()));
    value
  }
}

/// A clone shares the same color identity until either branch changes colors.
/// Independent themes (including deserialized themes) can have identical local
/// revisions but must never cross-hit in a process-wide palette cache.
#[derive(Debug, Clone)]
struct Palette {
  id: u64,
  colors: ThemeColors,
  emphasis: Hsla,
  raised_emphasis: Hsla,
}

impl Palette {
  fn new(tokens: ThemeTokens, mode: ThemeMode) -> Self {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let colors = ThemeColors::from_tokens(tokens, mode.is_dark());
    let emphasis = |surface| Self::solve_emphasis(&tokens, surface);
    Self {
      id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
      emphasis: emphasis(colors.background),
      raised_emphasis: emphasis(colors.card),
      colors,
    }
  }

  fn solve_emphasis(tokens: &ThemeTokens, surface: Hsla) -> Hsla {
    let ink = hct_of_hsla(surface).foreground_with(
      woocraft_colors::Contrast::BODY_TEXT,
      f64::from(tokens.primary),
      f64::from(tokens.chroma),
    );
    hct_to_hsla(ink, 1.0)
  }
}

/// Global application theme configuration.
///
/// Holds the colour palette for light/dark modes, the sizing tokens (radii,
/// tile geometry, spacing and elevation scales) and the UI behaviour settings
/// (scrollbar visibility). Available globally via [`Theme::global`] and through
/// [`ActiveTheme`]. The derived [`ThemeColors`] are recomputed whenever the
/// mode or tokens change. Theme setters bump [`Theme::revision`].
///
/// The derived `colors` and the `revision` are never (de)serialized: colours
/// are recomputed from `mode` + `tokens` on deserialization, so a stale
/// `colors` block in a serialized theme cannot win.
#[derive(Debug, Clone, Serialize)]
pub struct Theme {
  mode: ThemeMode,
  tokens: ThemeTokens,
  /// Derived from `mode` + `tokens`; never trusted from a serialized input.
  #[serde(skip)]
  palette: Palette,
  /// Component radius at the default (Medium) tier; == `Size::Medium`'s
  /// component radius.
  #[serde(with = "rems_serde")]
  pub radius: Rems,
  /// Container radius at the default (Medium) tier; == `Size::Medium`'s
  /// container radius.
  #[serde(with = "rems_serde")]
  pub radius_container: Rems,
  /// Snap grid a dock tile drags on, in rems.
  #[serde(with = "rems_serde")]
  pub tile_grid_size: Rems,
  /// Corner radius of a dock tile, in rems.
  #[serde(with = "rems_serde")]
  pub tile_radius: Rems,
  /// Layout spacing scale.
  #[serde(default)]
  pub spacing: ThemeSpacing,
  /// Elevation/shadow ramp.
  #[serde(default)]
  pub shadows: ThemeShadows,
  pub scrollbar_show: ScrollbarShow,
  /// Local generation for mutations through this type's methods.
  #[serde(skip)]
  revision: u64,
}

impl Default for Theme {
  fn default() -> Self {
    Self::from_config(ThemeConfig::default())
  }
}

/// The deserializable subset of [`Theme`]: everything except the derived
/// colours and the revision, each field defaulted so a partial theme file is
/// valid.
#[derive(Deserialize)]
struct ThemeConfig {
  #[serde(default)]
  mode: ThemeMode,
  #[serde(default)]
  tokens: ThemeTokens,
  #[serde(default = "default_radius", with = "rems_serde")]
  radius: Rems,
  #[serde(default = "default_radius_container", with = "rems_serde")]
  radius_container: Rems,
  #[serde(default = "default_tile_grid_size", with = "rems_serde")]
  tile_grid_size: Rems,
  #[serde(default = "default_tile_radius", with = "rems_serde")]
  tile_radius: Rems,
  #[serde(default)]
  spacing: ThemeSpacing,
  #[serde(default)]
  shadows: ThemeShadows,
  #[serde(default)]
  scrollbar_show: ScrollbarShow,
}

impl Default for ThemeConfig {
  fn default() -> Self {
    Self {
      mode: ThemeMode::Light,
      tokens: ThemeTokens::default(),
      radius: default_radius(),
      radius_container: default_radius_container(),
      tile_grid_size: default_tile_grid_size(),
      tile_radius: default_tile_radius(),
      spacing: ThemeSpacing::default(),
      shadows: ThemeShadows::default(),
      scrollbar_show: ScrollbarShow::default(),
    }
  }
}

fn default_radius() -> Rems {
  rems(0.25)
}

fn default_radius_container() -> Rems {
  rems(0.375)
}

fn default_tile_grid_size() -> Rems {
  rems(0.625)
}

fn default_tile_radius() -> Rems {
  rems(0.375)
}

impl<'de> Deserialize<'de> for Theme {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>, {
    let config = ThemeConfig::deserialize(deserializer)?;
    Ok(Self::from_config(config))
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
    self.colors()
  }
}

impl Theme {
  /// Builds a [`Theme`] from a deserialized [`ThemeConfig`], recomputing the
  /// derived colours from `mode` + `tokens`.
  fn from_config(config: ThemeConfig) -> Self {
    Self {
      mode: config.mode,
      tokens: config.tokens,
      palette: Palette::new(config.tokens, config.mode),
      radius: config.radius,
      radius_container: config.radius_container,
      tile_grid_size: config.tile_grid_size,
      tile_radius: config.tile_radius,
      spacing: config.spacing,
      shadows: config.shadows,
      scrollbar_show: config.scrollbar_show,
      revision: 0,
    }
  }

  /// Recomputes the derived colours from the current `mode` + `tokens`.
  fn recompute_colors(&mut self) {
    self.palette = Palette::new(self.tokens, self.mode);
  }

  /// Bumps the monotonic revision after a visible mutation.
  fn bump(&mut self) {
    self.revision = self.revision.wrapping_add(1);
  }

  /// Gets a reference to the global theme.
  pub fn global(cx: &App) -> &Theme {
    cx.global::<Theme>()
  }

  /// The active light/dark mode.
  pub fn mode(&self) -> ThemeMode {
    self.mode
  }

  /// Whether the active mode is dark.
  pub fn is_dark(&self) -> bool {
    self.mode.is_dark()
  }

  /// The hue/chroma/tone tokens the colours are derived from.
  pub fn tokens(&self) -> &ThemeTokens {
    &self.tokens
  }

  /// The derived colour palette.
  pub fn colors(&self) -> &ThemeColors {
    &self.palette.colors
  }

  /// Identity of the solved colors only. Geometry-dependent caches must also
  /// compare the metrics they consume.
  pub(crate) fn palette_id(&self) -> u64 {
    self.palette.id
  }

  /// Brand-colored text on the page, as distinct from a solid `primary` fill
  /// or the `primary_foreground` ink painted on that fill.
  pub fn emphasis_foreground(&self) -> Hsla {
    self.palette.emphasis
  }

  /// Brand-colored text on a known opaque surface. The page and raised
  /// surface versions are precomputed when the palette changes.
  pub fn emphasis_on(&self, surface: Hsla) -> Hsla {
    if surface == self.background {
      self.palette.emphasis
    } else if surface == self.card {
      self.palette.raised_emphasis
    } else {
      Palette::solve_emphasis(&self.tokens, surface)
    }
  }

  /// Local generation, starting at zero and never persisted.
  ///
  /// Tracks mutations through theme methods, not direct writes to public
  /// geometry fields. It cannot identify independent themes or cloned branches.
  pub fn revision(&self) -> u64 {
    self.revision
  }

  /// Resolves a named elevation level to a GPUI [`gpui::BoxShadow`], using
  /// black ink at the level's opacity in both light and dark modes. `rem_size`
  /// converts the `rem` offsets/blur to device pixels.
  pub fn box_shadow(&self, level: ShadowLevel, rem_size: Pixels) -> gpui::BoxShadow {
    let shadow = self.shadows.get(level);
    gpui::BoxShadow {
      color: gpui::Hsla {
        a: shadow.ink_alpha,
        ..gpui::Hsla::black()
      },
      offset: gpui::point(gpui::px(0.), shadow.offset_y.to_pixels(rem_size)),
      blur_radius: shadow.blur_radius.to_pixels(rem_size),
      spread_radius: shadow.spread_radius.to_pixels(rem_size),
      inset: false,
    }
  }

  /// Changes the theme mode (light/dark) and refreshes all windows.
  pub fn set_mode(mode: ThemeMode, cx: &mut App) {
    let theme = cx.global_mut::<Theme>();
    if theme.mode != mode {
      theme.mode = mode;
      theme.recompute_colors();
      theme.bump();
      cx.refresh_windows();
    }
  }

  /// Loads new theme tokens and recalculates all derived colors.
  pub fn load_tokens(tokens: ThemeTokens, mode: ThemeMode, cx: &mut App) {
    let theme = cx.global_mut::<Theme>();
    theme.tokens = tokens;
    theme.mode = mode;
    theme.recompute_colors();
    theme.bump();
    cx.refresh_windows();
  }

  /// Syncs the theme mode with the system appearance (light/dark).
  pub fn sync_system_appearance(cx: &mut App) {
    Self::set_mode(cx.window_appearance().into(), cx);
  }

  /// Sets the scrollbar visibility and refreshes all windows.
  pub fn set_scrollbar_show(show: ScrollbarShow, cx: &mut App) {
    let theme = cx.global_mut::<Theme>();
    if theme.scrollbar_show != show {
      theme.scrollbar_show = show;
      theme.bump();
      cx.refresh_windows();
    }
  }

  /// Updates scrollbar visibility based on system settings.
  pub fn sync_scrollbar_appearance(cx: &mut App) {
    Self::set_scrollbar_show(
      if cx.should_auto_hide_scrollbars() {
        ScrollbarShow::Scrolling
      } else {
        ScrollbarShow::Hover
      },
      cx,
    );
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
  /// ```no_run
  /// use woocraft::Theme;
  ///
  /// let accent = Theme::default().color_for_hue(130.0);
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

  /// Returns a copy of this theme with the given mode, recomputing colours and
  /// bumping the revision. Builder form of [`Theme::set_mode`] for
  /// non-global construction.
  pub fn with_mode(mut self, mode: ThemeMode) -> Self {
    self.mode = mode;
    self.recompute_colors();
    self.bump();
    self
  }

  /// Returns a copy of this theme with the given tokens, recomputing colours
  /// and bumping the revision.
  pub fn with_tokens(mut self, tokens: ThemeTokens) -> Self {
    self.tokens = tokens;
    self.recompute_colors();
    self.bump();
    self
  }

  /// Builder for the component radius; bumps the revision.
  pub fn with_radius(mut self, radius: Rems) -> Self {
    self.radius = radius;
    self.bump();
    self
  }

  /// Builder for the container radius; bumps the revision.
  pub fn with_radius_container(mut self, radius_container: Rems) -> Self {
    self.radius_container = radius_container;
    self.bump();
    self
  }

  /// Builder for the dock tile snap grid; bumps the revision.
  pub fn with_tile_grid_size(mut self, tile_grid_size: Rems) -> Self {
    self.tile_grid_size = tile_grid_size;
    self.bump();
    self
  }

  /// Builder for the dock tile radius; bumps the revision.
  pub fn with_tile_radius(mut self, tile_radius: Rems) -> Self {
    self.tile_radius = tile_radius;
    self.bump();
    self
  }

  /// Builder for the spacing scale; bumps the revision.
  pub fn with_spacing(mut self, spacing: ThemeSpacing) -> Self {
    self.spacing = spacing;
    self.bump();
    self
  }

  /// Builder for the shadow ramp; bumps the revision.
  pub fn with_shadows(mut self, shadows: ThemeShadows) -> Self {
    self.shadows = shadows;
    self.bump();
    self
  }

  /// Builder for the scrollbar visibility; bumps the revision.
  pub fn with_scrollbar_show(mut self, scrollbar_show: ScrollbarShow) -> Self {
    self.scrollbar_show = scrollbar_show;
    self.bump();
    self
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
  use super::{Theme, ThemeColors, ThemeMode, ThemeTokens};
  use crate::Size;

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
      theme.tokens().fill_color_in_mode(hue, theme.is_dark())
    ));
  }

  /// A syntax color follows the mode: it is text, so its tone is the mode's
  /// text tone, not a constant.
  #[test]
  fn syntax_color_follows_the_mode() {
    let light = Theme::default();
    let dark = light.clone().with_mode(ThemeMode::Dark);

    assert!(!same_color(
      light.syntax_color(258.0),
      dark.syntax_color(258.0)
    ));
    assert!(same_color(
      light.syntax_color(258.0),
      light.tokens().syntax_color_in_mode(258.0, false)
    ));
    assert!(same_color(
      dark.syntax_color(258.0),
      dark.tokens().syntax_color_in_mode(258.0, true)
    ));
  }

  /// The theme radii stay coherent with the default (Medium) `Size` tier.
  #[test]
  fn theme_radii_match_the_medium_size_tier() {
    let theme = Theme::default();
    assert_eq!(theme.radius, Size::Medium.component_radius());
    assert_eq!(theme.radius_container, Size::Medium.container_radius());
    assert_eq!(theme.tile_radius, theme.radius_container);
  }

  /// `is_dark` and `mode` reflect the mode, and the getters agree with the
  /// dereferenced colours.
  #[test]
  fn accessors_agree_with_fields() {
    let light = Theme::default();
    let dark = light.clone().with_mode(ThemeMode::Dark);

    assert_eq!(light.mode(), ThemeMode::Light);
    assert!(!light.is_dark());
    assert_eq!(dark.mode(), ThemeMode::Dark);
    assert!(dark.is_dark());

    assert!(same_color(light.colors().background, light.background));
    assert_eq!(light.tokens().primary, ThemeTokens::default().primary);
  }

  /// A stale serialized `colors` block cannot win: deserialization recomputes
  /// the derived colours from `mode` + `tokens`.
  #[test]
  fn stale_serialized_colors_cannot_win() {
    let theme = Theme::default();
    let mut json: serde_json::Value = serde_json::to_value(&theme).expect("theme should serialize");

    // Inject a bogus colours block (as if written by an older version).
    json["colors"] = serde_json::json!({
      "background": { "h": 0.0, "s": 1.0, "l": 0.0, "a": 1.0 },
      "foreground": { "h": 0.0, "s": 0.0, "l": 1.0, "a": 1.0 }
    });

    let round_tripped: Theme = serde_json::from_value(json).expect("theme should deserialize");
    assert!(same_color(round_tripped.background, theme.background));
  }

  /// Serialization round-trips the configurable fields and recomputes colours
  /// on the way back in.
  #[test]
  fn serialization_round_trips() {
    let theme = Theme::default()
      .with_mode(ThemeMode::Dark)
      .with_radius(gpui::rems(0.5));
    let json = serde_json::to_string(&theme).expect("theme should serialize");
    let round_tripped: Theme = serde_json::from_str(&json).expect("theme should deserialize");

    assert_eq!(round_tripped.mode(), ThemeMode::Dark);
    assert_eq!(round_tripped.radius, gpui::rems(0.5));
    assert!(same_color(
      round_tripped.background,
      ThemeColors::from_tokens(ThemeTokens::default(), true).background
    ));
  }

  /// Partial theme files are valid: missing fields fall back to defaults.
  #[test]
  fn partial_theme_files_use_defaults() {
    let theme: Theme =
      serde_json::from_str(r#"{ "mode": "dark" }"#).expect("partial theme should parse");
    assert_eq!(theme.mode(), ThemeMode::Dark);
    assert_eq!(theme.radius, Theme::default().radius);
    assert_eq!(theme.spacing, Theme::default().spacing);
    assert_eq!(theme.shadows, Theme::default().shadows);
  }

  #[test]
  fn overlays_compose_both_alpha_channels() {
    use crate::ColorExt as _;
    let background = gpui::Hsla::black().opacity(0.25);
    let overlay = gpui::Hsla::white().opacity(0.5);
    assert!(almost_eq(background.with_overlay(overlay).a, 0.625));
  }

  #[test]
  fn emphasis_is_text_on_its_surface_not_a_fill() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
      let theme = Theme::default().with_mode(mode);
      assert_eq!(
        theme.emphasis_foreground(),
        theme.emphasis_on(theme.background)
      );
      for surface in [theme.background, theme.card, theme.sunken] {
        let ink = super::hct_of_hsla(theme.emphasis_on(surface));
        assert!(ink.has_contrast(
          super::hct_of_hsla(surface),
          woocraft_colors::Contrast::BODY_TEXT
        ));
      }
    }
  }

  #[test]
  fn palette_identity_tracks_color_inputs_not_local_revision() {
    let theme = Theme::default();
    let light = theme.clone().with_mode(ThemeMode::Light);
    let dark = theme.clone().with_mode(ThemeMode::Dark);
    assert_eq!(light.revision(), dark.revision());
    assert_ne!(light.palette_id(), dark.palette_id());
    assert_ne!(theme.palette_id(), Theme::default().palette_id());
    let resized = theme.clone().with_radius(gpui::rems(0.5));
    assert_eq!(resized.palette_id(), theme.palette_id());
    assert_ne!(resized.revision(), theme.revision());
  }

  #[test]
  fn revision_bumps_on_visible_mutations() {
    let base = Theme::default();
    assert_eq!(base.revision(), 0);

    // Each builder bumps once relative to its input.
    for mutated in [
      base.clone().with_mode(ThemeMode::Dark),
      base.clone().with_tokens(ThemeTokens::default()),
      base.clone().with_radius(gpui::rems(0.5)),
      base.clone().with_spacing(super::ThemeSpacing::default()),
      base.clone().with_shadows(super::ThemeShadows::default()),
      base
        .clone()
        .with_scrollbar_show(super::ScrollbarShow::Always),
    ] {
      assert_eq!(mutated.revision(), base.revision() + 1);
    }

    // Chained mutations accumulate one bump each.
    let chained = base
      .with_mode(ThemeMode::Dark)
      .with_radius(gpui::rems(0.5))
      .with_scrollbar_show(super::ScrollbarShow::Always);
    assert_eq!(chained.revision(), 3);
  }

  /// Changing the mode updates the colours, and the revision advances.
  #[test]
  fn changing_mode_updates_colors() {
    let light = Theme::default();
    let dark = light.clone().with_mode(ThemeMode::Dark);
    assert!(!same_color(light.background, dark.background));
    assert!(dark.revision() > light.revision());
  }

  /// Shadows are always cast with black ink, regardless of light/dark mode.
  #[test]
  fn box_shadow_always_uses_black_ink() {
    let light = Theme::default();
    let dark = light.clone().with_mode(ThemeMode::Dark);
    let rem_size = gpui::px(16.);

    for level in [
      super::ShadowLevel::Sm,
      super::ShadowLevel::Md,
      super::ShadowLevel::Lg,
      super::ShadowLevel::Xl,
    ] {
      let light_shadow = light.box_shadow(level, rem_size);
      let dark_shadow = dark.box_shadow(level, rem_size);
      for shadow in [&light_shadow, &dark_shadow] {
        assert_eq!(shadow.color.h, 0.0);
        assert_eq!(shadow.color.s, 0.0);
        assert_eq!(shadow.color.l, 0.0);
      }
      assert_eq!(light_shadow.offset, dark_shadow.offset);
      assert_eq!(light_shadow.blur_radius, dark_shadow.blur_radius);
      assert_eq!(light_shadow.spread_radius, dark_shadow.spread_radius);
      assert_eq!(light_shadow.color.a, dark_shadow.color.a);
    }
  }
}
