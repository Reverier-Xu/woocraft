//! Color value model: the public color-space types, the channel enum, and the
//! HCT <-> RGBA <-> hex conversion helpers every other submodule builds on.

use super::*;

/// RGBA color representation for the color picker.
///
/// All components (r, g, b, a) are in range 0.0..=1.0.
/// - `r`: Red channel (0.0 = no red, 1.0 = full red)
/// - `g`: Green channel (0.0 = no green, 1.0 = full green)
/// - `b`: Blue channel (0.0 = no blue, 1.0 = full blue)
/// - `a`: Alpha channel (0.0 = fully transparent, 1.0 = fully opaque)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPickerRgba {
  pub r: f32,
  pub g: f32,
  pub b: f32,
  pub a: f32,
}

/// HCT color representation for the color picker (the internal space).
///
/// HCT is what the design system reasons in, so the picker speaks it too: a
/// color is a hue, a chroma and a tone, and tone is the axis contrast is
/// measured on.
/// - `hue`: CAM16 hue in degrees (0.0..=360.0)
/// - `chroma`: CAM16 chroma (0.0 = grey; the sRGB gamut bounds it at roughly
///   130 depending on hue and tone)
/// - `tone`: CIE L* (0.0 = black, 100.0 = white). Unlike a perceptual
///   lightness, equal tone steps are equal contrast steps.
/// - `alpha`: Transparency (0.0 = transparent, 1.0 = opaque)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPickerHct {
  pub hue: f32,
  pub chroma: f32,
  pub tone: f32,
  pub alpha: f32,
}

/// HSLA color representation for the color picker.
///
/// Traditional hue/saturation/lightness color space. All components in range
/// 0.0..=1.0 (except hue which is 0.0..=360.0).
/// - `hue`: Color angle (0.0..=360.0; red=0, green=120, blue=240)
/// - `saturation`: Color purity (0.0 = gray, 1.0 = fully saturated)
/// - `lightness`: Brightness (0.0 = black, 0.5 = normal, 1.0 = white)
/// - `alpha`: Transparency (0.0 = transparent, 1.0 = opaque)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColorPickerHsla {
  pub hue: f32,
  pub saturation: f32,
  pub lightness: f32,
  pub alpha: f32,
}

/// Complete color value with all color space representations.
///
/// All four representations describe the same color, allowing consumers to pick
/// whatever format is most convenient. Conversions happen automatically when
/// the user changes any color parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorPickerValue {
  pub rgba_hex: SharedString,
  pub rgba: ColorPickerRgba,
  pub hct: ColorPickerHct,
  pub hsla: ColorPickerHsla,
}

/// Event emitted when the selected color changes.
///
/// Fired whenever the user adjusts any channel (2D gradient, hue/alpha sliders,
/// or hex input).
#[derive(Clone)]
pub enum ColorPickerEvent {
  Change(ColorPickerValue),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PickerChannel {
  Tone,
  Chroma,
  Hue,
  Alpha,
}

impl PickerChannel {
  pub(super) fn index(self) -> usize {
    match self {
      Self::Tone => 0,
      Self::Chroma => 1,
      Self::Hue => 2,
      Self::Alpha => 3,
    }
  }

  pub(super) fn id_label(self) -> &'static str {
    match self {
      Self::Tone => "Tone",
      Self::Chroma => "Chroma",
      Self::Hue => "Hue",
      Self::Alpha => "Alpha",
    }
  }

