//! Style utilities and trait extensions for layout, typography, and styling:
//! [`PixelsExt`] for `Pixels` conversions, [`h_flex`]/[`v_flex`] for flex
//! layouts, and the style traits. Font configuration lives in [`super::fonts`].
//!
//! # Rem-based sizing
//!
//! Every size other than a border width is in `rem` — spacing, gaps,
//! dimensions, radii, font sizes, icon sizes — so changing the window root font
//! size scales the whole UI, text metrics included. Three kinds of value stay
//! in pixels: border widths, which must remain device-crisp; box shadows,
//! because GPUI's [`BoxShadow`] stores pixels; and runtime geometry measured
//! from text shaping, canvas paths, drag positions and device-pixel snapping,
//! which scales indirectly through the `rem`-derived font size.

use gpui::{
  AbsoluteLength, Corners, DefiniteLength, Div, Edges, Pixels, Refineable, Rems, StyleRefinement,
  Styled, div, px, rems,
};
use serde::{Deserialize, Serialize};

use super::fonts::default_font;

/// Converts [`Pixels`] to primitive float values.
pub trait PixelsExt {
  /// Converts Pixels to f32.
  fn as_f32(&self) -> f32;

  /// Converts Pixels to f64.
  fn as_f64(&self) -> f64;
}

impl PixelsExt for Pixels {
  fn as_f32(&self) -> f32 {
    f32::from(*self)
  }

  fn as_f64(&self) -> f64 {
    f64::from(*self)
  }
}

/// Arithmetic helpers for [`Rems`] that GPUI does not provide. GPUI implements
/// only `Rems * Pixels`, so scaling a rem length by a scalar factor is an
/// explicit [`RemsExt::scale`] method.
pub trait RemsExt {
  /// Multiplies this rem length by a scalar `factor`.
  fn scale(self, factor: f32) -> Rems;

  /// Returns the smaller of the two rem lengths.
  fn min(self, other: Rems) -> Rems;

  /// Returns the larger of the two rem lengths.
  fn max(self, other: Rems) -> Rems;
}

impl RemsExt for Rems {
  #[inline]
  fn scale(self, factor: f32) -> Rems {
    rems(self.0 * factor)
  }

  #[inline]
  fn min(self, other: Rems) -> Rems {
    if other.0 < self.0 { other } else { self }
  }

  #[inline]
  fn max(self, other: Rems) -> Rems {
    if other.0 > self.0 { other } else { self }
  }
}

/// Returns a default-styled `Div` in horizontal flex layout mode: children are
/// laid out left-to-right, in the default locale-appropriate font.
#[inline(always)]
pub fn h_flex() -> Div {
  div().h_flex().font(default_font())
}

/// Returns a default-styled `Div` in vertical flex layout mode: children are
/// laid out top-to-bottom, in the default locale-appropriate font.
#[inline(always)]
pub fn v_flex() -> Div {
  div().v_flex().font(default_font())
}

/// Keep the caller's radius and unit on exposed corners only.
pub(crate) fn masked_radii<L>(corners: Corners<bool>, radius: L) -> Corners<L>
where
  L: Copy + Default + std::fmt::Debug + PartialEq, {
  corners.map(|&rounded| if rounded { radius } else { L::default() })
}

macro_rules! font_weight {
  ($fn:ident, $const:ident) => {
    #[inline]
    fn $fn(self) -> Self {
      self.font_weight(gpui::FontWeight::$const)
    }
  };
}

/// Extends [`gpui::Styled`] with common style helpers.
pub trait StyledExt: Styled + Sized {
  fn refine_style(mut self, style: &StyleRefinement) -> Self {
    self.style().refine(style);
    self
  }

  #[inline(always)]
  fn h_flex(self) -> Self {
    self.flex().flex_row().items_center()
  }

  #[inline(always)]
  fn v_flex(self) -> Self {
    self.flex().flex_col()
  }

