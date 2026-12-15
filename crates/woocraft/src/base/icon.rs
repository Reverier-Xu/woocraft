//! Icon system with support for built-in icons and custom icon registration.
//!
//! Provides a comprehensive icon rendering system with over 3,000 pre-defined
//! icons generated from the embedded SVG inventory (`src/assets/icons`). Icons
//! can be customized: change size, color (text color), rotation, and
//! enable/disable colorization. Supports custom icon registration for
//! user-defined SVG icons beyond the built-in set.

#[cfg(debug_assertions)]
use std::collections::HashSet;
use std::{
  collections::HashMap,
  sync::{
    OnceLock, RwLock,
    atomic::{AtomicBool, Ordering},
  },
};

use gpui::{
  AnyElement, App, AppContext, Context, Entity, Hsla, IntoElement, Radians, Render, RenderOnce,
  SharedString, StyleRefinement, Styled, Svg, Transformation, Window, img,
  prelude::FluentBuilder as _, svg,
};

use crate::base::{Sizable, Size};

/// Trait for types that can be converted to an icon path/name.
///
/// Implement this trait for custom icon name types to support conversion to
/// Icon.
pub trait IconNamed {
  fn path(self) -> SharedString;
}

static CUSTOM_ICON_REGISTRY: OnceLock<RwLock<HashMap<String, SharedString>>> = OnceLock::new();
/// Set to `true` while [`CUSTOM_ICON_REGISTRY`] is non-empty (updated under
/// the registry write lock after every mutation) so per-icon lookups can skip
/// the registry read lock in the common no-custom-icons case.
static HAS_CUSTOM_ICONS: AtomicBool = AtomicBool::new(false);
#[cfg(debug_assertions)]
static VALIDATED_ICON_PATHS: OnceLock<RwLock<HashSet<SharedString>>> = OnceLock::new();

fn custom_icon_registry() -> &'static RwLock<HashMap<String, SharedString>> {
  CUSTOM_ICON_REGISTRY.get_or_init(|| RwLock::new(HashMap::new()))
}

#[cfg(debug_assertions)]
fn validated_icon_paths() -> &'static RwLock<HashSet<SharedString>> {
  VALIDATED_ICON_PATHS.get_or_init(|| RwLock::new(HashSet::new()))
}

#[cfg(debug_assertions)]
fn debug_validate_icon_path(path: &SharedString, cx: &App) {
  if path.is_empty() {
    return;
  }

  {
    let validated = validated_icon_paths()
      .read()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if validated.contains(path) {
      return;
    }
  }

  match cx.asset_source().load(path.as_ref()) {
    Ok(Some(_)) => {
      let mut validated = validated_icon_paths()
        .write()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
      validated.insert(path.clone());
    }
    Ok(None) => {
      debug_assert!(false, "icon asset not found in app asset source: {}", path);
    }
    Err(err) => {
      debug_assert!(
        false,
        "failed to load icon asset \"{}\" from app asset source: {err}",
        path
      );
    }
  }
}

fn resolve_icon_path(name_or_path: &str) -> SharedString {
  custom_icon_path(name_or_path).unwrap_or_else(|| SharedString::from(name_or_path.to_owned()))
}

/// Registers a custom icon in the global registry.
///
/// Maps a custom name to an SVG asset path. Once registered, the icon can be
/// used anywhere by its custom name (name takes precedence over path
/// resolution). This writes the registry but does not refresh windows; prefer
/// [`register_icon_with_app`] for mid-session changes.
pub fn register_icon(name: impl Into<SharedString>, path: impl Into<SharedString>) {
  let name = name.into().to_string();
  let path = path.into();
  let mut registry = custom_icon_registry()
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  registry.insert(name, path);
  HAS_CUSTOM_ICONS.store(true, Ordering::Release);
}