  pub(super) fn i18n_key(self) -> &'static str {
    match self {
      Self::Tone => "color_picker.tone",
      Self::Chroma => "color_picker.chroma",
      Self::Hue => "color_picker.hue",
      Self::Alpha => "color_picker.alpha",
    }
  }

  fn range(self) -> (f32, f32) {
    match self {
      Self::Tone => (0.0, TONE_MAX),
      Self::Chroma => (0.0, CHROMA_MAX),
      Self::Hue => (0.0, HUE_MAX),
      Self::Alpha => (0.0, 1.0),
    }
  }

  pub(super) fn value(self, color: ColorPickerHct) -> f32 {
    match self {
      Self::Tone => color.tone,
      Self::Chroma => color.chroma,
      Self::Hue => color.hue,
      Self::Alpha => color.alpha,
    }
  }

  pub(super) fn assign(self, color: &mut ColorPickerHct, value: f32) {
    let (min, max) = self.range();
    let value = value.clamp(min, max);
    match self {
      Self::Tone => color.tone = value,
      Self::Chroma => color.chroma = value,
      Self::Hue => color.hue = value,
      Self::Alpha => color.alpha = value,
    }
  }

  pub(super) fn normalized_value(self, color: ColorPickerHct) -> f32 {
    let (min, max) = self.range();
    let span = (max - min).max(f32::EPSILON);
    ((self.value(color) - min) / span).clamp(0.0, 1.0)
  }

  pub(super) fn value_from_ratio(self, ratio: f32) -> f32 {
    let (min, max) = self.range();
    min + (max - min) * ratio.clamp(0.0, 1.0)
  }

  /// Cache key for this channel's gradient table: the HCT components the
  /// gradient depends on, with the channel's own component zeroed because the
  /// gradient sweeps it across the full range.
  pub(super) fn gradient_cache_key(self, mut color: ColorPickerHct) -> ColorPickerHct {
    self.assign(&mut color, 0.0);
    color
  }
}

/// One precomputed segment of a channel gradient.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct ChannelGradientStop {
  pub(super) rgba: ColorPickerRgba,
  pub(super) out_of_gamut: bool,
}

/// Cached gradient color table for one channel.
pub(super) struct ChannelGradient {
  /// HCT snapshot the table was built from, as produced by
  /// [`PickerChannel::gradient_cache_key`].
  pub(super) key: ColorPickerHct,
  pub(super) colors: Arc<[ChannelGradientStop]>,
}

impl Default for ColorPickerHct {
  /// A medium-saturation blue at body-text tone.
  fn default() -> Self {
    Self {
      hue: 248.0,
      chroma: 48.0,
      tone: 45.0,
      alpha: 1.0,
    }
  }
}

/// Resolves one gradient segment: display color plus gamut warning flag.
fn resolve_gradient_stop(value: ColorPickerHct) -> ChannelGradientStop {
  let (rgba, out_of_gamut) = resolve_rgba(value);
  ChannelGradientStop { rgba, out_of_gamut }
}

/// Builds the gradient color table for `channel`, sweeping it across its full
/// range while keeping every other HCT component fixed.
pub(super) fn build_channel_gradient(
  channel: PickerChannel, value: ColorPickerHct,
) -> Vec<ChannelGradientStop> {
  let mut colors = Vec::with_capacity(GRADIENT_STEPS);
  for step in 0..GRADIENT_STEPS {
    let sample_ratio = (step as f32 + 0.5) / GRADIENT_STEPS as f32;
    let mut sample = value;
    channel.assign(&mut sample, channel.value_from_ratio(sample_ratio));
    colors.push(resolve_gradient_stop(sample));
  }
  colors
}

pub(super) fn sanitize_hct(value: ColorPickerHct) -> ColorPickerHct {
  ColorPickerHct {
    hue: value.hue.clamp(0.0, HUE_MAX),
    chroma: value.chroma.clamp(0.0, CHROMA_MAX),
    tone: value.tone.clamp(0.0, TONE_MAX),
    alpha: value.alpha.clamp(0.0, 1.0),
  }
}

/// The HCT color as the crate's type.
pub(super) fn to_hct(value: ColorPickerHct) -> Hct {
  let value = sanitize_hct(value);
  Hct::new(
    f64::from(value.hue),
    f64::from(value.chroma),
    Tone::new(f64::from(value.tone)),
  )
}

/// Whether the request fell outside the sRGB gamut.
///
/// The solver always returns a displayable color, so the honest signal is how
/// much chroma it had to give up: if the produced color carries meaningfully
/// less chroma than asked for, the request was out of gamut.
pub(super) fn is_out_of_gamut(value: ColorPickerHct) -> bool {
  let requested = f64::from(sanitize_hct(value).chroma);
  if requested < 0.5 {
    return false;
  }
  let produced = to_hct(value).chroma();
  requested - produced > 1.0
}

/// Converts `value` to a displayable sRGB color.
///
/// HCT has no out-of-gamut representation to clamp: the solver keeps hue and
/// tone and reduces chroma until the color fits, so this is a plain conversion
/// and the gamut flag is a report rather than a correction.
fn resolve_rgba(value: ColorPickerHct) -> (ColorPickerRgba, bool) {
  let value = sanitize_hct(value);
  let color = to_hct(value);
  let srgb = color.srgb();
  let rgba = ColorPickerRgba {
    r: srgb.r as f32,
    g: srgb.g as f32,
    b: srgb.b as f32,
    a: value.alpha,
  };
  (rgba, is_out_of_gamut(value))
}

