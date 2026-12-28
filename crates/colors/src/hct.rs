//! HCT: the color system this crate exposes to the design system.

use std::fmt;

use crate::{
  cam16::{Cam16, ViewingConditions, sanitize_degrees},
  contrast::Contrast,
  solver::HctSolver,
  srgb::{Hsl, Srgb},
  tone::Tone,
};

/// A color in HCT: CAM16 hue and chroma, CIE L\* tone.
///
/// This is the type a design system should carry. It states intent (a hue), an
/// intensity (a chroma) and an accessibility contract (a tone) separately, so
/// a palette can be described in numbers that mean something before any hex
/// value is chosen:
///
/// ```rust
/// use woocraft_colors::{Hct, Tone};
///
/// let brand = Hct::new(250.0, 48.0, Tone::new(40.0));
/// let on_brand = brand.with_tone(Tone::new(100.0));
/// // Tone 40 against tone 100 clears the body-text ratio by construction.
/// assert!(brand.contrast_ratio(on_brand) >= 4.5);
/// ```
///
/// Chroma is bounded by the sRGB gamut, differently at every hue and tone.
/// [`Hct::new`] therefore produces the requested hue and tone with the largest
/// chroma the gamut allows, which may be less than requested. Read the result
/// back to find out what was actually achieved.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hct {
  hue: f64,
  chroma: f64,
  tone: Tone,
  srgb: Srgb,
}

/// A chroma no sRGB color can reach, so asking for it returns the gamut edge.
const IMPOSSIBLE_CHROMA: f64 = 1_000.0;

impl Hct {
  /// The color for the given hue, chroma and tone.
  ///
  /// Hue and tone are honoured where the sRGB gamut allows; chroma is reduced
  /// as needed. For a request that fits in gamut the result reproduces all
  /// three coordinates to within 8-bit rounding.
  pub fn new(hue: f64, chroma: f64, tone: Tone) -> Self {
    let srgb = HctSolver::solve(hue, chroma, tone.value());
    Self::from_srgb(srgb)
  }

  /// The largest chroma the sRGB gamut holds at this hue and tone.
  ///
  /// A palette that shares one chroma across its roles needs the value that
  /// *every* hue can hold at the tone the fills sit at, or the tightest hues
  /// are silently gamut-mapped down and the roles stop matching. The gamut
  /// surface is what the solver bisects to, so asking it for an impossible
  /// chroma returns the boundary point — one solve, no search.
  pub fn max_chroma(hue: f64, tone: Tone) -> f64 {
    HctSolver::solve_to_cam(hue, IMPOSSIBLE_CHROMA, tone.value()).chroma()
  }

  /// The largest chroma that *every* hue holds at this tone.
  ///
  /// Scanned rather than derived: the gamut's pinch point moves with tone and
  /// there is no closed form for it, but it is a smooth function of hue, so a
  /// coarse sweep plus a refinement around its minimum is enough. Nothing here
  /// assumes where the pinch is — an earlier palette kept a chroma that fitted
  /// tone 62 and silently overflowed the gamut once the fills were solved to a
  /// lower tone.
  pub fn max_chroma_over_hues(tone: Tone) -> f64 {
    const COARSE_STEP: i32 = 5;

    let mut best = f64::INFINITY;
    let mut at = 0i32;
    for step in 0..(360 / COARSE_STEP) {
      let hue = step as f64 * f64::from(COARSE_STEP);
      let ceiling = Self::max_chroma(hue, tone);
      if ceiling < best {
        best = ceiling;
        at = step * COARSE_STEP;
      }
    }

    // Refine one degree either side of the coarse minimum: the sweep can land
    // up to half a step away, and the palette would otherwise ship a chroma a
    // few hundredths over the wall.
    for offset in -COARSE_STEP..=COARSE_STEP {
      let hue = (at + offset).rem_euclid(360) as f64;
      best = best.min(Self::max_chroma(hue, tone));
    }

    best
  }

  /// The HCT coordinates of an sRGB color.
  pub fn from_srgb(srgb: Srgb) -> Self {
    let cam = Cam16::from_srgb(srgb, &ViewingConditions::default());
    Self {
      hue: cam.hue(),
      chroma: cam.chroma(),
      tone: Tone::new(cam.tone()),
      srgb,
    }
  }

  /// Parses a hex color and reads it as HCT.
  ///
  /// Returns `None` if the string is not a valid 3, 4, 6 or 8 digit hex color.
  pub fn from_hex(hex: impl AsRef<str>) -> Option<Self> {
    Srgb::from_hex(hex).map(Self::from_srgb)
  }