/// [`register_icon`] plus a redraw of every window.
pub fn register_icon_with_app(
  name: impl Into<SharedString>, path: impl Into<SharedString>, cx: &mut App,
) {
  register_icon(name, path);
  cx.refresh_windows();
}

/// Unregisters a custom icon from the global registry.
///
/// Returns the previously registered path if found, or None if the icon
/// was not registered. This writes the registry but does not refresh windows;
/// prefer [`unregister_icon_with_app`] for mid-session changes.
pub fn unregister_icon(name: &str) -> Option<SharedString> {
  let mut registry = custom_icon_registry()
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  let removed = registry.remove(name);
  HAS_CUSTOM_ICONS.store(!registry.is_empty(), Ordering::Release);
  removed
}

/// [`unregister_icon`] plus a redraw of every window.
pub fn unregister_icon_with_app(name: &str, cx: &mut App) -> Option<SharedString> {
  let removed = unregister_icon(name);
  cx.refresh_windows();
  removed
}

/// Clears all custom icons from the registry.
///
/// This writes the registry but does not refresh windows; prefer
/// [`clear_custom_icons_with_app`] for mid-session changes.
pub fn clear_custom_icons() {
  let mut registry = custom_icon_registry()
    .write()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  registry.clear();
  HAS_CUSTOM_ICONS.store(false, Ordering::Release);
}

/// [`clear_custom_icons`] plus a redraw of every window.
pub fn clear_custom_icons_with_app(cx: &mut App) {
  clear_custom_icons();
  cx.refresh_windows();
}

/// Looks up a custom icon path by name.
///
/// Returns Some(path) if the icon is registered, or None otherwise.
pub fn custom_icon_path(name: &str) -> Option<SharedString> {
  if !HAS_CUSTOM_ICONS.load(Ordering::Acquire) {
    return None;
  }
  let registry = custom_icon_registry()
    .read()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  registry.get(name).cloned()
}

impl IconNamed for &str {
  fn path(self) -> SharedString {
    resolve_icon_path(self)
  }
}

impl IconNamed for String {
  fn path(self) -> SharedString {
    resolve_icon_path(&self)
  }
}

impl IconNamed for SharedString {
  fn path(self) -> SharedString {
    resolve_icon_path(self.as_ref())
  }
}

impl<T: IconNamed> From<T> for Icon {
  fn from(value: T) -> Self {
    Icon::build(value)
  }
}

include!(concat!(env!("OUT_DIR"), "/icon_names.rs"));

impl IconName {
  pub fn view(self, cx: &mut App) -> Entity<Icon> {
    Icon::build(self).view(cx)
  }
}

impl From<IconName> for AnyElement {
  fn from(val: IconName) -> Self {
    Icon::build(val).into_any_element()
  }
}

impl RenderOnce for IconName {
  fn render(self, _: &mut Window, _cx: &mut App) -> impl IntoElement {
    Icon::build(self)
  }
}

#[derive(IntoElement)]
/// SVG-based icon with customizable size, color, and rotation.
///
/// Icon renders as an inline SVG, defaulting to 1em size and inheriting text
/// color. Supports 3,000+ built-in icons from the [`IconName`] enum, or use
/// custom SVG paths. Can be rotated, resized, and colorized (or kept as
/// original SVG colors).
pub struct Icon {
  base: Svg,
  style: StyleRefinement,
  path: SharedString,
  text_color: Option<Hsla>,
  size: Option<Size>,
  /// Builder transformation (`rotate()`/`transform()`), applied at render
  /// time so it survives both the stateless and the stateful render path
  /// (the stateful path cannot move out of `self.base`).
  transformation: Option<Transformation>,
  colorized: bool,
}

impl Clone for Icon {
  fn clone(&self) -> Self {
    let mut this = Self::new_empty().path(self.path.clone());
    this.style = self.style.clone();
    this.transformation = self.transformation;
    this.size = self.size;
    this.text_color = self.text_color;
    this.colorized = self.colorized;
    this
  }
}

