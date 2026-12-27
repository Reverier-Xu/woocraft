//! HCT tone: CIE L\*, the axis that makes contrast predictable.

use std::{
  fmt,
  ops::{Add, Sub},
};

/// A CIE L\* value, in `0.0..=100.0`, named "tone" as in HCT.
///
/// Tone is a fixed function of relative luminance `Y`:
///
/// ```text
/// Y = 100 * f((T + 16) / 116),  f(t) = t^3 if t^3 > 216/24389 else (116t - 16) / (24389/27)
/// ```
///
/// Since `Y` and tone determine each other, a pair of tones determines the
/// contrast ratio regardless of hue or chroma. Their difference alone does
/// not: tones 0 and 50 clear 4.5:1, but tones 50 and 100 fall just short.
/// Use [`crate::Contrast::contrasting_tone`] to solve for a specific ratio.
///
/// The type exists so a tone cannot be confused with a chroma or an angle. It
/// is `Copy`, ordered, and clamps on construction.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Tone(f64);

impl Tone {
  /// Smallest representable tone.
  pub const MIN: Self = Self(0.0);
  /// Largest representable tone.
  pub const MAX: Self = Self(100.0);

  /// A tone clamped into `0.0..=100.0`.
  ///
  /// Non-finite input becomes [`Tone::MIN`], so a division by zero upstream
  /// cannot smuggle a `NaN` into a palette.
  pub fn new(value: f64) -> Self {
    if value.is_finite() {
      Self(value.clamp(0.0, 100.0))
    } else {
      Self::MIN
    }
  }

  /// The tone as a plain number.
  pub const fn value(self) -> f64 {
    self.0
  }

  /// Relative luminance `Y`, in `0.0..=100.0`, for this tone.
  pub fn luminance(self) -> f64 {
    y_from_tone(self.0)
  }

  /// The tone of a relative luminance `Y`, in `0.0..=100.0`.
  pub fn from_luminance(y: f64) -> Self {
    Self::new(tone_from_y(y))
  }

  /// The polarity pivot: the tone at or above which a surface wants dark ink.
  ///
  /// This is a *tie-breaker*, not a threshold: it only decides which side a
  /// foreground goes to when both sides reach the requested ratio. It takes no
  /// part in whether a color is legible, which is [`crate::Contrast`]'s job.
  pub fn pivot() -> Self {
    Self::new(50.0)
  }

  /// Moves `t` of the way from `self` toward `other`, `t` clamped to
  /// `0.0..=1.0`.
  ///
  /// The single primitive behind every "same color, nearby lightness" step:
  /// hover and pressed states, the unfilled half of a track, a selection wash.
  /// Because it interpolates the tone axis, hue and chroma are untouched and
  /// the step means the same thing in a light and a dark theme — unlike an
  /// alpha, whose effect is linear in *luminance*.
  pub fn toward(self, other: Self, t: f64) -> Self {
    let t = t.clamp(0.0, 1.0);
    Self::new(self.0 + (other.0 - self.0) * t)
  }

  /// Moves `t` of the way from `self` away from `other`.
  ///
  /// The extrapolating counterpart of [`Self::toward`]: a pressed fill steps
  /// further from the surface it sits on, and does so without a per-mode sign
  /// because the direction is derived from the two tones themselves.
  pub fn away_from(self, other: Self, t: f64) -> Self {
    Self::new(self.0 + (self.0 - other.0) * t)
  }
}

impl Default for Tone {
  fn default() -> Self {
    Self::new(50.0)
  }
}

impl fmt::Display for Tone {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}", self.0)
  }
}

impl From<f64> for Tone {
  fn from(value: f64) -> Self {
    Self::new(value)
  }
}

impl From<Tone> for f64 {
  fn from(tone: Tone) -> Self {
    tone.0
  }
}

impl Add<f64> for Tone {
  type Output = Self;

  fn add(self, rhs: f64) -> Self {
    Self::new(self.0 + rhs)
  }
}

impl Sub<f64> for Tone {
  type Output = Self;

  fn sub(self, rhs: f64) -> Self {
    Self::new(self.0 - rhs)
  }
}

#[cfg(feature = "serde")]
mod serde_impl {
  use serde::{Deserialize, Deserializer, Serialize, Serializer};

  use super::Tone;

  impl Serialize for Tone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
      serializer.serialize_f64(self.0)
    }
  }

  impl<'de> Deserialize<'de> for Tone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
      // Deserialization goes through `Tone::new` so an out-of-range or
      // non-finite value is clamped instead of smuggling an invalid tone past
      // the type's invariant.
      Ok(Tone::new(f64::deserialize(deserializer)?))
    }
  }
}

/// The CIE L\* cube-root helper, `f(t)` in the L\*a\*b\* definition.
fn lab_f(t: f64) -> f64 {
  const EPSILON: f64 = 216.0 / 24389.0;
  const KAPPA: f64 = 24389.0 / 27.0;
  if t > EPSILON {
    t.powf(1.0 / 3.0)
  } else {
    (KAPPA * t + 16.0) / 116.0
  }
}

/// The inverse of [`lab_f`].
fn lab_f_inv(t: f64) -> f64 {
  const EPSILON: f64 = 216.0 / 24389.0;
  const KAPPA: f64 = 24389.0 / 27.0;
  let t3 = t * t * t;
  if t3 > EPSILON {
    t3
  } else {
    (116.0 * t - 16.0) / KAPPA
  }
}

/// Relative luminance `Y` in `0.0..=100.0` for an L\* value.
pub(crate) fn y_from_tone(tone: f64) -> f64 {
  100.0 * lab_f_inv((tone + 16.0) / 116.0)
}

/// L\* for a relative luminance `Y` in `0.0..=100.0`.
pub(crate) fn tone_from_y(y: f64) -> f64 {
  lab_f(y / 100.0) * 116.0 - 16.0
}

#[cfg(test)]
mod tests {
  use super::Tone;

  /// `toward` is the only lightness step the theme uses, so it has to be
  /// exactly a tone interpolation: endpoints pinned, midpoint halfway.
  #[test]
  fn toward_interpolates_the_tone_axis() {
    let light = Tone::new(98.0);
    let dark = Tone::new(12.0);

    assert_eq!(light.toward(dark, 0.0).value(), 98.0);
    assert_eq!(light.toward(dark, 1.0).value(), 12.0);
    assert!((light.toward(dark, 0.5).value() - 55.0).abs() < 1e-9);
    // Clamped, so a caller cannot walk a tone off the scale.
    assert_eq!(light.toward(dark, 2.0).value(), 12.0);
  }

  /// Extrapolating away from a surface is the inverse move, and needs no
  /// per-mode sign: the direction falls out of the two tones.
  #[test]
  fn away_from_extrapolates_the_tone_axis() {
    let surface = Tone::new(98.0);
    let fill = Tone::new(58.0);

    assert!((fill.away_from(surface, 0.5).value() - 38.0).abs() < 1e-9);
    // And it saturates rather than wrapping past black.
    assert_eq!(fill.away_from(surface, 10.0).value(), 0.0);

    let dark_surface = Tone::new(12.0);
    let dark_fill = Tone::new(52.0);
    assert!((dark_fill.away_from(dark_surface, 0.5).value() - 72.0).abs() < 1e-9);
  }

  #[test]
  fn pivot_is_the_midpoint() {
    assert_eq!(Tone::pivot().value(), 50.0);
  }
}