  fn paddings<L>(self, paddings: impl Into<Edges<L>>) -> Self
  where
    L: Into<DefiniteLength> + Clone + Default + std::fmt::Debug + PartialEq, {
    let paddings = paddings.into();
    self
      .pt(paddings.top.into())
      .pb(paddings.bottom.into())
      .pl(paddings.left.into())
      .pr(paddings.right.into())
  }

  fn margins<L>(self, margins: impl Into<Edges<L>>) -> Self
  where
    L: Into<DefiniteLength> + Clone + Default + std::fmt::Debug + PartialEq, {
    let margins = margins.into();
    self
      .mt(margins.top.into())
      .mb(margins.bottom.into())
      .ml(margins.left.into())
      .mr(margins.right.into())
  }

  font_weight!(font_thin, THIN);
  font_weight!(font_extralight, EXTRA_LIGHT);
  font_weight!(font_light, LIGHT);
  font_weight!(font_normal, NORMAL);
  font_weight!(font_medium, MEDIUM);
  font_weight!(font_semibold, SEMIBOLD);
  font_weight!(font_bold, BOLD);
  font_weight!(font_extrabold, EXTRA_BOLD);
  font_weight!(font_black, BLACK);

  fn corner_radius<L>(self, radius: Corners<L>) -> Self
  where
    L: Into<AbsoluteLength> + Clone + std::fmt::Debug + Default + PartialEq, {
    self
      .rounded_tl(radius.top_left)
      .rounded_tr(radius.top_right)
      .rounded_bl(radius.bottom_left)
      .rounded_br(radius.bottom_right)
  }

  #[inline(always)]
  fn center(self) -> Self {
    self.items_center().justify_center()
  }

  #[inline(always)]
  fn v_center(self) -> Self {
    self.justify_center()
  }

  #[inline(always)]
  fn h_center(self) -> Self {
    self.items_center()
  }
}

impl<E: Styled> StyledExt for E {}

/// Component sizing scale ordered `Small < Medium < Large`; the derived [`Ord`]
/// matches the variant order, which [`Size::max`]/[`Size::min`] rely on.
///
/// [`Size`] owns the *component and container tier* geometry (text/icon size,
/// control height, padding, gap, radius, border) per step. Global
/// surface/container radii, spacing, elevation and semantic tokens belong to
/// [`crate::Theme`]; the two stay coherent because `Theme::radius` equals
/// `Size::Medium::component_radius()` and `Theme::radius_container` equals
/// `Size::Medium::container_radius()`.
#[derive(Clone, Default, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Deserialize, Serialize)]
pub enum Size {
  Small,
  #[default]
  Medium,
  Large,
}