impl Icon {
  /// The base every icon starts from: no path (invisible), the default 1em
  /// chrome, and colorized enabled. Private so an empty-path icon can only be
  /// built through [`Icon::empty`] or a real source.
  fn new_empty() -> Self {
    Self {
      base: svg().flex_none().size_4(),
      style: StyleRefinement::default(),
      path: "".into(),
      text_color: None,
      size: None,
      transformation: None,
      colorized: true,
    }
  }

  /// Creates a new icon from an icon source.
  ///
  /// Accepts any [`IconNamed`]: an [`IconName`] variant (e.g.
  /// `IconName::Checkmark`, `IconName::Dismiss`) or a custom asset path as
  /// `&str` / `String` / [`SharedString`]. An `Icon` itself is not accepted;
  /// use the existing value directly instead of re-wrapping it.
  pub fn new(icon: impl IconNamed) -> Self {
    Self::build(icon)
  }

  fn build(name: impl IconNamed) -> Self {
    Self::new_empty().path(name.path())
  }

  /// Sets the SVG asset path for this icon.
  ///
  /// Can be a built-in icon name (resolved via IconName) or a custom asset
  /// path.
  pub fn path(mut self, path: impl Into<SharedString>) -> Self {
    self.path = path.into();
    self
  }

  /// Shared render body for the stateless ([`RenderOnce`]) and stateful
  /// ([`Render`]) trait paths, keeping the two from drifting apart. Icon
  /// state is passed field-by-field so the stateless path can move it out of
  /// `self` without cloning; the stateful path cannot move out of
  /// `&mut self` and passes a fresh `svg()` plus clones. Builder
  /// transformations live on the icon (see [`Icon::transform`]) and are
  /// re-applied here, which keeps them alive in both paths.
  #[allow(clippy::too_many_arguments)]
  fn render_inner(
    colorized: bool, text_color: Option<Hsla>, size: Option<Size>,
    transformation: Option<Transformation>, mut base: Svg, path: SharedString,
    style: StyleRefinement, window: &Window,
  ) -> AnyElement {
    let text_color = text_color.unwrap_or_else(|| window.text_style().color);
    let text_size = window.text_style().font_size.to_pixels(window.rem_size());
    let has_base_size = style.size.width.is_some() || style.size.height.is_some();

    // A non-colourised icon keeps the SVG's own colours, which gpui only
    // supports through `img`: the `Svg` element paints a monochrome alpha
    // mask tinted by `text_color`. `Img` has no `with_transformation`, so a
    // non-colourised icon with a `transform`/`rotate` renders through the
    // `Svg` path instead — it is tinted with `text_color` in that case, but
    // the transform is honoured rather than silently dropped.
    if colorized || transformation.is_some() {
      *base.style() = style;

      base
        .flex_shrink_0()
        .text_color(text_color)
        .when(!has_base_size, |this| this.size(text_size))
        .when_some(size, |this, size| this.size(size.icon_size()))
        .when_some(transformation, |this, transformation| {
          this.with_transformation(transformation)
        })
        .path(path)
        .into_any_element()
    } else {
      let mut base = img(path);
      *base.style() = style;

      base
        .flex_shrink_0()
        .when(!has_base_size, |this| this.size(text_size))
        .when_some(size, |this, size| this.size(size.icon_size()))
        .into_any_element()
    }
  }

  /// Creates a new Entity<Icon> for use as a stateful component in views.
  ///
  /// Useful when icon state needs to be managed within the app context.
  pub fn view(self, cx: &mut App) -> Entity<Icon> {
    cx.new(|_| self)
  }

  /// Applies a transformation (scale, rotate, translate) to the icon.
  ///
  /// Stored on the icon and applied at render time, so it works for both
  /// stateless icons and stateful `Entity<Icon>` views. Use for custom
  /// transforms beyond the [`Icon::rotate`] method.
  pub fn transform(mut self, transformation: gpui::Transformation) -> Self {
    self.transformation = Some(transformation);
    self
  }

