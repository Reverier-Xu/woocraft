//! Contrast, measured in tone.
//!
//! WCAG contrast is defined on relative luminance `Y`:
//!
//! ```text
//! ratio = (Y_lighter + 5) / (Y_darker + 5)
//! ```
//!
//! `Y` and tone determine each other, so the same ratio can be stated in tone
//! units — and, unlike `Y`, tone is linear to perception, which is what makes
//! "make it 40 tones lighter" a meaningful instruction. A tone difference of 40
//! guarantees at least 3:1 and 50 guarantees at least 4.5:1.

use crate::tone::Tone;

/// WCAG contrast ratios and the tone arithmetic behind them.
pub struct Contrast;

impl Contrast {
  /// Smallest possible ratio, two identical colors.
  pub const MIN: f64 = 1.0;
  /// Largest possible ratio, black against white.
  pub const MAX: f64 = 21.0;
  /// The ratio a faint hint — the current-line band, a hover wash on a surface,
  /// a row highlight — keeps against that surface.
  ///
  /// The smallest step that is still a step. It exists so that "barely there"
  /// is a stated amount rather than a per-mode alpha, which is what made the
  /// same band 1.09:1 on the light page and 1.22:1 on the dark one.
  pub const HINT: f64 = 1.1;
  /// The ratio required for large text.
  pub const LARGE_TEXT: f64 = 3.0;
  /// The ratio a fill keeps against the text set on it.
  ///
  /// Not an independent number: a fill sits between the page and the page's own
  /// text, and both of its jobs come out of one fixed budget. The ink is solved
  /// for [`Self::INK`] against the page and a fill has to clear
  /// [`Self::LARGE_TEXT`] against the page, so
  ///
  /// ```text
  /// fill_on_page * fill_on_ink = INK
  /// ```
  ///
  /// — the two ratios cannot both be raised, only traded. Picking 4:1 against
  /// the page (the previous value) spent the budget unevenly: 4.0:1 against the
  /// ink but only 3.0:1 against the page, and 3.0:1 is the floor, so 8-bit
  /// output put it under (2.98:1). The balance point is `FILL² = INK`, which
  /// gives each side the same 3.46:1 — both clear the non-text floor with
  /// margin, and the fill's own foreground lands there too.
  ///
  /// So this is `sqrt(INK)`, written out because `f64::sqrt` is not const.
  pub const FILL: f64 = 3.464_101_615_137_754;
  /// The ratio a raised surface — a card, a popover, a drop target — keeps
  /// against the page beneath it.
  ///
  /// Small, because elevation is a hint and not a boundary, but solved rather
  /// than picked so "raised" is the same amount of raised in both modes.
  pub const SURFACE: f64 = 1.2;
  /// The ratio a selection wash keeps against the surface it covers.
  ///
  /// A wash has to read as a highlight while leaving the text on top of it at
  /// its own contract, so it is the lightest step that is still visible.
  pub const SELECTION: f64 = 1.3;
  /// The ratio required for body text.
  pub const BODY_TEXT: f64 = 4.5;
  /// The ratio required for the enhanced level.
  pub const ENHANCED: f64 = 7.0;
  /// The ratio a page's own text is solved for.
  ///
  /// Well past [`Self::ENHANCED`]: a ratio met exactly is a threshold passed,
  /// not an ink, and text solved there reads as grey no matter the hue. This is
  /// the strength at which the surface's own text looks like the surface's own
  /// text in both modes.
  pub const INK: f64 = 12.0;
  /// The ratio a hairline sits at against the surface it rules.
  ///
  /// Borders and dividers are not text: they mark an edge, so the ratio is
  /// small — but it is a ratio, not an opacity. Compositing a translucent line
  /// over a surface is linear in luminance, which makes the same alpha vanish
  /// on a light surface and stand out on a dark one; solving the tone instead
  /// gives the same edge in both modes.
  pub const HAIRLINE: f64 = 1.6;
  /// The ratio a recessed track sits at against the surface it is cut into.
  ///
  /// A track is chrome, not text: it marks the empty part of a control, so it
  /// is stronger than a [`Self::HAIRLINE`] but nowhere near text. Same rule as
  /// the hairline — the ratio is solved, never an opacity — for the same
  /// reason.
  pub const TRACK: f64 = 2.8;

  /// How far past a solved ratio the solver places a tone, as a fraction of the
  /// ratio itself.
  ///
  /// `0.5%` of a 12:1 ink is 0.06 of a ratio and of a 1.1:1 hint is 0.006 —
  /// larger than the few thousandths 8-bit output can move a ratio by, and
  /// small enough to be invisible. Being a fraction rather than an amount is
  /// what makes the same contract land on the same ratio in a light and a dark
  /// theme.
  const ROUNDING_NUDGE: f64 = 0.005;

  /// The WCAG contrast ratio between two tones, `1.0..=21.0`.
  pub fn ratio_of_tones(a: Tone, b: Tone) -> f64 {
    Self::ratio_of_luminance(a.luminance(), b.luminance())
  }