pub(super) fn resolve_value(value: ColorPickerHct) -> ColorPickerValue {
  let value = sanitize_hct(value);
  let (clamped, _) = resolve_rgba(value);
  let hct = to_hct(value);
  let hsl = hct.hsl();

  let hsla = ColorPickerHsla {
    hue: normalize_degrees(hsl.h as f32),
    saturation: (hsl.s as f32).clamp(0.0, 1.0),
    lightness: (hsl.l as f32).clamp(0.0, 1.0),
    alpha: clamped.a,
  };

  ColorPickerValue {
    rgba_hex: rgba_to_hex(clamped).into(),
    rgba: clamped,
    hct: ColorPickerHct {
      hue: hct.hue() as f32,
      chroma: hct.chroma() as f32,
      tone: hct.tone().value() as f32,
      alpha: value.alpha,
    },
    hsla,
  }
}

fn normalize_degrees(value: f32) -> f32 {
  let mut value = value % 360.0;
  if value < 0.0 {
    value += 360.0;
  }
  value
}

pub(super) fn format_channel_value(channel: PickerChannel, value: f32) -> String {
  match channel {
    PickerChannel::Hue => format!("{value:.0} {}", t!("color_picker.hue_unit")),
    _ => format!("{value:.3}"),
  }
}

fn hex_digits(input: &str) -> &str {
  let input = input.trim();
  input.strip_prefix('#').unwrap_or(input)
}

fn is_hex_digits(text: &str) -> bool {
  !text.is_empty() && text.chars().all(|ch| ch.is_ascii_hexdigit())
}

pub(super) fn is_complete_eight_hex_input(input: &str) -> bool {
  let hex = hex_digits(input);
  hex.len() == 8 && is_hex_digits(hex)
}

pub(super) fn is_enter_committable_hex_input(input: &str) -> bool {
  let hex = hex_digits(input);
  matches!(hex.len(), 3 | 4 | 6 | 8) && is_hex_digits(hex)
}

pub(super) fn parse_hex_color(input: &str) -> Option<ColorPickerRgba> {
  // `Srgb::from_hex` accepts 3/4/6/8 hex digits with an optional leading `#`
  // and rejects any other length or non-hex characters — including multi-byte
  // input, whose byte length no longer matches its character count, so the
  // previous byte slicing here could panic.
  let srgb = woocraft_colors::Srgb::from_hex(input.trim())?;
  Some(ColorPickerRgba {
    r: srgb.r as f32,
    g: srgb.g as f32,
    b: srgb.b as f32,
    a: srgb.a as f32,
  })
}

pub(super) fn parse_complete_eight_hex_color(input: &str) -> Option<ColorPickerRgba> {
  // Only the full 8-digit RGBA form is accepted here; the length check keeps
  // shorter (3/6-digit) inputs from being resolved by `parse_hex_color`.
  if hex_digits(input).len() != 8 {
    return None;
  }
  parse_hex_color(input)
}

pub(super) fn hct_from_rgba(rgba: ColorPickerRgba, fallback_hue: f32) -> ColorPickerHct {
  let srgb = woocraft_colors::Srgb::with_alpha(
    f64::from(rgba.r),
    f64::from(rgba.g),
    f64::from(rgba.b),
    f64::from(rgba.a),
  );
  let hct = Hct::from_srgb(srgb);

  // A neutral has no hue of its own, so keep the hue the user was editing
  // instead of letting the conversion snap it to an arbitrary angle.
  let hue = if hct.chroma() < 0.5 {
    normalize_degrees(fallback_hue)
  } else {
    hct.hue() as f32
  };

  ColorPickerHct {
    hue,
    chroma: hct.chroma() as f32,
    tone: hct.tone().value() as f32,
    alpha: rgba.a,
  }
}

pub(super) fn rgba_to_hex(rgba: ColorPickerRgba) -> String {
  let srgb = woocraft_colors::Srgb::with_alpha(
    f64::from(rgba.r),
    f64::from(rgba.g),
    f64::from(rgba.b),
    f64::from(rgba.a),
  );
  let (r, g, b) = srgb.to_rgb8();
  let a = (srgb.a.clamp(0.0, 1.0) * 255.0).round() as u8;
  format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
}
