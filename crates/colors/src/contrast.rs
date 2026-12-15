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
  ///
  /// Editors bracket this one: VS Code's current-line band is `#F3F3F3` over
  /// `#FFFFFF`, 1.02:1, and Material 3's hover state layer is 8% of the
  /// on-surface color, about 1.2:1. 1.06:1 sits above the first — a band has to
  /// survive 8-bit output on a near-white page — and well under the second,
  /// because a row you are merely pointing at is not a pressed control.
  pub const HINT: f64 = 1.06;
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
  /// — the two ratios cannot both be raised, only traded. The balance point is
  /// `FILL² = INK`, which gives each side the same ratio: both clear the
  /// non-text floor ([`Self::LARGE_TEXT`]) with the same margin, and the fill's
  /// own foreground lands there too.
  ///
  /// So this is `sqrt(INK)`, written out because `f64::sqrt` is not const. It
  /// moves whenever `INK` does — 3.74 now, 3.46 when the ink was 12:1 — and the
  /// test `a_fill_spends_its_budget_evenly` is what holds the two together.
  pub const FILL: f64 = 3.741_657_386_773_941_3;
  /// The ratio a raised surface — a card, a popover, a menu, a drop target —
  /// keeps against the page beneath it.
  ///
  /// Elevation is a hint and not a boundary, so this is small, but how small
  /// is worth stating: every design system that draws a card solves the same
  /// question, and the answers bunch up. Material 3's theme containers step
  /// from tone 98 to 96, 94, 92 and 90 — 1.05:1 to 1.23:1, with the container
  /// a *card* would use at 1.11:1. Radix's component background is 1.11:1.
  /// Fluent's card is 1.07:1. VS Code's editor against its sidebar is 1.06:1.
  /// 1.1:1 is the middle of that range and the value two of the four publish.
  ///
  /// It used to be 1.2:1, which is Material 3's *deepest* container — a colour
  /// that system reserves for the most prominent tonal surface, not for the one
  /// a menu is painted in. On a tone-98 page that landed every card at tone 91
  /// (`#E5E4E8` in this palette), so the second-most-common colour in the whole
  /// UI was a mid grey and a light theme read as dirty rather than as light.
  pub const SURFACE: f64 = 1.1;
  /// The ratio a selection wash keeps against the surface it covers.
  ///
  /// A wash has to read as a highlight while leaving the text on top of it at
  /// its own contract. At 1.3 it was the lightest step that was still visible
  /// in principle, but on a tone-98 page it washed out to a tint you had to
  /// look for — the input's own hard-coded `primary` at 25% alpha was even
  /// fainter. 1.45 is the step where a selection reads as one at a glance while
  /// body text on top of it stays far above its 4.5:1 floor (about 9.7:1 in
  /// both modes, so the wash is what gives way, not the text).
  pub const SELECTION: f64 = 1.45;
  /// The ratio body text is solved for, and the floor this whole scale is built
  /// on: WCAG's minimum for text below the large-text size, which every piece
  /// of prose in the library is.
  pub const BODY_TEXT: f64 = 4.5;
  /// The ratio secondary text — a label, a caption, an inactive tab — keeps
  /// against its surface.
  ///
  /// Between the body-text floor and the enhanced level, at what the systems
  /// this palette is measured against actually use: Material 3's
  /// `onSurfaceVariant` is 8.9:1 against its surface, Fluent's secondary text
  /// 6.0:1, Radix's step 11 5.8:1, VS Code's muted foreground 4.3:1. 6:1 is the
  /// middle of that range.
  ///
  /// Secondary text used to be solved for [`Self::BODY_TEXT`], which is the
  /// floor for text that *must* be read. At the floor a label is not quieter
  /// than the prose beside it, it is greyer — on a near-white page a 4.5:1 grey
  /// is what a disabled control looks like, and a screen full of them reads as
  /// washed out rather than as calm.
  pub const SECONDARY_TEXT: f64 = 6.0;
  /// The ratio required for the enhanced level.
  pub const ENHANCED: f64 = 7.0;
  /// The ratio a page's own text is solved for.
  ///
  /// Well past [`Self::ENHANCED`], and just under every system this palette is
  /// compared against: Material 3's `onSurface` is 16.3:1 against its surface,
  /// Radix's step 12 16.0:1, VS Code's foreground 15.7:1, Fluent's primary text
  /// 15.4:1. A ratio met exactly is a threshold passed, not an ink, and text
  /// solved at the threshold reads as grey no matter the hue.
  ///
  /// It used to be 12:1, which is below every one of them: the light page's ink
  /// came out at tone 21 (`#323336`) where all four systems put theirs at tone
  /// 10..13, so the text that should anchor a light theme was itself grey.
  ///
  /// 14:1 rather than the 15.4 those systems publish is the two-mode bargain
  /// this palette can keep. A ratio is the same in both modes by design, and
  /// this palette's dark page sits at tone 12 where Material 3's sits at 6: the
  /// same 15.5:1 there paints dark text at tone 97, near white, where all four
  /// stop at 90..93. 14:1 lands at tone 16 on the light page and 93 on the dark
  /// one — inside the band, at both ends.
  pub const INK: f64 = 14.0;
  /// The ratio a hairline sits at against the surface it rules.
  ///
  /// Borders and dividers are not text: they mark an edge, so the ratio is
  /// small — but it is a ratio, not an opacity. Compositing a translucent line
  /// over a surface is linear in luminance, which makes the same alpha vanish
  /// on a light surface and stand out on a dark one; solving the tone instead
  /// gives the same edge in both modes.
  ///
  /// The published answers to this one spread wider than any other: Material
  /// 3's `outlineVariant` is 1.62:1, VS Code's sidebar border 1.19:1, Fluent's
  /// divider 1.14:1, Radix's step 6 1.37:1. 1.35:1 is the Radix answer, near
  /// the median, and it is the right one here because this palette *does* draw
  /// a border around every card and popover — Material 3 can afford the heavier
  /// outline because it edges dividers inside filled containers and leaves the
  /// containers themselves borderless.
  pub const HAIRLINE: f64 = 1.35;
  /// The ratio a recessed track, a chip or another inset chrome keeps against
  /// the surface it is cut into.
  ///
  /// A tag's background, an avatar's, the empty part of a slider, the pill
  /// behind a segmented control: all of them are a control's *own* surface, and
  /// every system puts that surface close to the page it sits on — Material 3's
  /// `surfaceVariant` is 1.23:1, Radix's step 3 1.11:1, Fluent's control fill
  /// 1.07:1.
  ///
  /// It used to be 2.8:1, which put a neutral tag at tone 62 in a light theme —
  /// a mid grey block, and one whose own text only reached 4.2:1 on it. No
  /// system in the survey puts an inset surface anywhere near that depth; 2.8:1
  /// is where they put a *strong border*, and Radix's is 1.86:1.
  pub const TRACK: f64 = 1.2;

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

  /// The closest tone at or above `tone` that reaches `ratio` against it.
  ///
  /// A ratio is reachable from a whole range of lighter tones; the useful
  /// answer is the nearest one, not the far end of the scale. Returns `None`
  /// when no lighter tone can reach `ratio`, which is the honest answer for a
  /// request like "4.5:1 against white".
  pub fn lighter(tone: Tone, ratio: f64) -> Option<Tone> {
    Self::solve_contrast(tone, ratio, true)
  }

  /// The closest tone at or below `tone` that reaches `ratio` against it.
  ///
  /// A ratio is reachable from a whole range of darker tones; the useful
  /// answer is the nearest one, not the far end of the scale. Returns `None`
  /// when no darker tone can reach `ratio`.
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
    // Endpoints are only rejected when the requested direction has nothing
    // left to offer: black has a lighter neighbour and white has a darker one,
    // so both must be solvable. The target-range and polarity checks below
    // already reject "lighter than white" and "darker than black".
    if !(Self::MIN..=Self::MAX).contains(&ratio) {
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
  fn lighter_and_darker_return_the_nearest_tone() {
    let surface = Tone::new(20.0);
    let lighter = Contrast::lighter(surface, Contrast::BODY_TEXT).expect("reachable");
    assert!(Contrast::ratio_of_tones(surface, lighter) >= Contrast::BODY_TEXT);
    assert!(
      lighter.value() < 80.0,
      "lighter should be the nearest tone, not white: {}",
      lighter.value()
    );

    let dark_surface = Tone::new(80.0);
    let darker = Contrast::darker(dark_surface, Contrast::BODY_TEXT).expect("reachable");
    assert!(Contrast::ratio_of_tones(dark_surface, darker) >= Contrast::BODY_TEXT);
    assert!(
      darker.value() > 20.0,
      "darker should be the nearest tone, not black: {}",
      darker.value()
    );
  }

  #[test]
  fn endpoints_solve_in_the_opposite_direction() {
    // Black has no darker neighbour, but a lighter foreground exists.
    let from_black = Contrast::lighter(Tone::MIN, Contrast::BODY_TEXT).expect("white is reachable");
    assert!(from_black > Tone::MIN);
    assert!(Contrast::ratio_of_tones(Tone::MIN, from_black) >= Contrast::BODY_TEXT);

    // White has no lighter neighbour, but a darker foreground exists.
    let from_white = Contrast::darker(Tone::MAX, Contrast::BODY_TEXT).expect("black is reachable");
    assert!(from_white < Tone::MAX);
    assert!(Contrast::ratio_of_tones(Tone::MAX, from_white) >= Contrast::BODY_TEXT);
  }

  #[test]
  fn endpoints_in_the_wrong_direction_return_none() {
    // Nothing is lighter than white or darker than black.
    assert!(Contrast::lighter(Tone::MAX, Contrast::BODY_TEXT).is_none());
    assert!(Contrast::darker(Tone::MIN, Contrast::BODY_TEXT).is_none());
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