  /// The WCAG contrast ratio between two relative luminances, `0..=100` each.
  fn ratio_of_luminance(a: f64, b: f64) -> f64 {
    let lighter = a.max(b);
    let darker = a.min(b);
    (lighter + 5.0) / (darker + 5.0)
  }

  /// The lightest tone at or above `tone` that reaches `ratio` against it.
  ///
  /// Returns `None` when no tone on the scale can reach `ratio`, which is the
  /// honest answer for a request like "4.5:1 against white".
  pub fn lighter(tone: Tone, ratio: f64) -> Option<Tone> {
    Self::solve_contrast(tone, ratio, true)
  }

  /// The darkest tone at or below `tone` that reaches `ratio` against it.
  ///
  /// Returns `None` when no tone on the scale can reach `ratio`.
  pub fn darker(tone: Tone, ratio: f64) -> Option<Tone> {
    Self::solve_contrast(tone, ratio, false)
  }

  /// The tone of the opposite polarity that reaches `ratio` against `tone`.
  ///
  /// This is the "pick a foreground for this surface" question, answered
  /// without a search. A foreground is text, so it should sit on the other side
  /// of the surface rather than next to it: on a light surface it is dark, on a
  /// dark surface it is light. Both directions are tried, the opposite
  /// polarity is preferred, and the nearest tone in that direction wins — so
  /// the result is the closest readable tone, not the far end of the scale.
  pub fn contrasting_tone(tone: Tone, ratio: f64) -> Option<Tone> {
    let lighter = Self::lighter(tone, ratio);
    let darker = Self::darker(tone, ratio);

    // Polarity: a surface at or above the pivot wants dark text and vice versa.
    let prefer_lighter = tone.value() < Tone::pivot().value();
    match (lighter, darker) {
      (Some(light), Some(dark)) => {
        if prefer_lighter {
          Some(light)
        } else {
          Some(dark)
        }
      }
      (Some(light), None) => Some(light),
      (None, Some(dark)) => Some(dark),
      (None, None) => None,
    }
  }