impl Size {
  pub fn as_str(&self) -> &'static str {
    match self {
      Size::Small => "sm",
      Size::Medium => "md",
      Size::Large => "lg",
    }
  }

  pub fn parse(size: &str) -> Self {
    match size.to_lowercase().as_str() {
      "sm" | "small" => Size::Small,
      "md" | "medium" => Size::Medium,
      "lg" | "large" => Size::Large,
      _ => Size::Medium,
    }
  }

  /// `factor` ems: a length that is `factor ×` this tier's font size.
  ///
  /// GPUI has no native `em` unit, so component-internal metrics are computed
  /// as multiples of [`Size::text_size`] in Rust. `1em` is the tier font size
  /// and `2em` the single-line component height, which keeps every internal gap
  /// and padding proportional to the component's own text.
  ///
  /// Vertical padding is derived from the line height, not from a fixed `em`
  /// multiple, so that a component's border box holds
  /// `line_height + 2 * component_py_for_line_height(line_height) + 2px ==
  /// component_height` for any line height the text kernel asks for.
  #[inline]
  pub fn em(&self, factor: f32) -> Rems {
    rems(self.text_size().0 * factor)
  }

  /// Font size for this size step, and the base of [`Size::em`]: 0.75rem /
  /// 1rem / 1.25rem for Small / Medium / Large (12/16/20px at the default
  /// `1rem = 16px` root size).
  #[inline]
  pub fn text_size(&self) -> Rems {
    match self {
      Size::Small => rems(0.75),
      Size::Medium => rems(1.),
      Size::Large => rems(1.25),
    }
  }

  #[inline]
  pub fn icon_size(&self) -> Rems {
    self.text_size()
  }

  /// Target single-line border-box height: `2em`.
  #[inline]
  pub fn component_height(&self) -> Rems {
    self.em(2.)
  }

  #[inline]
  pub fn container_height(&self) -> Rems {
    match self {
      Size::Small => rems(2.),
      Size::Medium => rems(2.5),
      Size::Large => rems(3.),
    }
  }

  #[inline]
  pub fn multiline_container_height(&self, lines: u32) -> Rems {
    let lines = lines.max(1) as f32;
    rems(self.container_height().0 * lines)
  }

  #[inline]
  pub fn component_radius(&self) -> Rems {
    self.em(0.25)
  }

  #[inline]
  pub fn container_radius(&self) -> Rems {
    match self {
      Size::Small => rems(0.25),
      Size::Medium => rems(0.375),
      Size::Large => rems(0.5),
    }
  }

  /// Horizontal (left/right) container padding: a flat 0.25rem, so containers
  /// align on the absolute rem grid independent of the inner font.
  #[inline]
  pub fn container_px(&self) -> Rems {
    rems(0.25)
  }

  /// Vertical (top/bottom) container padding: a flat 0.25rem. A container
  /// closes on `container_height` because its inner content is a full-size
  /// component (`2em` = `component_height`), so `2em + 2 × 0.25rem = 2.5rem` at
  /// Medium.
  #[inline]
  pub fn container_py(&self) -> Rems {
    rems(0.25)
  }

  #[inline]
  pub fn table_row_height(&self) -> Rems {
    self.component_height()
  }

  pub fn smaller(&self) -> Self {
    match self {
      Size::Small => Size::Small,
      Size::Medium => Size::Small,
      Size::Large => Size::Medium,
    }
  }

  pub fn larger(&self) -> Self {
    match self {
      Size::Small => Size::Medium,
      Size::Medium => Size::Large,
      Size::Large => Size::Large,
    }
  }

  /// Returns the larger of the two sizes (`Small < Medium < Large`).
  pub fn max(&self, other: Self) -> Self {
    if other > *self { other } else { *self }
  }

  /// Returns the smaller of the two sizes (`Small < Medium < Large`).
  pub fn min(&self, other: Self) -> Self {
    if other < *self { other } else { *self }
  }

  /// The border width a component declares: `0.0625rem`, one pixel at the
  /// default root size.
  ///
  /// A `rem`, not an absolute pixel. The padding that gives the border back is
  /// a `rem` subtraction, so the two cancel only while they share a unit:
  /// `border_1()` is an absolute 1px, which equals `0.0625rem` at a 16px root
  /// and nowhere else, leaving every component off `component_height` by up to
  /// a quarter pixel per side at any other root size.
  #[inline]
  pub fn component_border(&self) -> Rems {
    rems(0.0625)
  }

  /// Horizontal component padding: `0.5em - 1px`, the same reservation as
  /// [`Self::component_py`] makes at the `1em` line height. The 1px border
  /// `component_size` declares is part of the box, so the padding gives it back
  /// and content sits the same distance from every edge. A taller line height
  /// shrinks the vertical padding only, since the horizontal inset has no line
  /// height to follow.
  #[inline]
  pub fn component_px(&self) -> Rems {
    rems(self.em(0.5).0 - self.component_border().0)
  }

  /// The line height a text-bearing component uses: `1.5em`.
  ///
  /// See [`Self::text_line_height_at`] for the pixel-exact form.
  #[inline]
  pub fn text_line_height(&self) -> Rems {
    self.em(1.5)
  }

  /// The line height in whole device pixels at `rem_size`.
  ///
  /// `1.5em` is a half pixel at every odd root size (19.5px at a 13px root,
  /// 22.5 at 15, …) and gpui rounds it before laying text out. Deriving the
  /// padding from the unrounded value therefore leaves the box half a pixel
  /// short of `component_height` at exactly those sizes, which is what makes a
  /// field and a button disagree by 0.5–1px in the same row. Rounding here
  /// first keeps the padding, the border and the line height on one grid.
  #[inline]
  pub fn text_line_height_at(&self, rem_size: Pixels) -> Rems {
    rems((self.text_line_height().0 * f32::from(rem_size)).round() / f32::from(rem_size))
  }

  /// The height of a text caret in the line box of `line_height`: that box
  /// less 2px, so the caret reads as a caret rather than as a filled block and
  /// keeps a pixel of air above and below.
  ///
  /// Takes the line height the caller laid out with, rather than recomputing
  /// one: the text field and the code editor sit in the same box, so they
  /// must both pass the same number in. A caret sized to the font
  /// instead of to the line reads as too short next to its own text.
  #[inline]
  pub fn caret_height(&self, line_height: Pixels) -> Pixels {
    (line_height - px(2.)).max(px(1.))
  }

  /// Vertical padding that makes the content box exactly `line_height` tall
  /// inside a `component_height` border box, floored at 0.
  ///
  /// The border and this padding are both `rem`, so the padding pays back
  /// exactly what the border costs at any root size; the invariant
  /// `line_height + 2 * py + 2 * border == component_height` then holds in
  /// `rem` arithmetic. Callers pass the *rounded* line height (see
  /// [`Self::text_line_height_at`]) so the text itself fits the content box.
  #[inline]
  pub fn component_py_for_line_height(&self, line_height: Rems) -> Rems {
    let py = (self.component_height().0 - line_height.0) / 2. - self.component_border().0;
    rems(py.max(0.))
  }

  /// Vertical component padding for the `1em` line height: `0.5em - 1px`, so a
  /// single-line component with a 1px border closes on `component_height`
  /// (`2em`): `1em + 2*(0.5em - 1px) + 2*1px = 2em`. Height is never fixed, so
  /// multi-line content simply grows.
  #[inline]
  pub fn component_py(&self) -> Rems {
    self.component_py_for_line_height(self.text_size())
  }

  #[inline]
  pub fn component_padding(&self) -> Edges<Rems> {
    let px = self.component_px();
    Edges {
      top: self.component_py(),
      bottom: self.component_py(),
      left: px,
      right: px,
    }
  }

  #[inline]
  pub fn container_padding(&self) -> Edges<Rems> {
    let px = self.container_px();
    Edges {
      top: self.container_py(),
      bottom: self.container_py(),
      left: px,
      right: px,
    }
  }

  /// Spacing between inner components in a Container (container-level): a flat
  /// 0.25rem so containers align on the absolute grid.
  #[inline]
  pub fn container_gap(&self) -> Rems {
    rems(0.25)
  }

  /// Spacing between inner elements in a component (component-level): `0.5em`.
  #[inline]
  pub fn component_gap(&self) -> Rems {
    self.em(0.5)
  }

  /// Height system for interactive tracks/sliders: `1.25em`.
  #[inline]
  pub fn track_height(&self) -> Rems {
    self.em(1.25)
  }

  /// Slider thumb size: `1em` (equals the tier font size).
  #[inline]
  pub fn thumb_size(&self) -> Rems {
    self.text_size()
  }

  /// Track/slider thickness: `0.125em`.
  #[inline]
  pub fn track_thickness(&self) -> Rems {
    self.em(0.125)
  }

  /// Badge dot size: `0.375em`.
  #[inline]
  pub fn badge_dot_size(&self) -> Rems {
    self.em(0.375)
  }

  /// Circular progress bar diameter (based on container height)
  #[inline]
  pub fn circle_diameter(&self) -> Rems {
    self.container_height()
  }
}