  /// Returns an empty icon (no path, invisible).
  pub fn empty() -> Self {
    Self::new_empty()
  }

  /// Rotates the icon by the specified angle in radians.
  ///
  /// Example: `Icon::new(IconName::ChevronRight).rotate(gpui::radians(90.0_f32.
  /// to_radians()))`
  pub fn rotate(self, radians: impl Into<Radians>) -> Self {
    self.transform(Transformation::rotate(radians))
  }

  /// Controls whether the icon is colorized with the text color.
  ///
  /// When `true` (default), the icon inherits the text color from the context.
  /// When `false`, the icon retains its original SVG colors. A non-colorized
  /// icon that also carries a [`Icon::transform`]/[`Icon::rotate`] renders
  /// through the colorizing path (gpui's `Img` element cannot be transformed),
  /// so the transform applies but the original colors are dropped in that
  /// case.
  pub fn colorized(mut self, colorized: bool) -> Self {
    self.colorized = colorized;
    self
  }
}

impl Styled for Icon {
  fn style(&mut self) -> &mut StyleRefinement {
    &mut self.style
  }

  fn text_color(mut self, color: impl Into<Hsla>) -> Self {
    self.text_color = Some(color.into());
    self
  }
}

impl Sizable for Icon {
  fn with_size(mut self, size: impl Into<Size>) -> Self {
    self.size = Some(size.into());
    self
  }
}

impl RenderOnce for Icon {
  fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
    #[cfg(debug_assertions)]
    debug_validate_icon_path(&self.path, _cx);

    Self::render_inner(
      self.colorized,
      self.text_color,
      self.size,
      self.transformation,
      self.base,
      self.path,
      self.style,
      window,
    )
  }
}

impl From<Icon> for AnyElement {
  fn from(val: Icon) -> Self {
    val.into_any_element()
  }
}

impl Render for Icon {
  fn render(&mut self, window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
    #[cfg(debug_assertions)]
    debug_validate_icon_path(&self.path, _cx);

    Self::render_inner(
      self.colorized,
      self.text_color,
      self.size,
      self.transformation,
      svg(),
      self.path.clone(),
      self.style.clone(),
      window,
    )
  }
}

#[cfg(test)]
mod tests {
  use super::{Icon, IconName, IconNamed};

  /// The generated `IconName::path` values are compile-time asset paths built
  /// with `SharedString::new_static` (see `build.rs`), so constructing an icon
  /// does not allocate a fresh path string per render.
  #[test]
  fn every_builtin_icon_has_a_static_asset_path() {
    for icon in IconName::all() {
      let path = (*icon).path();
      assert!(
        path.starts_with("tech.woooo.woocraft/assets/icons/"),
        "{icon:?} -> {path}"
      );
      assert!(path.ends_with(".svg"), "{icon:?} -> {path}");
    }
  }

  /// `Clone` must keep every render-affecting field, in particular
  /// `colorized(false)` which the derived-style copy used to drop.
  #[test]
  fn clone_preserves_colorized_and_transformation() {
    let original = Icon::new(IconName::Checkmark)
      .colorized(false)
      .rotate(gpui::radians(90.0_f32.to_radians()));
    let cloned = original.clone();

    assert!(!cloned.colorized, "clone must preserve colorized(false)");
    assert!(
      cloned.transformation.is_some(),
      "clone must preserve the rotation transform"
    );
    assert_eq!(cloned.path, original.path);
    assert_eq!(cloned.size, original.size);
    assert_eq!(cloned.text_color, original.text_color);
  }

  /// `Icon::empty` is the only empty-path constructor now that `Icon` no
  /// longer implements `Default`.
  #[test]
  fn empty_icon_has_no_path_and_is_colorized() {
    let empty = Icon::empty();
    assert!(empty.path.is_empty());
    assert!(empty.colorized);
  }
}