  fn solve_contrast(tone: Tone, ratio: f64, lighter: bool) -> Option<Tone> {
    if !(Self::MIN..=Self::MAX).contains(&ratio) || tone.value() <= 0.0 || tone.value() >= 100.0 {
      return None;
    }

    let reference = tone.luminance();
    let target = if lighter {
      ratio * (reference + 5.0) - 5.0
    } else {
      (reference + 5.0) / ratio - 5.0
    };

    if !(0.0..=100.0).contains(&target) {
      return None;
    }

    // The ratio is only satisfied for a range of luminances because `Y` is
    // quantised by 8-bit output. Nudge past the boundary so rounding cannot
    // drop the result back under the requested ratio.
    //
    // The nudge is relative, not a fixed number of luminance units, and that is
    // what makes a contract hold in both modes. `Y + 5` is the numerator of the
    // ratio itself, so adding `epsilon * (Y + 5)` multiplies the ratio by
    // `1 + epsilon` wherever it is solved: every token then clears its contract
    // by the same percentage on a light page and on a dark one. A fixed offset
    // is a different percentage at every tone — it put `INK` at 12.65:1 on one
    // page and 12.09:1 on the other, and the ink's tone decided how much room a
    // fill had left, so the two modes' fills drifted apart for no stated
    // reason.
    let nudged = if lighter {
      ((target + 5.0) * (1.0 + Self::ROUNDING_NUDGE) - 5.0).min(100.0)
    } else {
      ((target + 5.0) / (1.0 + Self::ROUNDING_NUDGE) - 5.0).max(0.0)
    };
    let solved = Tone::from_luminance(nudged);

    let achieved = Self::ratio_of_tones(tone, solved);
    if achieved + 0.04 < ratio {
      return None;
    }

    if lighter && solved < tone {
      return None;
    }
    if !lighter && solved > tone {
      return None;
    }

    Some(solved)
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::reference::TONE_CONTRAST;

  fn almost_eq(a: f64, b: f64, tolerance: f64) -> bool {
    (a - b).abs() <= tolerance
  }

  #[test]
  fn matches_reference_ratios() {
    for &(a, b, ratio) in TONE_CONTRAST {
      let ours = Contrast::ratio_of_tones(Tone::new(a), Tone::new(b));
      assert!(
        almost_eq(ours, ratio, 1e-9),
        "ratio of tones {a}/{b}: {ours} != {ratio}"
      );
    }
  }

  #[test]
  fn extremes_are_one_and_twenty_one() {
    assert!(almost_eq(
      Contrast::ratio_of_tones(Tone::new(0.0), Tone::new(0.0)),
      1.0,
      1e-9
    ));
    assert!(almost_eq(
      Contrast::ratio_of_tones(Tone::new(0.0), Tone::new(100.0)),
      21.0,
      1e-9
    ));
  }

  #[test]
  fn tone_difference_guarantees_a_ratio() {
    // The property that makes HCT usable as an accessibility contract: a
    // difference of 40 in tone guarantees at least 3:1, and 50 guarantees at
    // least 4.5:1. Both are lower bounds over the whole scale, so they hold
    // where there is room for them — the guarantee is stated for the range the
    // tone axis can actually span.
    for base in [0.0, 10.0, 20.0, 30.0, 40.0, 50.0, 60.0] {
      let darker = Tone::new(base);
      let plus_40 = Tone::new(base + 40.0);
      assert!(
        Contrast::ratio_of_tones(darker, plus_40) >= 3.0,
        "tone {base} + 40 is {}:1",
        Contrast::ratio_of_tones(darker, plus_40)
      );
    }

    for base in [0.0, 10.0, 20.0, 30.0, 40.0] {
      let darker = Tone::new(base);
      let plus_50 = Tone::new(base + 50.0);
      assert!(
        Contrast::ratio_of_tones(darker, plus_50) >= 4.5,
        "tone {base} + 50 is {}:1",
        Contrast::ratio_of_tones(darker, plus_50)
      );
    }
  }

  #[test]
  fn lighter_and_darker_reach_the_requested_ratio() {
    let surface = Tone::new(40.0);

    let lighter = Contrast::lighter(surface, Contrast::BODY_TEXT).expect("white is reachable");
    assert!(lighter >= surface);
    assert!(Contrast::ratio_of_tones(surface, lighter) >= Contrast::BODY_TEXT);

    let darker =
      Contrast::darker(Tone::new(90.0), Contrast::BODY_TEXT).expect("black is reachable");
    assert!(darker <= Tone::new(90.0));
    assert!(Contrast::ratio_of_tones(Tone::new(90.0), darker) >= Contrast::BODY_TEXT);
  }

  #[test]
  fn a_contract_is_the_same_ratio_on_any_surface() {
    // The property the palette leans on: solving `ratio` against a light
    // surface and against a dark one lands on the *same* ratio, not merely on
    // two ratios above it. Anything less means a token means something
    // different in each mode — a fill that is 3.1:1 on the glyphs in one theme
    // and 2.9:1 in the other is two palettes.
    for ratio in [
      Contrast::HINT,
      Contrast::SURFACE,
      Contrast::HAIRLINE,
      Contrast::TRACK,
      Contrast::BODY_TEXT,
      Contrast::INK,
    ] {
      let light = Contrast::contrasting_tone(Tone::new(98.0), ratio).expect("reachable");
      let dark = Contrast::contrasting_tone(Tone::new(12.0), ratio).expect("reachable");
      let on_light = Contrast::ratio_of_tones(Tone::new(98.0), light);
      let on_dark = Contrast::ratio_of_tones(Tone::new(12.0), dark);

      assert!(
        (on_light - on_dark).abs() < 1e-9,
        "{ratio}:1 landed at {on_light:.6} and {on_dark:.6}"
      );
      assert!(
        on_light >= ratio && on_light < ratio * 1.02,
        "{ratio}:1 landed at {on_light:.6}, which is not just past the contract"
      );
    }
  }

  #[test]
  fn a_fill_spends_its_budget_evenly() {
    // The two ratios a fill owes are `fill_on_page` and `fill_on_ink`, and they
    // multiply to `INK`: raising one lowers the other. `FILL` is their balance
    // point, so both sides sit at the same distance above the non-text floor
    // rather than one of them sitting on it.
    assert!(
      (Contrast::FILL * Contrast::FILL - Contrast::INK).abs() < 1e-9,
      "FILL should be sqrt(INK), got {}",
      Contrast::FILL
    );
    // Both sides clear the non-text floor with the same margin, which is what
    // "balance" means here. Stated as a floor rather than as an assertion on
    // the constants so it stays a check of the arithmetic.
    let on_page = Contrast::INK / Contrast::FILL;
    assert!((on_page - Contrast::FILL).abs() < 1e-9);
    let floor = Contrast::LARGE_TEXT;
    assert!(Contrast::FILL > floor);
    assert!(on_page > floor);
  }

  #[test]
  fn impossible_requests_return_none() {
    // Nothing reaches 7:1 against mid-grey.
    assert!(Contrast::lighter(Tone::new(50.0), Contrast::ENHANCED).is_none());
    assert!(Contrast::darker(Tone::new(50.0), Contrast::ENHANCED).is_none());
  }

  #[test]
  fn contrasting_tone_prefers_the_further_option() {
    let surface = Tone::new(20.0);
    let foreground =
      Contrast::contrasting_tone(surface, Contrast::BODY_TEXT).expect("a light foreground exists");
    assert!(
      foreground > surface,
      "on a dark surface the foreground should be lighter"
    );
    assert!(Contrast::ratio_of_tones(surface, foreground) >= Contrast::BODY_TEXT);
  }
}