pub trait Selectable: Sized {
  fn selected(self, selected: bool) -> Self;
  fn is_selected(&self) -> bool;

  fn secondary_selected(self, _: bool) -> Self {
    self
  }
}

pub trait Disableable {
  fn disabled(self, disabled: bool) -> Self;
}

pub trait Sizable: Sized {
  fn with_size(self, size: impl Into<Size>) -> Self;

  #[inline(always)]
  fn small(self) -> Self {
    self.with_size(Size::Small)
  }

  #[inline(always)]
  fn medium(self) -> Self {
    self.with_size(Size::Medium)
  }

  #[inline(always)]
  fn large(self) -> Self {
    self.with_size(Size::Large)
  }
}

pub trait StyleSized<T: Styled> {
  fn component_size(self, size: Size) -> Self;
  fn component_size_with_line_height(self, size: Size, line_height: Rems) -> Self;
  fn component_pl(self, size: Size) -> Self;
  fn component_pr(self, size: Size) -> Self;
  fn component_px(self, size: Size) -> Self;
  fn component_py(self, size: Size) -> Self;
  fn component_border(self, size: Size) -> Self;
  fn component_h(self, size: Size) -> Self;
  fn component_min_h(self, size: Size) -> Self;
  fn component_rounded(self, size: Size) -> Self;
  fn container_h(self, size: Size) -> Self;
  fn container_min_h(self, size: Size) -> Self;
  fn container_multiline_h(self, size: Size, lines: u32) -> Self;
  fn container_rounded(self, size: Size) -> Self;
  fn container_px(self, size: Size) -> Self;
  fn container_py(self, size: Size) -> Self;
  fn container_size(self, size: Size) -> Self;
  fn container_gap(self, size: Size) -> Self;
  fn container_gap_x(self, size: Size) -> Self;
  fn container_gap_y(self, size: Size) -> Self;
  fn component_gap(self, size: Size) -> Self;
  fn list_size(self, size: Size) -> Self;
  fn size_with(self, size: Size) -> Self;
  fn component_padding(self, size: Size) -> Self;
  fn container_padding(self, size: Size) -> Self;
}