  /// The hue angle in degrees, `0.0..360.0`.
  pub fn hue(&self) -> f64 {
    self.hue
  }

  /// The chroma actually achieved, which may be below what was requested.
  pub fn chroma(&self) -> f64 {
    self.chroma
  }

  /// The tone.
  pub fn tone(&self) -> Tone {
    self.tone
  }

  /// The sRGB color.
  pub fn srgb(&self) -> Srgb {
    self.srgb
  }

  /// The color as HSL, ready for a view layer that speaks HSL.
  pub fn hsl(&self) -> Hsl {
    self.srgb.to_hsl()
  }

  /// This color at another tone, keeping alpha and the hue and chroma intent.
  ///
  /// Chroma may shrink if the new tone cannot hold it — a saturated blue at
  /// tone 95 is not representable. Hue is preserved, so the result still reads
  /// as the same color, only lighter or darker.
  pub fn with_tone(&self, tone: Tone) -> Self {
    Self::new(self.hue, self.chroma, tone).with_alpha(self.srgb.a)
  }

  /// This color with another hue, keeping chroma, tone and alpha.
  pub fn with_hue(&self, hue: f64) -> Self {
    Self::new(hue, self.chroma, self.tone).with_alpha(self.srgb.a)
  }

  /// This color with another chroma, keeping hue, tone and alpha.
  ///
  /// Chroma is clamped by the gamut at this hue and tone, so the result may be
  /// less saturated than requested.
  pub fn with_chroma(&self, chroma: f64) -> Self {
    Self::new(self.hue, chroma, self.tone).with_alpha(self.srgb.a)
  }

  /// The color with its alpha replaced.
  pub fn with_alpha(&self, alpha: f64) -> Self {
    Self {
      srgb: Srgb::with_alpha(self.srgb.r, self.srgb.g, self.srgb.b, alpha),
      ..*self
    }
  }

  /// The WCAG contrast ratio between this color and `other`, `1.0..=21.0`.
  /// Both colors are treated as opaque; composite translucent surfaces first.
  pub fn contrast_ratio(&self, other: Self) -> f64 {
    Contrast::ratio_of_tones(self.tone, other.tone)
  }

  /// Whether this color reaches `ratio` against `other`.
  pub fn has_contrast(&self, other: Self, ratio: f64) -> bool {
    self.contrast_ratio(other) >= ratio
  }

  /// The tone that reaches `ratio` against this color before quantization,
  /// preferring light ink on dark surfaces and dark ink on light ones.
  ///
  /// This is how a foreground gets chosen without a search: the answer follows
  /// from the surface's tone alone.
  pub fn contrasting_tone(&self, ratio: f64) -> Option<Tone> {
    Contrast::contrasting_tone(self.tone, ratio)
  }

  /// An opaque foreground with this color's hue and gamut-limited chroma.
  ///
  /// Reaches `ratio` after 8-bit rounding whenever possible. Otherwise returns
  /// whichever of black and white has the higher contrast. As with
  /// [`Hct::contrast_ratio`], the surface is treated as opaque.
  pub fn foreground(&self, ratio: f64) -> Self {
    self.foreground_with(ratio, self.hue, self.chroma)
  }

  /// Like [`Self::foreground`], but with an explicit foreground hue and
  /// chroma, for example brand text on a neutral surface.
  pub fn foreground_with(&self, ratio: f64, hue: f64, chroma: f64) -> Self {
    if let Some(tone) = self.contrasting_tone(ratio) {
      // Only retry a miss. A grey code step spans up to about half an L*,
      // so move outward in quarter-tone steps, keeping the original chroma
      // request rather than the possibly gamut-mapped result of the last try.
      let direction = if tone > self.tone { 1.0 } else { -1.0 };
      for offset in [0.0, 0.25, 0.5] {
        let color = Self::new(hue, chroma, tone + direction * offset);
        if color.has_contrast(*self, ratio) {
          return color;
        }
      }
    }

    let extreme = if Contrast::ratio_of_tones(self.tone, Tone::MIN)
      > Contrast::ratio_of_tones(self.tone, Tone::MAX)
    {
      Tone::MIN
    } else {
      Tone::MAX
    };
    Self::new(hue, chroma, extreme)
  }

  /// The perceptual distance to `other`, in CAM16-UCS.
  pub fn distance(&self, other: Self) -> f64 {
    let conditions = ViewingConditions::default();
    let a = Cam16::from_srgb(self.srgb, &conditions);
    let b = Cam16::from_srgb(other.srgb, &conditions);
    a.distance(&b)
  }