impl<T: Styled> StyleSized<T> for T {
  #[inline]
  fn component_size(self, size: Size) -> Self {
    self.component_size_with_line_height(size, size.text_size())
  }

  #[inline]
  fn component_size_with_line_height(self, size: Size, line_height: Rems) -> Self {
    // A component is a **border box**: `component_height` is the outer height,
    // border included. gpui lays out content-box, so a 1px border eats into the
    // content unless the padding pays for it — `component_py_for_line_height`
    // gives back 1px per side for that reason, and only closes on
    // `component_height` while the border is really there:
    // `line_height + 2 * py + 2px == component_height`. Declaring it here keeps
    // every component's box identical and leaves variants a quad to colour; the
    // colour is transparent by default.
    self
      .component_px(size)
      .py(size.component_py_for_line_height(line_height))
      .component_rounded(size)
      .component_border(size)
      .line_height(line_height)
  }

  #[inline]
  fn component_pl(self, size: Size) -> Self {
    self.pl(size.component_px())
  }

  #[inline]
  fn component_pr(self, size: Size) -> Self {
    self.pr(size.component_px())
  }

  #[inline]
  fn component_px(self, size: Size) -> Self {
    self.px(size.component_px())
  }

  #[inline]
  fn component_py(self, size: Size) -> Self {
    self.py(size.component_py())
  }

  #[inline]
  fn component_border(self, size: Size) -> Self {
    // `rem`, not `px`: the padding that pays the border back is a `rem`
    // subtraction, so the two only cancel in the same unit.
    self.border(size.component_border())
  }

  #[inline]
  fn component_h(self, size: Size) -> Self {
    // `component_height` is the *outer* height, and `h()` already means the
    // outer height: gpui takes the border out of the content box itself. So
    // this is the whole value, not `component_height` minus the border.
    self.h(size.component_height())
  }

  #[inline]
  fn component_min_h(self, size: Size) -> Self {
    self.min_h(size.component_height())
  }

  #[inline]
  fn component_rounded(self, size: Size) -> Self {
    self.rounded(size.component_radius())
  }

  #[inline]
  fn container_h(self, size: Size) -> Self {
    self.h(size.container_height())
  }

  #[inline]
  fn container_min_h(self, size: Size) -> Self {
    self.min_h(size.container_height())
  }

  #[inline]
  fn container_multiline_h(self, size: Size, lines: u32) -> Self {
    self.h(size.multiline_container_height(lines))
  }

  #[inline]
  fn container_rounded(self, size: Size) -> Self {
    self.rounded(size.container_radius())
  }

  #[inline]
  fn container_px(self, size: Size) -> Self {
    self.px(size.container_px())
  }

  #[inline]
  fn container_py(self, size: Size) -> Self {
    self.py(size.container_py())
  }

  #[inline]
  fn container_size(self, size: Size) -> Self {
    self
      .container_px(size)
      .container_py(size)
      .container_min_h(size)
  }

  #[inline]
  fn container_gap(self, size: Size) -> Self {
    self.gap(size.container_gap())
  }

  #[inline]
  fn container_gap_x(self, size: Size) -> Self {
    self.gap_x(size.container_gap())
  }

  #[inline]
  fn container_gap_y(self, size: Size) -> Self {
    self.gap_y(size.container_gap())
  }

  #[inline]
  fn component_gap(self, size: Size) -> Self {
    self.gap(size.component_gap())
  }

  #[inline]
  fn list_size(self, size: Size) -> Self {
    self
      .px(size.component_px())
      .py(size.component_py())
      .container_h(size)
      .text_size(size.text_size())
  }

  #[inline]
  fn size_with(self, size: Size) -> Self {
    self.size(size.icon_size())
  }

  #[inline]
  fn component_padding(self, size: Size) -> Self {
    self.paddings(size.component_padding())
  }

  #[inline]
  fn container_padding(self, size: Size) -> Self {
    self.paddings(size.container_padding())
  }
}

use crate::base::theme::{ShadowLevel, Theme};

pub trait CardStyle: Styled + Sized {
  /// Bordered card surface. Reserved for components/popovers that must read as
  /// a raised panel; layout containers use [`CardStyle::container_style`].
  #[inline]
  fn card_style(self, theme: &Theme) -> Self {
    self
      .bg(theme.card)
      .text_color(theme.card_foreground)
      .border_1()
      .border_color(theme.border)
      .rounded(theme.radius_container)
  }

  /// Borderless container surface. Layout containers carry no border per the
  /// design rules; add an explicit 1px `Divider` element when separation is
  /// needed.
  #[inline]
  fn container_style(self, theme: &Theme) -> Self {
    self
      .bg(theme.card)
      .text_color(theme.card_foreground)
      .rounded(theme.radius_container)
  }

  /// Floating surface elevated by a named [`ShadowLevel`].
  ///
  /// The shadow is resolved against the theme's elevation ramp with black ink
  /// and converted to device pixels with `rem_size`, so the lift reads the same
  /// in light and dark and scales with the root font size.
  #[inline]
  fn elevated_style(self, theme: &Theme, level: ShadowLevel, rem_size: Pixels) -> Self {
    self
      .container_style(theme)
      .shadow(vec![theme.box_shadow(level, rem_size)])
      .border_1()
      .border_color(theme.border)
  }

  /// Floating popover surface: a raised panel at the `Sm` elevation.
  #[inline]
  fn popover_style(self, theme: &Theme, rem_size: Pixels) -> Self {
    self.elevated_style(theme, ShadowLevel::Sm, rem_size)
  }

  /// Floating menu/dropdown surface: a raised panel at the `Md` elevation.
  #[inline]
  fn menu_style(self, theme: &Theme, rem_size: Pixels) -> Self {
    self.elevated_style(theme, ShadowLevel::Md, rem_size)
  }

  #[inline]
  fn tooltip_style(self, theme: &Theme, rem_size: Pixels) -> Self {
    self.popover_style(theme, rem_size).rounded(theme.radius)
  }
}

impl<E: Styled> CardStyle for E {}

#[cfg(test)]
mod tests {
  use gpui::{px, rems};

  use super::Size;