  /// Whether this color has no meaningful hue: equal sRGB channels or
  /// negligible CAM16 chroma. Even white has nonzero CAM16 chroma.
  pub fn is_neutral(&self) -> bool {
    self.chroma < 0.5 || (self.srgb.r == self.srgb.g && self.srgb.g == self.srgb.b)
  }

  /// Interpolates toward `other` in HCT.
  ///
  /// Returns `self` exactly for `t <= 0` and `other` exactly for `t >= 1`.
  /// Hue takes the shorter path around the circle, borrowing the chromatic
  /// endpoint's hue for a neutral. Chroma, tone and alpha interpolate linearly,
  /// except that two neutrals interpolate through greys.
  pub fn lerp(&self, other: Self, t: f64) -> Self {
    if t <= 0.0 {
      return *self;
    }
    if t >= 1.0 {
      return other;
    }

    let tone = self.tone.toward(other.tone, t);
    let alpha = lerp(self.srgb.a, other.srgb.a, t);
    let hue = match (self.is_neutral(), other.is_neutral()) {
      (true, true) => return Self::new(0.0, 0.0, tone).with_alpha(alpha),
      (true, false) => other.hue,
      (false, true) => self.hue,
      (false, false) => {
        let delta = shortest_hue_delta(self.hue, other.hue);
        sanitize_degrees(self.hue + delta * t)
      }
    };

    Self::new(hue, lerp(self.chroma, other.chroma, t), tone).with_alpha(alpha)
  }
}

fn lerp(from: f64, to: f64, t: f64) -> f64 {
  (1.0 - t) * from + t * to
}

/// The signed shortest angular distance from `from` to `to`, in `-180..180`.
fn shortest_hue_delta(from: f64, to: f64) -> f64 {
  let delta = sanitize_degrees(to - from);
  if delta > 180.0 { delta - 360.0 } else { delta }
}

impl Default for Hct {
  fn default() -> Self {
    Self::new(0.0, 0.0, Tone::default())
  }
}

impl fmt::Display for Hct {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    write!(f, "{}", self.srgb)
  }
}

impl From<Srgb> for Hct {
  fn from(srgb: Srgb) -> Self {
    Self::from_srgb(srgb)
  }
}

impl From<Hct> for Srgb {
  fn from(hct: Hct) -> Self {
    hct.srgb
  }
}

#[cfg(feature = "serde")]
mod serde_impl {
  use serde::{Deserialize, Deserializer, Serialize, Serializer};

  use super::Hct;
  use crate::{srgb::clamp_unit, tone::Tone};