  #[test]
  fn test_size_max_min() {
    assert_eq!(Size::Small.min(Size::Medium), Size::Small);
    assert_eq!(Size::Medium.min(Size::Large), Size::Medium);
    assert_eq!(Size::Large.min(Size::Small), Size::Small);
    assert_eq!(Size::Medium.min(Size::Medium), Size::Medium);

    assert_eq!(Size::Small.max(Size::Medium), Size::Medium);
    assert_eq!(Size::Medium.max(Size::Large), Size::Large);
    assert_eq!(Size::Large.max(Size::Small), Size::Large);
    assert_eq!(Size::Medium.max(Size::Medium), Size::Medium);
  }

  #[test]
  fn test_size_as_str() {
    assert_eq!(Size::Small.as_str(), "sm");
    assert_eq!(Size::Medium.as_str(), "md");
    assert_eq!(Size::Large.as_str(), "lg");
  }

  #[test]
  fn test_size_from_str() {
    assert_eq!(Size::parse("sm"), Size::Small);
    assert_eq!(Size::parse("small"), Size::Small);
    assert_eq!(Size::parse("md"), Size::Medium);
    assert_eq!(Size::parse("medium"), Size::Medium);
    assert_eq!(Size::parse("lg"), Size::Large);
    assert_eq!(Size::parse("large"), Size::Large);
    assert_eq!(Size::parse("unknown"), Size::Medium);

    assert_eq!(Size::parse("xs"), Size::Medium);
    assert_eq!(Size::parse("xsmall"), Size::Medium);

    assert_eq!(Size::parse("SMALL"), Size::Small);
    assert_eq!(Size::parse("Md"), Size::Medium);
  }

  #[test]
  fn test_size_metrics() {
    assert_eq!(Size::Small.text_size(), rems(0.75));
    assert_eq!(Size::Medium.text_size(), rems(1.));
    assert_eq!(Size::Large.text_size(), rems(1.25));

    assert_eq!(Size::Small.icon_size(), rems(0.75));
    assert_eq!(Size::Medium.icon_size(), rems(1.));
    assert_eq!(Size::Large.icon_size(), rems(1.25));

    assert_eq!(Size::Small.component_height(), rems(1.5));
    assert_eq!(Size::Medium.component_height(), rems(2.));
    assert_eq!(Size::Large.component_height(), rems(2.5));

    assert_eq!(Size::Small.container_height(), rems(2.));
    assert_eq!(Size::Medium.container_height(), rems(2.5));
    assert_eq!(Size::Large.container_height(), rems(3.));

    assert_eq!(Size::Medium.multiline_container_height(1), rems(2.5));
    assert_eq!(Size::Medium.multiline_container_height(2), rems(5.));

    assert_eq!(Size::Small.component_radius(), rems(0.1875));
    assert_eq!(Size::Medium.component_radius(), rems(0.25));
    assert_eq!(Size::Large.component_radius(), rems(0.3125));

    assert_eq!(Size::Small.container_radius(), rems(0.25));
    assert_eq!(Size::Medium.container_radius(), rems(0.375));
    assert_eq!(Size::Large.container_radius(), rems(0.5));

    // The horizontal inset matches the vertical one: both give the 1px border
    // back, so content sits the same distance from every edge.
    assert_eq!(Size::Small.component_px(), rems(0.3125));
    assert_eq!(Size::Medium.component_px(), rems(0.4375));
    assert_eq!(Size::Large.component_px(), rems(0.5625));

    assert_eq!(Size::Small.component_py(), rems(0.3125));
    assert_eq!(Size::Medium.component_py(), rems(0.4375));
    assert_eq!(Size::Large.component_py(), rems(0.5625));

    // `component_py` is the `1em` line-height special case, so deriving it from
    // the line height must reproduce the pinned numbers exactly.
    for size in [Size::Small, Size::Medium, Size::Large] {
      assert_eq!(
        size.component_py(),
        size.component_py_for_line_height(size.text_size())
      );
    }

    let padding = Size::Medium.component_padding();
    assert_eq!(padding.top, rems(0.4375));
    assert_eq!(padding.bottom, rems(0.4375));
    assert_eq!(padding.left, rems(0.4375));
    assert_eq!(padding.right, rems(0.4375));
    assert_eq!(
      padding.left, padding.top,
      "a component's inset is the same on every side"
    );
  }

  #[test]
  fn test_text_line_height() {
    assert_eq!(Size::Small.text_line_height(), rems(1.125));
    assert_eq!(Size::Medium.text_line_height(), rems(1.5));
    assert_eq!(Size::Large.text_line_height(), rems(1.875));
  }

  #[test]
  fn test_component_py_closes_on_component_height() {
    // A component is a 1px border box, so the 2px is the top and bottom border:
    // `line_height + 2 * py + 2px == component_height`.
    let border = rems(2. * Size::Medium.component_border().0);
    for size in [Size::Small, Size::Medium, Size::Large] {
      for factor in [1., 1.5] {
        let line_height = size.em(factor);
        let py = size.component_py_for_line_height(line_height);
        assert_eq!(
          line_height + rems(2. * py.0) + border,
          size.component_height()
        );
      }

      // A `2em` line height is as tall as the whole box, so closing on
      // `component_height` would need negative padding: the floor at 0 wins and
      // the box grows by the border instead of shrinking below it.
      let line_height = size.em(2.);
      let py = size.component_py_for_line_height(line_height);
      assert_eq!(py, rems(0.));
      assert_eq!(
        line_height + rems(2. * py.0) + border,
        size.component_height() + border,
        "the floor wins at a 2em line height"
      );
    }
  }

  /// The box closes on `component_height` at any root size, not just 16px.
  ///
  /// The padding pays the border back in `rem`, so the two cancel whatever the
  /// root size is — provided the border is a `rem` too. With an absolute 1px
  /// border the box missed by up to a quarter pixel per side at every root
  /// other than 16, which is how a field and a button in one row ended up a
  /// pixel apart.
  #[test]
  fn the_component_box_closes_at_every_root_size() {
    for rem_size in [11., 12., 13., 14., 15., 16., 17., 18., 20., 24.] {
      let rem_px = px(rem_size);
      for size in [Size::Small, Size::Medium, Size::Large] {
        // The rounded line height is what the text actually gets.
        let line_height = size.text_line_height_at(rem_px);
        let py = size.component_py_for_line_height(line_height);

        // The border the component declares, pinned to a `rem` rather than to
        // whatever `component_border` currently returns: asserting the helper
        // against itself would pass no matter what it returns.
        let border = size.component_border();
        assert_eq!(
          border,
          rems(0.0625),
          "the border is a rem, so the padding's rem subtraction cancels it"
        );

        let total = line_height.0 + 2. * py.0 + 2. * border.0;
        assert!(
          (total - size.component_height().0).abs() < 1e-6,
          "root {rem_size}px, {size:?}: {total} != {}",
          size.component_height().0
        );

        // And in whole pixels, whenever the target height itself is whole:
        // `Small` and `Large` are `0.75em` / `1.25em` wide, so at an odd root
        // their `2em` box is a half pixel by construction and no padding can
        // change that.
        let total_px = total * rem_size;
        let target_px = size.component_height().0 * rem_size;
        if (target_px - target_px.round()).abs() < 1e-4 {
          assert!(
            (total_px - total_px.round()).abs() < 1e-4,
            "root {rem_size}px, {size:?}: {total_px}px is not a whole pixel"
          );
        }
      }
    }
  }

  #[test]
  fn test_component_py_for_1_5em_line_height() {
    // Small:  (1.5rem - 1.125rem) / 2 - 0.0625rem = 0.125rem
    // Medium: (2rem - 1.5rem) / 2 - 0.0625rem = 0.1875rem
    // Large:  (2.5rem - 1.875rem) / 2 - 0.0625rem = 0.25rem
    assert_eq!(
      Size::Small.component_py_for_line_height(Size::Small.text_line_height()),
      rems(0.125)
    );
    assert_eq!(
      Size::Medium.component_py_for_line_height(Size::Medium.text_line_height()),
      rems(0.1875)
    );
    assert_eq!(
      Size::Large.component_py_for_line_height(Size::Large.text_line_height()),
      rems(0.25)
    );
  }
}