  impl Serialize for Hct {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
      use serde::ser::SerializeStruct;
      let mut state = serializer.serialize_struct("Hct", 4)?;
      state.serialize_field("hue", &self.hue)?;
      state.serialize_field("chroma", &self.chroma)?;
      state.serialize_field("tone", &self.tone)?;
      state.serialize_field("alpha", &self.srgb.a)?;
      state.end()
    }
  }

  impl<'de> Deserialize<'de> for Hct {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
      #[derive(Deserialize)]
      struct Repr {
        hue: f64,
        chroma: f64,
        tone: Tone,
        alpha: f64,
      }

      let repr = Repr::deserialize(deserializer)?;
      // Recompute the cached sRGB from the coordinates instead of trusting a
      // serialized copy, so a deserialized color can never carry a stale
      // cache. Alpha is restored after the recomputation.
      Ok(Hct::new(repr.hue, repr.chroma, repr.tone).with_alpha(clamp_unit(repr.alpha)))
    }
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::reference::HCT_FROM_HEX;

  fn almost_eq(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
  }

  fn cyclic_delta(a: f64, b: f64) -> f64 {
    let delta = (a - b).abs() % 360.0;
    delta.min(360.0 - delta)
  }

  #[test]
  fn reads_reference_colors() {
    for &(hex, hue, chroma, tone) in HCT_FROM_HEX {
      let hct = Hct::from_hex(hex).expect("fixture hex parses");

      // Hue is undefined for neutrals; the reference reports the hue of the
      // white point there, which is not a property of the color.
      if chroma > 3.0 {
        assert!(
          cyclic_delta(hct.hue(), hue) < 1e-6,
          "{hex}: hue {} != {hue}",
          hct.hue()
        );
      }
      assert!(
        almost_eq(hct.chroma(), chroma, 1e-6),
        "{hex}: chroma {} != {chroma}",
        hct.chroma()
      );
      assert!(
        almost_eq(hct.tone().value(), tone, 1e-6),
        "{hex}: tone {} != {tone}",
        hct.tone()
      );
    }
  }

  #[test]
  fn round_trips_through_srgb() {
    for hex in [
      "#000000", "#ffffff", "#ff0000", "#00ff00", "#0000ff", "#808080", "#6750a4", "#123456",
    ] {
      let hct = Hct::from_hex(hex).expect("hex parses");
      let back = Hct::new(hct.hue(), hct.chroma(), hct.tone());
      assert_eq!(
        hct.srgb().to_hex(),
        back.srgb().to_hex(),
        "{hex} did not survive an HCT round trip"
      );
    }
  }

  #[test]
  fn tone_changes_keep_hue() {
    let base = Hct::new(250.0, 40.0, Tone::new(40.0));
    for tone in [20.0, 30.0, 60.0, 80.0] {
      let lighter = base.with_tone(Tone::new(tone));
      assert!(
        cyclic_delta(lighter.hue(), base.hue()) < 2.0,
        "tone {tone}: hue drifted from {} to {}",
        base.hue(),
        lighter.hue()
      );
      assert!(
        almost_eq(lighter.tone().value(), tone, 1.0),
        "tone {tone}: produced {}",
        lighter.tone()
      );
    }
  }

  #[test]
  fn foreground_meets_the_requested_ratio() {
    for (surface_tone, ratio) in [(20.0, 4.5), (40.0, 4.5), (80.0, 4.5), (95.0, 3.0)] {
      let surface = Hct::new(250.0, 20.0, Tone::new(surface_tone));
      let foreground = surface.foreground(ratio);
      assert!(
        foreground.has_contrast(surface, ratio),
        "surface tone {surface_tone}: foreground {} only reaches {:.2}:1",
        foreground.tone(),
        foreground.contrast_ratio(surface)
      );
    }
  }

  #[test]
  fn foreground_corrects_8_bit_rounding_without_jumping_to_an_extreme() {
    let black = Hct::from_hex("#000").unwrap();
    let white = Hct::from_hex("#fff").unwrap();
    assert_eq!(black.foreground(4.5).srgb().to_hex(), "#757575");

    let greys = (0..=255).map(|v| Hct::from_srgb(Srgb::from_rgb8(v, v, v)));
    let colors = ["#6750A480", "#ff0000", "#00ff00", "#0000ff", "#ffcc00"]
      .map(|hex| Hct::from_hex(hex).unwrap());
    for surface in greys.chain(colors) {
      let maximum = surface
        .contrast_ratio(black)
        .max(surface.contrast_ratio(white));
      for ratio in [1.06, 1.35, 3.0, 4.5, 7.0, 14.0, 21.0, maximum] {
        let foreground = surface.foreground(ratio);
        assert_eq!(foreground.srgb().a, 1.0);
        assert!(
          foreground.has_contrast(surface, ratio.min(maximum)),
          "{surface} against {foreground}: requested {ratio}, got {}",
          foreground.contrast_ratio(surface)
        );
        if let Some(tone) = surface.contrasting_tone(ratio) {
          assert!(
            almost_eq(foreground.tone().value(), tone.value(), 0.75),
            "{surface} at {ratio}: expected near {tone}, got {}",
            foreground.tone()
          );
        }
      }
    }
  }

  #[test]
  fn darker_foreground_keeps_the_surface_hue_and_chroma_after_rounding() {
    // The first solve rounds to #583A1D, just short of 4.5:1.
    let surface = Hct::from_hex("#CEA37F").unwrap();
    let foreground = surface.foreground(4.5);
    assert!(foreground.has_contrast(surface, 4.5));
    assert!(foreground.tone() < surface.tone());
    assert!(cyclic_delta(foreground.hue(), surface.hue()) < 1.0);
    assert!(almost_eq(foreground.chroma(), surface.chroma(), 0.5));
  }

  #[test]
  fn contrast_is_independent_of_hue_and_chroma() {
    // The property the whole system exists for: tone decides contrast, nothing
    // else. Two colors at the same tone, whatever their hue and chroma, have
    // the same ratio against a background.
    let background = Hct::new(0.0, 0.0, Tone::new(100.0));
    let mut ratios = Vec::new();
    for hue in [0.0, 60.0, 120.0, 200.0, 300.0] {
      for chroma in [0.0, 20.0, 60.0] {
        let color = Hct::new(hue, chroma, Tone::new(40.0));
        ratios.push(color.contrast_ratio(background));
      }
    }
    let min = ratios.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = ratios.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    // The spread comes from 8-bit quantisation of the produced colors, not
    // from the tone axis: the same request at different hues rounds to a
    // slightly different Y. It must stay well under a tenth of a ratio.
    assert!(max - min < 0.1, "same tone gave ratios from {min} to {max}");
  }

  #[test]
  fn single_axis_changes_preserve_alpha() {
    let color = Hct::from_hex("#6750A480").unwrap();
    assert_eq!(color.with_tone(color.tone()), color);
    for changed in [
      color.with_tone(Tone::new(65.0)),
      color.with_hue(90.0),
      color.with_chroma(12.0),
    ] {
      assert_ne!(changed.srgb().to_rgb8(), color.srgb().to_rgb8());
      assert_eq!(changed.srgb().a, color.srgb().a);
    }
  }

  #[test]
  fn lerp_preserves_exact_endpoints_and_interpolates_alpha() {
    let start = Hct::from_hex("#6750A480").unwrap();
    // This endpoint would lose precision if sent back through the 8-bit solver.
    let end = Hct::from_srgb(Srgb::with_alpha(0.13, 0.27, 0.48, 0.1));
    assert_eq!(start.lerp(end, -1.0), start);
    assert_eq!(start.lerp(end, 0.0), start);
    assert_eq!(start.lerp(end, 1.0), end);
    assert_eq!(start.lerp(end, 2.0), end);
    let quarter = start.lerp(end, 0.25);
    assert!(almost_eq(
      quarter.srgb().a,
      0.75 * 128.0 / 255.0 + 0.025,
      1e-12
    ));
  }

  #[test]
  fn grey_has_no_hue_in_either_interpolation_direction() {
    let red = Hct::from_hex("#ff0000").unwrap();
    assert!(!red.is_neutral());
    for hex in ["#000", "#808080", "#fff"] {
      let grey = Hct::from_hex(hex).unwrap();
      assert!(grey.is_neutral(), "{hex}");
      for middle in [grey.lerp(red, 0.5), red.lerp(grey, 0.5)] {
        assert!(
          cyclic_delta(middle.hue(), red.hue()) < 2.0,
          "{hex}: {middle}"
        );
      }
    }
    let middle = Hct::from_hex("#000")
      .unwrap()
      .lerp(Hct::from_hex("#fff").unwrap(), 0.5);
    let (r, g, b) = middle.srgb().to_rgb8();
    assert_eq!((r, g, b), (g, g, g));
  }

  #[test]
  fn lerp_takes_the_short_hue_path() {
    let red = Hct::new(10.0, 50.0, Tone::new(50.0));
    let magenta = Hct::new(340.0, 50.0, Tone::new(50.0));
    let middle = red.lerp(magenta, 0.5);
    // The short way from 10 to 340 goes through 355, not through 175.
    assert!(
      cyclic_delta(middle.hue(), 355.0) < 3.0,
      "hue went to {}, expected about 355",
      middle.hue()
    );
  }

  #[test]
  fn lerp_with_a_neutral_keeps_the_chromatic_hue() {
    let grey = Hct::new(0.0, 0.0, Tone::new(50.0));
    let brand = Hct::new(250.0, 40.0, Tone::new(50.0));
    let middle = grey.lerp(brand, 0.5);
    // Halfway between a neutral and a brand color, the chroma is half, so the
    // produced color's hue is measured with less precision — the solver can
    // only place a hue within the gamut at that chroma. What matters is that
    // the interpolation did not rotate toward an arbitrary angle.
    assert!(
      cyclic_delta(middle.hue(), 250.0) < 25.0,
      "grey dragged the hue to {}",
      middle.hue()
    );
    assert!(
      middle.chroma() > 5.0,
      "the interpolated color should still carry chroma"
    );
  }

  #[test]
  fn hsl_matches_the_srgb_color() {
    for hex in ["#000000", "#ffffff", "#ff0000", "#6750a4", "#123456"] {
      let hct = Hct::from_hex(hex).expect("hex parses");
      let round_tripped = hct.hsl().to_srgb();
      let (r1, g1, b1) = hct.srgb().to_rgb8();
      let (r2, g2, b2) = round_tripped.to_rgb8();
      assert_eq!(
        (r1, g1, b1),
        (r2, g2, b2),
        "{hex} did not survive an HSL round trip"
      );
    }
  }

  #[test]
  fn alpha_is_carried_through_hsl() {
    let hct = Hct::from_hex("#6750a480").expect("hex parses");
    assert!(almost_eq(hct.hsl().a, 128.0 / 255.0, 1e-9));
  }
}
