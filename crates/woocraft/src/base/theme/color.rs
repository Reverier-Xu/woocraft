use gpui::Hsla;
use serde::{Deserialize, Serialize};
use woocraft_colors::{Contrast, Hct, Tone};

use super::tokens::step;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ThemeColors {
  pub background: Hsla,
  pub foreground: Hsla,
  pub accent: Hsla,
  pub accent_foreground: Hsla,
  pub card: Hsla,
  pub card_foreground: Hsla,
  pub popover: Hsla,
  pub popover_foreground: Hsla,
  pub primary: Hsla,
  pub primary_foreground: Hsla,
  pub muted_foreground: Hsla,
  pub border: Hsla,
  pub input: Hsla,
  pub success: Hsla,
  pub success_foreground: Hsla,
  pub warning: Hsla,
  pub warning_foreground: Hsla,
  pub danger: Hsla,
  pub danger_foreground: Hsla,
  pub info: Hsla,
  pub info_foreground: Hsla,
  pub red: Hsla,
  pub red_foreground: Hsla,
  pub green: Hsla,
  pub green_foreground: Hsla,
  pub blue: Hsla,
  pub blue_foreground: Hsla,
  pub orange: Hsla,
  pub orange_foreground: Hsla,
  pub scrollbar: Hsla,
  pub scrollbar_thumb: Hsla,
  pub scrollbar_thumb_hover: Hsla,
  pub transparent: Hsla,
  pub selection: Hsla,
  pub caret: Hsla,
  pub editor_background: Hsla,
  pub editor_foreground: Hsla,
  pub editor_active_line: Hsla,
  pub editor_line_number: Hsla,
  pub editor_active_line_number: Hsla,
  pub editor_invisible: Hsla,
  pub secondary: Hsla,
  pub secondary_hover: Hsla,
  pub secondary_foreground: Hsla,
  pub tab_bar: Hsla,
  pub tab_bar_segmented: Hsla,
  pub tab_foreground: Hsla,
  pub tab_active: Hsla,
  pub tab_active_foreground: Hsla,
  pub title_bar: Hsla,
  pub drag_border: Hsla,
  pub drop_target: Hsla,
  pub tiles: Hsla,
}

/// Syntax token hues used by the editor highlighter.
///
/// Hue only: chroma comes from [`ThemeTokens::chroma`] and the tone is solved
/// for text against the mode's page, so a syntax color is a legible glyph color
/// rather than a fill that happens to be applied to one.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct SyntaxTokenHues {
  pub attribute: f32,
  pub boolean: f32,
  pub comment: f32,
  pub comment_doc: f32,
  pub constant: f32,
  pub constructor: f32,
  pub embedded: f32,
  pub emphasis: f32,
  pub emphasis_strong: f32,
  pub enum_: f32,
  pub function: f32,
  pub hint: f32,
  pub keyword: f32,
  pub label: f32,
  pub link_text: f32,
  pub link_uri: f32,
  pub number: f32,
  pub operator: f32,
  pub predictive: f32,
  pub preproc: f32,
  pub primary: f32,
  pub property: f32,
  pub punctuation: f32,
  pub punctuation_bracket: f32,
  pub punctuation_delimiter: f32,
  pub punctuation_list_marker: f32,
  pub punctuation_special: f32,
  pub string: f32,
  pub string_escape: f32,
  pub string_regex: f32,
  pub string_special: f32,
  pub string_special_symbol: f32,
  pub tag: f32,
  pub tag_doctype: f32,
  pub text_literal: f32,
  pub title: f32,
  pub type_: f32,
  pub variable: f32,
  pub variable_special: f32,
  pub variant: f32,
}

impl Default for SyntaxTokenHues {
  fn default() -> Self {
    // Twelve hues, spaced by measured CAM16-UCS distance at the syntax tone
    // rather than by equal hue angle, and shared by the token kinds that belong
    // to the same family. The grouping is the design: a token kind is a name,
    // and there are forty of them against twelve hues that are actually apart
    // from each other, so the aliases below are on purpose — see
    // `syntax_hue_groups_are_deliberate` in the theme tests.
    //
    // Minimum pairwise distance within the set: 6.2, against a
    // just-noticeable difference of about 2 in the same units.
    Self {
      // literals
      boolean: 20.0,
      constant: 20.0,
      number: 20.0,
      // types, attributes and declarations
      attribute: 61.5,
      constructor: 61.5,
      enum_: 61.5,
      preproc: 61.5,
      tag_doctype: 61.5,
      type_: 61.5,
      // markup and emphasis
      embedded: 103.5,
      emphasis: 103.5,
      emphasis_strong: 103.5,
      label: 103.5,
      title: 103.5,
      // strings
      string: 144.5,
      text_literal: 144.5,
      // operators, properties and delimiters
      operator: 186.5,
      property: 186.5,
      punctuation_delimiter: 186.5,
      variant: 186.5,
      // hints: the quietest colors in the palette
      hint: 210.5,
      predictive: 210.5,
      // functions, links and tags
      function: 235.5,
      link_uri: 235.5,
      tag: 235.5,
      // punctuation
      punctuation: 259.5,
      punctuation_bracket: 259.5,
      punctuation_list_marker: 259.5,
      // comments: same hue, a fraction of the chroma (see ThemeTokens)
      comment: 283.5,
      comment_doc: 283.5,
      // keywords and the theme's own brand accent
      keyword: 307.5,
      link_text: 307.5,
      primary: 307.5,
      // escapes and regexes
      punctuation_special: 331.5,
      string_escape: 331.5,
      string_regex: 331.5,
      // the specials
      string_special: 355.5,
      string_special_symbol: 355.5,
      variable: 355.5,
      variable_special: 355.5,
    }
  }
}

/// Hue, chroma and tone tokens a theme is built from.
///
/// Every hue is a CAM16 hue angle. CAM16 does not distribute hues evenly: the
/// arc that reads as orange-to-amber is wide (roughly 50..100) while red sits
/// near 27 and yellow near 111, so hues chosen by eye in another space will
/// land closer together here than expected. The defaults below are spaced by
/// measured perceptual distance rather than by equal angles.
///
/// Chroma and tone are *not* per role: every fill shares one of each, solved in
/// [`Self::fill_chroma`], so the only axis a role can vary on is hue. Two hues
/// are therefore doing double duty by design, and the pairs are documented
/// where they are defined.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ThemeTokens {
  /// Brand hue.
  pub primary: f32,
  /// Hue for errors and destructive actions.
  pub error: f32,
  /// Hue for warnings and caution states.
  pub warning: f32,
  /// Hue for success and confirmation states.
  pub success: f32,
  /// Hue for informational states.
  pub info: f32,
  pub accent: f32,
  #[serde(default = "default_secondary_hue")]
  pub secondary: f32,
  /// The most chroma a fill asks for, and a hard ceiling.
  ///
  /// Every fill shares one chroma and one tone, so the only axis a role varies
  /// on is hue. This is the *request*: the result is the largest chroma every
  /// semantic hue holds at the fill tone in either mode — see
  /// [`Self::fill_chroma`] — and it can only come out lower, never higher. A
  /// theme that wants a flatter palette asks for less here; it cannot ask for a
  /// hue the gamut will not hold.
  pub chroma: f32,
  /// Tone of the page background in a light theme.
  ///
  /// This and [`Self::dark_bg_tone`] are the palette's only free lightnesses.
  /// Everything else — fills, text, edges, tracks, washes — is solved against
  /// the page for a contrast contract, so a theme is described by where its
  /// page sits and holds its prominence in either mode.
  pub light_bg_tone: f32,
  /// Tone of the page background in a dark theme.
  pub dark_bg_tone: f32,
  /// Hues of the chart series after the first, which is [`Self::primary`].
  ///
  /// Spaced by measured CAM16-UCS distance rather than by equal hue angle: the
  /// arc that reads as orange-to-amber is wide and the cyan-to-teal one is
  /// narrow, so an even split of the hue circle does not put the series an even
  /// distance apart. No entry repeats a semantic hue, and none repeats another
  /// entry, because a chart's series have to be told apart from each other — a
  /// palette that cycles through the same five hues twice does not do that.
  #[serde(default = "default_series_hues")]
  pub series: [f32; 7],
  /// Chroma of the page background. Surfaces are near-neutral, so this is
  /// small but non-zero: the brand hue at a low chroma is what keeps a surface
  /// from looking flat grey.
  ///
  /// Small has a floor, and the floor is the model's. CAM16 reports a chroma
  /// of about `2.8` for a *pure grey* at a light page — the crate's reference
  /// fixtures record `#ffffff` at `chroma 2.869`, taken from Material Color
  /// Utilities — so a request well under that is not a faint tint, it is a
  /// request the model cannot answer: the solver returns whatever hue its own
  /// rounding lands on and the ramp comes out warm pink at the top and olive
  /// at the bottom. That is what `0.6` did — the page was `#FCF8F8`, its card
  /// `#E7E4E3` and its line numbers `#989595`, three different near-neutrals
  /// from one hue, which is what makes a light theme read as dirty rather than
  /// as light. At `4.0` the same ramp is the page's own hue end to end
  /// (`#FAF9FD`, `#E5E4E8`, `#C8C7CB`), tinted toward the brand blue.
  ///
  /// `4` is also the largest whole number the default page can ask for: the
  /// gamut holds about 5.5 at tone 98 for this hue, so a larger request would
  /// be taken down to the wall at the page while the card, four tones lower,
  /// held the request — the page would be the least tinted surface in its own
  /// ramp. It is the same number Material 3 uses for its neutral palette,
  /// raised to 6 in 2023 for surfaces it keeps at a lower tone.
  pub surface_chroma: f32,
  #[serde(default)]
  pub syntax: SyntaxTokenHues,
}

fn default_series_hues() -> [f32; 7] {
  // Greedy max-min selection over the hue circle, scored in CAM16-UCS at the
  // fill tone. Minimum pairwise distance: 9.3, against a just-noticeable
  // difference of about 2 in the same units.
  [54.5, 99.5, 144.5, 190.0, 234.5, 279.5, 324.5]
}

fn default_secondary_hue() -> f32 {
  ROLE_HUES.secondary
}

/// The hue of each role, spaced by measured CAM16-UCS distance at the fill tone
/// and chroma.
///
/// Twelve roles, eleven hues: `blue` is the same hue as `primary`, because the
/// raw blue role *is* the brand blue until a theme says otherwise.
///
/// The six *semantic* roles — `primary`, `info`, `warning`, `error`,
/// `secondary`, `accent` — are the ones a fill is capped for, so they are the
/// ones spaced deliberately: `secondary` sits 6.7 CAM16-UCS units from
/// `primary` and the rest are further apart, against a just-noticeable
/// difference of about 2. `info` leans to indigo rather than to the sky it used
/// to sit at: the cyan-to-teal arc of the sRGB gamut is its tightest point, and
/// every degree a role spends inside it costs the whole palette chroma.
///
/// The wheel roles are not here at all: `red`, `green`, `blue` and `orange` are
/// `error`, `success`, `primary` and `warning`. The palette used to carry them
/// as separate hues, which is how it ended up with two reds, two blues and two
/// ambers a reader could not tell apart and a maintainer could set to different
/// values. An alias is not a hue, so there is nothing to space.
struct RoleHues {
  primary: f32,
  error: f32,
  warning: f32,
  success: f32,
  info: f32,
  accent: f32,
  secondary: f32,
}

static ROLE_HUES: RoleHues = RoleHues {
  primary: 259.5,
  error: 20.0,
  warning: 61.5,
  success: 144.5,
  info: 244.5,
  accent: 307.5,
  secondary: 283.5,
};

impl Default for ThemeTokens {
  fn default() -> Self {
    Self {
      primary: ROLE_HUES.primary,
      error: ROLE_HUES.error,
      warning: ROLE_HUES.warning,
      success: ROLE_HUES.success,
      info: ROLE_HUES.info,
      accent: ROLE_HUES.accent,
      secondary: ROLE_HUES.secondary,
      chroma: 55.0,
      light_bg_tone: 98.0,
      dark_bg_tone: 12.0,
      series: default_series_hues(),
      surface_chroma: 4.0,
      syntax: SyntaxTokenHues::default(),
    }
  }
}

impl ThemeTokens {
  /// A syntax-highlighting color for `hue`, at the tone code text is readable
  /// at against the mode's page.
  ///
  /// Syntax colors sit on text, so they are solved for [`Contrast::BODY_TEXT`]
  /// against the page rather than placed at the fill tone: a fill is a block of
  /// color on the page, a token is glyphs the reader has to parse. The tone is
  /// therefore a property of the mode, and a caller must say which one it wants
  /// — see [`Self::syntax_color_in_mode`].
  pub fn syntax_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, self.text_chroma(is_dark), is_dark)
  }

  /// The same, for a token that should read as secondary — a comment.
  ///
  /// Comments keep their hue but drop most of the chroma, so they recede behind
  /// the code the way a comment should instead of competing with it for the
  /// same few hues.
  pub fn comment_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, self.text_chroma(is_dark) * COMMENT_CHROMA, is_dark)
  }

  /// An accent color for `hue` at the fill tone: a block of color on the page.
  ///
  /// Built at [`Self::fill_chroma`], the same solved chroma the semantic fills
  /// use, so a chart series or a caller's own hue sits at the palette's weight
  /// rather than at the unclamped request.
  pub fn fill_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    hct_to_hsla(
      Hct::new(
        f64::from(hue),
        self.fill_chroma(is_dark),
        self.fill_tone(is_dark),
      ),
      1.0,
    )
  }

  fn text_color_in_mode(&self, hue: f32, chroma: f64, is_dark: bool) -> Hsla {
    hct_to_hsla(
      Hct::new(f64::from(hue), chroma, self.text_tone(is_dark)),
      1.0,
    )
  }

  /// The tone semantic fills use in the given mode.
  ///
  /// Not solved against the page. A fill sits *between* the page's text and
  /// the page: the ink is solved for [`Contrast::INK`] against the page and a
  /// fill has to clear [`Contrast::LARGE_TEXT`] against the page, so its room
  /// is the tone between them. Spending that room on the page solve alone
  /// leaves the glyphs on the fill under the body-text ratio — a 4:1 page solve
  /// put `foreground` on `primary` at 3.1:1 — so the fill is solved for
  /// [`Contrast::FILL`] against the ink instead, and the page ratio falls out
  /// of the same arithmetic just above the non-text floor.
  ///
  /// The ratio against the ink is therefore the *same* in both modes, and so is
  /// the ratio against the page — `fill_on_page * fill_on_ink = INK` is one
  /// budget split one way, so an equal split is equal on both sides. What is
  /// not shared is the tone: the light page's fill has to sit above its ink and
  /// the dark page's below its own, so a single fill tone cannot exist. What is
  /// shared is the spacing.
  pub fn fill_tone(&self, is_dark: bool) -> Tone {
    let ink = against(self.bg_tone(is_dark), Contrast::INK);
    against(ink, Contrast::FILL)
  }

  /// The tone body text — including syntax tokens — is readable at.
  pub fn text_tone(&self, is_dark: bool) -> Tone {
    against(self.bg_tone(is_dark), Contrast::BODY_TEXT)
  }

  /// The chroma every fill is built at: the request, capped by the largest
  /// chroma the sRGB gamut holds at *every* semantic hue, at the fill tone, in
  /// *either* mode.
  ///
  /// Taken over the roles rather than over the hue circle. The circle is not
  /// the question: a fill only ever appears at a hue some role asks for, and
  /// the circle's tightest point — cyan-to-teal, where sRGB can hold about 42
  /// at this tone — is 6 units tighter than `info`, the tightest hue the
  /// palette actually paints. Capping the whole palette for a hue it never
  /// paints is what left every fill duller than it had to be.
  ///
  /// A hue a theme adds later is not capped for, so it may be gamut-mapped
  /// down; the palette example draws the wall on its hue bar so that is visible
  /// rather than silent.
  ///
  /// One value for both modes: taking the wall per mode let the two answers
  /// differ by 0.8 (39.26 against 40.06), which is the drift the palette is
  /// meant not to have. The wall is a smooth function of tone, so the tighter
  /// of the two modes' walls is within a unit of both.
  pub fn fill_chroma(&self, is_dark: bool) -> f64 {
    // Both modes' tones, so the answer is one value: taking the wall per mode
    // let the two answers differ by 0.8, which is the drift the palette is
    // meant not to have. The wall is a smooth function of tone, so the tighter
    // of the two modes' walls costs the other one less than a unit.
    self.chroma_ceiling(
      &self.fill_hues(),
      &[self.fill_tone(is_dark), self.fill_tone(!is_dark)],
    )
  }

  /// The same, at the tone syntax tokens are drawn at.
  pub fn text_chroma(&self, is_dark: bool) -> f64 {
    // Capped at both modes' text tones, so the answer does not depend on which
    // mode asked: a syntax token keeps one chroma whichever mode is on, and
    // only its tone follows the page.
    self.chroma_ceiling(
      &self.syntax_hues(),
      &[self.text_tone(is_dark), self.text_tone(!is_dark)],
    )
  }

  /// The largest chroma every hue in `hues` holds at every tone in `tones`.
  ///
  /// One number for the whole set, because a palette whose roles disagree on
  /// chroma stops being a palette: the tightest hue is what everything is built
  /// at, and a role that could have held more is deliberately held back to
  /// match its neighbours.
  fn chroma_ceiling(&self, hues: &[f32], tones: &[Tone]) -> f64 {
    let wall = hues
      .iter()
      .flat_map(|hue| {
        tones
          .iter()
          .map(move |tone| Hct::max_chroma(f64::from(*hue), *tone))
      })
      .fold(f64::INFINITY, f64::min);

    f64::from(self.chroma).min(wall - CHROMA_MARGIN)
  }

  /// The hues semantic fills are painted at: the roles a component asks for by
  /// name.
  ///
  /// Every wheel role the palette still carries is an alias of one of these —
  /// `red`, `green`, `blue` and `orange` *are* [`Self::error`],
  /// [`Self::success`], [`Self::primary`] and [`Self::warning`] — so there is
  /// nothing outside this list to cap for. That is what makes the chroma one
  /// number the whole palette can honour: the tightest hue it is capped for is
  /// `info` at 48.2, and every other role is further from the wall.
  fn fill_hues(&self) -> [f32; 6] {
    [
      self.primary,
      self.info,
      self.warning,
      self.error,
      self.secondary,
      self.accent,
    ]
  }

  /// The hues syntax tokens are painted at.
  fn syntax_hues(&self) -> [f32; 40] {
    let hues = self.syntax;
    [
      hues.attribute,
      hues.boolean,
      hues.comment,
      hues.comment_doc,
      hues.constant,
      hues.constructor,
      hues.embedded,
      hues.emphasis,
      hues.emphasis_strong,
      hues.enum_,
      hues.function,
      hues.hint,
      hues.keyword,
      hues.label,
      hues.link_text,
      hues.link_uri,
      hues.number,
      hues.operator,
      hues.predictive,
      hues.preproc,
      hues.primary,
      hues.property,
      hues.punctuation,
      hues.punctuation_bracket,
      hues.punctuation_delimiter,
      hues.punctuation_list_marker,
      hues.punctuation_special,
      hues.string,
      hues.string_escape,
      hues.string_regex,
      hues.string_special,
      hues.string_special_symbol,
      hues.tag,
      hues.tag_doctype,
      hues.text_literal,
      hues.title,
      hues.type_,
      hues.variable,
      hues.variable_special,
      hues.variant,
    ]
  }

  /// The tone the page background uses in the given mode.
  ///
  /// This is the theme's single lightness anchor: every other tone in
  /// [`ThemeColors::from_tokens`] is derived from it, which is what lets the
  /// palette be described without any per-mode branching.
  pub fn bg_tone(&self, is_dark: bool) -> Tone {
    Tone::new(if is_dark {
      self.dark_bg_tone
    } else {
      self.light_bg_tone
    } as f64)
  }
}

/// Converts an HCT color to the `Hsla` the view layer consumes.
///
/// This is the single boundary between the design system's color reasoning and
/// GPUI: everything above computes in HCT, everything below is HSL.
fn hct_to_hsla(color: Hct, alpha: f32) -> Hsla {
  let hsl = color.hsl();
  Hsla {
    h: (hsl.h as f32) / 360.0,
    s: hsl.s as f32,
    l: hsl.l as f32,
    a: alpha.clamp(0.0, 1.0),
  }
}

/// How far under the gamut wall a shared chroma sits.
///
/// The wall is a curve and the palette is written out as 8-bit sRGB, which
/// moves a chroma by up to half a unit: sitting exactly on the wall leaves a
/// couple of hue degrees a fraction over it, which is enough for the palette
/// example to mark them as clipped. One unit of margin is invisible and makes
/// the promise "no fill is gamut-mapped" true rather than nearly true.
const CHROMA_MARGIN: f64 = 1.0;

/// How much of the theme's chroma a comment keeps.
///
/// Comments are secondary text: they carry the theme's hue so they read as the
/// same family, but at a fraction of the chroma so they do not compete with the
/// code around them for attention.
const COMMENT_CHROMA: f64 = 0.35;

/// The tone on the opposite side of `surface` that reaches `ratio` against it.
///
/// This is the theme's only way of producing a new lightness, and it is
/// deliberately mode-agnostic: which side is "the other side" is decided by
/// [`Contrast::contrasting_tone`] from the surface's own tone, so the same call
/// describes a light and a dark theme without a branch. Every token whose
/// prominence matters is one of these solves — nothing is placed by a
/// hand-picked tone, because the same tone distance is a different contrast
/// ratio in each mode.
fn against(surface: Tone, ratio: f64) -> Tone {
  Contrast::contrasting_tone(surface, ratio).unwrap_or_else(|| {
    if surface.value() >= Tone::pivot().value() {
      Tone::MIN
    } else {
      Tone::MAX
    }
  })
}

/// `color` moved `t` of the way back toward `surface` on the tone axis.
///
/// The mode-agnostic replacement for the alpha washes the palette used to lean
/// on: it keeps the color's hue, chroma and alpha and changes only how far it
/// sits from the surface, so a hover state means the same thing in both modes.
/// Compositing a translucent color is linear in luminance, which made the same
/// alpha a hint on one polarity and a solid block on the other.
pub fn toward_surface(surface: Hsla, color: Hsla, t: f64) -> Hsla {
  let surface = tone_of_hsla(surface);
  let hct = hct_of_hsla(color);
  hct_to_hsla(hct.with_tone(hct.tone().toward(surface, t)), color.a)
}

/// `color` moved `t` of the way away from `surface` on the tone axis.
///
/// The inverse of [`toward_surface`], used where a state has to read as
/// *stronger* than its base — a pressed fill, a hovered thumb.
pub fn away_from_surface(surface: Hsla, color: Hsla, t: f64) -> Hsla {
  let surface = tone_of_hsla(surface);
  let hct = hct_of_hsla(color);
  hct_to_hsla(hct.with_tone(hct.tone().away_from(surface, t)), color.a)
}

/// A faint wash on `surface`: the surface's own hue and chroma, solved for
/// `ratio` against that surface.
///
/// Use this wherever a state has to sit *on* a known surface — a hovered row, a
/// pressed outline button, a current-line band. It darkens a light page and
/// lightens a dark one by the same stated amount, which an alpha over the same
/// surface does not: the composite is linear in luminance, so one alpha reads
/// as a hint on one polarity and as a block on the other.
pub fn wash(surface: Hsla, ratio: f64) -> Hsla {
  hct_to_hsla(hct_of_hsla(surface).foreground(ratio), 1.0)
}

/// The color of an unfilled track, thumb or other recessed chrome.
///
/// A track is the page's own hue at a tone solved for one contrast ratio
/// against the surface, so it reads as a recess of that surface rather than as
/// a filled control of its own.
///
/// It used to be the foreground at reduced alpha. Compositing is linear in
/// luminance, so one alpha gave 1.4:1 on a light surface and 4.3:1 on a dark
/// one: the same track read as a faint hint in one mode and as a solid bar in
/// the other. Solving the tone instead gives the ratio it asks for either way.
pub fn track_color(theme: &super::Theme) -> Hsla {
  hct_to_hsla(
    hct_of_hsla(theme.background).foreground(Contrast::TRACK),
    1.0,
  )
}

/// How far a fill's track steps back toward the surface, as a fraction of the
/// tone gap between the fill and that surface.
const FILL_TRACK_TO_SURFACE: f64 = 0.45;

/// A fill's track keeps this fraction of the fill's chroma.
const FILL_TRACK_CHROMA: f64 = 0.25;

/// A selection or drop-target wash keeps this fraction of the theme's chroma.
///
/// A wash sits behind text, so it is the one place a fill's chroma has to step
/// back: at the selection tone a full-chroma fill would leave the text on top
/// of it well under its own contrast contract.
const WASH_CHROMA: f64 = 0.45;

/// The unfilled part of a track whose filled part is `fill`.
///
/// Not the same thing as [`track_color`], which is neutral chrome (a tag's or
/// an avatar's background): this is the *other half* of a control that has a
/// fill in it — a slider's rail, a switch's off state, the remainder of a
/// progress bar. It keeps the fill's hue at a fraction of its chroma and steps
/// the tone most of the way back toward the surface, which is what keeps the
/// filled part the strong one in both modes.
///
/// One neutral track for both jobs put the rail at the fill's own tone in a
/// light theme (both land on tone 62), leaving hue as the only difference — a
/// mid-tone bar beside a mid-tone bar.
pub fn fill_track_color(theme: &super::Theme, fill: Hsla) -> Hsla {
  let fill = hct_of_hsla(fill);
  let surface = hct_of_hsla(theme.background);
  let tone =
    fill.tone().value() + (surface.tone().value() - fill.tone().value()) * FILL_TRACK_TO_SURFACE;

  hct_to_hsla(
    fill
      .with_tone(Tone::new(tone))
      .with_chroma(fill.chroma() * FILL_TRACK_CHROMA),
    1.0,
  )
}

/// Multiplies a color's alpha by `factor` instead of replacing it.
fn scale_alpha(color: Hsla, factor: f32) -> Hsla {
  Hsla {
    a: (color.a * factor).clamp(0.0, 1.0),
    ..color
  }
}

/// A neutral surface at `tone`, tinted with `hue` by the theme's surface
/// chroma.
///
/// The chroma is taken down to what the gamut holds at this tone before it is
/// asked for. Every surface is built from this one function, so a request the
/// gamut cannot honour at one tone would otherwise be clipped per token and
/// the ramp would come out at different chromas at different depths — visible
/// as a page that is bluer than its own border. Capping here caps all of them
/// at once.
///
/// The wall is the cap, not the wall *less* `CHROMA_MARGIN`: that margin keeps
/// an 8-bit value from stepping over a fill's gamut edge, and there is no edge
/// to step over here — at a tone-98 page a warm hue holds about 1.5 and taking
/// the margin off that leaves half a unit, which is below what 8-bit output can
/// express and puts the ramp back at the mercy of rounding.
fn neutral_surface(tokens: &ThemeTokens, tone: Tone, hue: f32) -> Hct {
  let wall = Hct::max_chroma(f64::from(hue), tone);
  let chroma = f64::from(tokens.surface_chroma).min(wall);

  Hct::new(f64::from(hue), chroma.max(0.0), tone)
}

/// Picks the neutral grey that is most distinct from `background`.
///
/// Used where a thin line has to stay visible against an arbitrary color — the
/// color picker's indicator over its own gradient. Only greys are considered,
/// because the point is a ring that reads as neutral structure rather than a
/// second hue competing with the color it surrounds.
///
/// The choice is made on the tone axis, which is what makes it cheap and
/// predictable: the winner is simply the end of the scale further from the
/// background's tone, and the distance in tone is a contrast ratio. No
/// threshold, no candidate list.
pub fn contrasting_neutral(background: Hsla) -> Hsla {
  let tone = tone_of_hsla(background);
  let grey = if tone.value() < Tone::pivot().value() {
    Tone::MAX
  } else {
    Tone::MIN
  };
  hct_to_hsla(Hct::new(0.0, 0.0, grey), 1.0)
}

/// The HCT color behind an `Hsla`.
fn hct_of_hsla(color: Hsla) -> Hct {
  let hsl = woocraft_colors::Hsl {
    h: f64::from(color.h) * 360.0,
    s: f64::from(color.s),
    l: f64::from(color.l),
    a: f64::from(color.a),
  };
  Hct::from_srgb(hsl.to_srgb())
}

/// The text color to use on `fill`.
///
/// The inverse of the palette's own pairing rule: solve for the tone that
/// reaches the body-text ratio against `fill`, keeping the fill's hue and as
/// much chroma as the gamut allows. Use this whenever a component accepts a
/// caller-supplied fill color, so its text is derived from that color instead
/// of borrowed from an unrelated role.
pub fn foreground_for(fill: Hsla) -> Hsla {
  hct_to_hsla(hct_of_hsla(fill).foreground(Contrast::BODY_TEXT), 1.0)
}

/// The tone of an `Hsla`.
///
/// `Hsla` stores hue as a fraction of a turn while `Hsl` uses degrees, so the
/// conversion goes through the crate's own encoding rather than reinterpreting
/// channels.
fn tone_of_hsla(color: Hsla) -> Tone {
  hct_of_hsla(color).tone()
}

impl ThemeColors {
  /// Derives the full token set from the theme's hue, chroma and tone tokens.
  ///
  /// Every lightness in here is a tone, and every foreground is chosen by
  /// solving for a contrast ratio against its own surface rather than by
  /// picking the lighter of two candidates. That is what makes the accessible
  /// pairings hold by construction: a tone difference determines a contrast
  /// ratio, so `foreground` is guaranteed to reach
  /// [`Contrast::BODY_TEXT`] against `background` whatever the hue.
  pub fn from_tokens(tokens: ThemeTokens, is_dark: bool) -> Self {
    let bg_tone = tokens.bg_tone(is_dark);
    let fill_tone = tokens.fill_tone(is_dark);
    let hue = tokens.primary;

    // `bg_tone` is the theme's one free lightness. Everything below is solved
    // against it or stepped a documented fraction toward or away from it, so
    // the whole palette is described by contracts rather than by per-mode
    // numbers and there is no `if is_dark` past this line.
    let background = neutral_surface(&tokens, bg_tone, hue);
    // A raised surface is a surface contract, not a tone offset: `+4 in dark,
    // -3 in light` was two hand-tuned answers to the same question, and the two
    // answers did not match.
    let card = neutral_surface(&tokens, against(bg_tone, Contrast::SURFACE), hue);
    // One chroma and one tone for every fill: the only axis a role varies on is
    // hue. Chroma is the largest every semantic hue holds in either mode, so no
    // fill is gamut-mapped and the roles match each other; the raw wheel roles
    // are built at the same value rather than at their own walls, because a
    // palette whose reds are more saturated than its primary is not one
    // palette.
    let chroma = tokens.fill_chroma(is_dark);
    let fill = |hue: f32| Hct::new(f64::from(hue), chroma, fill_tone);

    let accent = Hct::new(f64::from(tokens.accent), chroma, fill_tone);
    let secondary = Hct::new(f64::from(tokens.secondary), chroma, fill_tone);
    // A popover floats on the same step as a card. It used to be exactly the
    // page colour, which made the token a no-op; what separates a popover from
    // the page is its edge and its shadow, and both now have a colour.
    let popover = card;

    // Fills share one tone, so they are all equally prominent and all reach the
    // same contrast against the page. Their hues differ; their accessibility
    // does not.
    let primary = fill(hue);
    let info = fill(tokens.info);
    let success = fill(tokens.success);
    let warning = fill(tokens.warning);
    let danger = fill(tokens.error);
    // The wheel roles are the semantic fills, not colours of their own. They
    // exist because a chart series, a terminal ANSI slot or a diagnostic asks
    // for *a* red or *an* orange rather than for the theme's error or warning
    // colour, and one place to read it from beats every caller reaching for
    // `danger` and hoping it means "red". Being the same `Hct` is what makes
    // them the same colour: there is no second value that could drift.
    let red = danger;
    let green = success;
    let blue = primary;
    let orange = warning;

    // Every fill carries its own foreground. They all resolve to the same tone
    // today because the fills share one tone, but deriving them from each fill
    // rather than reusing `primary_foreground` is what keeps the pair correct
    // once a theme gives a role its own tone — and it is the only way a caller
    // that supplies a custom fill color can ask for its matching text.
    let fill_foreground = |color: Hct| hct_to_hsla(color.foreground(Contrast::BODY_TEXT), 1.0);
    let success_foreground = fill_foreground(success);
    let warning_foreground = fill_foreground(warning);
    let danger_foreground = fill_foreground(danger);
    let info_foreground = fill_foreground(info);
    let red_foreground = danger_foreground;
    let green_foreground = success_foreground;
    let orange_foreground = warning_foreground;

    // Every surface picks a foreground that reaches the ink ratio against it.
    // No candidate list, no audit: the tone axis answers this, and asking for
    // more than the minimum keeps body text solidly readable instead of landing
    // at the threshold.
    let foreground = background.foreground(Contrast::INK);
    let card_foreground = card.foreground(Contrast::INK);
    let popover_foreground = card_foreground;
    let accent_foreground = fill_foreground(accent);
    let primary_foreground = primary.foreground(Contrast::BODY_TEXT);
    // The aliases take their counterpart's foreground for the same reason they
    // take its fill: they are the same colour, so they have the same text on
    // them. Deriving a second foreground would be a second value that could
    // disagree.
    let blue_foreground = hct_to_hsla(primary_foreground, 1.0);
    // Secondary text is the page's own hue solved for the secondary-text
    // ratio, so it is quieter than `foreground` by a stated amount and by the
    // same amount in both modes. It used to be the foreground at 60% alpha,
    // which composited to 3.8:1 on the light page and 5.2:1 on the dark one —
    // below the body-text ratio in one mode and well above it in the other —
    // and then the body-text floor, which on a near-white page is the grey of a
    // disabled control rather than the grey of a label.
    let muted_foreground = hct_to_hsla(background.foreground(Contrast::SECONDARY_TEXT), 1.0);
    let secondary_foreground = fill_foreground(secondary);

    // An edge is an opaque tone, not the text colour at an opacity: alpha
    // compositing is linear in luminance, so the same 10% vanishes on a light
    // surface (1.1:1) and stands out on a dark one (1.6:1). Solving the tone
    // for one ratio gives the same edge in both modes, and gets there from the
    // surface itself so the hue stays the page's own.
    let border = hct_to_hsla(background.foreground(Contrast::HAIRLINE), 1.0);
    let input = border;
    let track = hct_to_hsla(background.foreground(Contrast::TRACK), 1.0);

    // Scroll chrome is a recess and a thumb, both solved from the page: the
    // track used to be the page at 40% alpha, which over the page is the page —
    // an invisible token — and the thumb was the ink at 40%, which composited
    // to 2.3:1 on the light page and 3.1:1 on the dark one.
    let scrollbar = hct_to_hsla(background.foreground(Contrast::SURFACE), 1.0);
    let scrollbar_thumb = hct_to_hsla(
      neutral_surface(&tokens, against(bg_tone, Contrast::FILL), hue),
      1.0,
    );
    let scrollbar_thumb_hover =
      away_from_surface(hct_to_hsla(background, 1.0), scrollbar_thumb, step::AWAY);
    let transparent = gpui::transparent_white();
    // A wash keeps the brand hue at a fraction of its chroma and sits on the
    // selection contract, so it covers the page by the same amount either way.
    let tinted_wash = |ratio: f64| {
      hct_to_hsla(
        primary
          .with_tone(against(bg_tone, ratio))
          .with_chroma(chroma * WASH_CHROMA),
        1.0,
      )
    };
    let selection = tinted_wash(Contrast::SELECTION);
    let drop_target = tinted_wash(Contrast::SURFACE);
    let caret = hct_to_hsla(foreground, 1.0);
    let editor_background = hct_to_hsla(background, 1.0);
    let editor_foreground = hct_to_hsla(foreground, 1.0);
    // The current-line band and the line numbers are hints, not text: they mark
    // a row without competing with the code on it, and they mark it at the same
    // depth in both modes.
    let editor_active_line = hct_to_hsla(background.foreground(Contrast::HINT), 1.0);
    // Gutter numbers are read, so they are solved as secondary text rather than
    // as chrome. They used to borrow the track, which was a recessed control's
    // tone — and once a control's surface moved back up next to the page, the
    // track's tone stopped meaning "a grey you can read" at all. Editors put
    // their gutter at 4.3:1 against the page; secondary text is one step above
    // that and the same step in either mode.
    let editor_line_number = hct_to_hsla(background.foreground(Contrast::SECONDARY_TEXT), 1.0);
    let editor_active_line_number = hct_to_hsla(foreground, 1.0);
    let editor_invisible = hct_to_hsla(background.foreground(Contrast::HAIRLINE), 1.0);
    // A hover step is a fraction of the distance back toward the page, so it
    // lifts the fill in both modes without a hard-coded sign.
    let secondary_hover = toward_surface(
      hct_to_hsla(background, 1.0),
      hct_to_hsla(secondary, 1.0),
      step::TOWARD,
    );
    let tab_bar_segmented = track;
    let tab_bar = hct_to_hsla(card, 1.0);
    // An inactive tab label sits on the tab bar, which is a raised surface, so
    // it is solved against that surface rather than against the page.
    let tab_foreground = hct_to_hsla(card.foreground(Contrast::BODY_TEXT), 1.0);
    let tab_active = hct_to_hsla(background, 1.0);
    let tab_active_foreground = hct_to_hsla(foreground, 1.0);
    let title_bar = hct_to_hsla(card, 1.0);
    let drag_border = hct_to_hsla(primary, 1.0);
    let tiles = hct_to_hsla(card, 1.0);

    Self {
      background: hct_to_hsla(background, 1.0),
      foreground: hct_to_hsla(foreground, 1.0),
      accent: hct_to_hsla(accent, 1.0),
      accent_foreground,
      card: hct_to_hsla(card, 1.0),
      card_foreground: hct_to_hsla(card_foreground, 1.0),
      popover: hct_to_hsla(popover, 1.0),
      popover_foreground: hct_to_hsla(popover_foreground, 1.0),
      primary: hct_to_hsla(primary, 1.0),
      primary_foreground: hct_to_hsla(primary_foreground, 1.0),
      muted_foreground,
      border,
      input,
      success: hct_to_hsla(success, 1.0),
      success_foreground,
      warning: hct_to_hsla(warning, 1.0),
      warning_foreground,
      danger: hct_to_hsla(danger, 1.0),
      danger_foreground,
      info: hct_to_hsla(info, 1.0),
      info_foreground,
      red: hct_to_hsla(red, 1.0),
      red_foreground,
      green: hct_to_hsla(green, 1.0),
      green_foreground,
      blue: hct_to_hsla(blue, 1.0),
      blue_foreground,
      orange: hct_to_hsla(orange, 1.0),
      orange_foreground,
      scrollbar,
      scrollbar_thumb,
      scrollbar_thumb_hover,
      transparent,
      selection,
      caret,
      editor_background,
      editor_foreground,
      editor_active_line,
      editor_line_number,
      editor_active_line_number,
      editor_invisible,
      secondary: hct_to_hsla(secondary, 1.0),
      secondary_hover,
      secondary_foreground,
      tab_bar,
      tab_bar_segmented,
      tab_foreground,
      tab_active,
      tab_active_foreground,
      title_bar,
      drag_border,
      drop_target,
      tiles,
    }
  }

  pub fn disabled(&self) -> Self {
    self.with_alpha(super::tokens::opacity::DISABLED)
  }

  /// Multiplies the alpha of every token, so already-translucent tokens
  /// (borders, overlays, muted text) keep their relative transparency.
  pub fn with_alpha(&self, alpha: f32) -> Self {
    Self {
      background: scale_alpha(self.background, alpha),
      foreground: scale_alpha(self.foreground, alpha),
      accent: scale_alpha(self.accent, alpha),
      accent_foreground: scale_alpha(self.accent_foreground, alpha),
      card: scale_alpha(self.card, alpha),
      card_foreground: scale_alpha(self.card_foreground, alpha),
      popover: scale_alpha(self.popover, alpha),
      popover_foreground: scale_alpha(self.popover_foreground, alpha),
      primary: scale_alpha(self.primary, alpha),
      primary_foreground: scale_alpha(self.primary_foreground, alpha),
      muted_foreground: scale_alpha(self.muted_foreground, alpha),
      border: scale_alpha(self.border, alpha),
      input: scale_alpha(self.input, alpha),
      success: scale_alpha(self.success, alpha),
      success_foreground: scale_alpha(self.success_foreground, alpha),
      warning: scale_alpha(self.warning, alpha),
      warning_foreground: scale_alpha(self.warning_foreground, alpha),
      danger: scale_alpha(self.danger, alpha),
      danger_foreground: scale_alpha(self.danger_foreground, alpha),
      info: scale_alpha(self.info, alpha),
      info_foreground: scale_alpha(self.info_foreground, alpha),
      red: scale_alpha(self.red, alpha),
      red_foreground: scale_alpha(self.red_foreground, alpha),
      green: scale_alpha(self.green, alpha),
      green_foreground: scale_alpha(self.green_foreground, alpha),
      blue: scale_alpha(self.blue, alpha),
      blue_foreground: scale_alpha(self.blue_foreground, alpha),
      orange: scale_alpha(self.orange, alpha),
      orange_foreground: scale_alpha(self.orange_foreground, alpha),
      scrollbar: scale_alpha(self.scrollbar, alpha),
      scrollbar_thumb: scale_alpha(self.scrollbar_thumb, alpha),
      scrollbar_thumb_hover: scale_alpha(self.scrollbar_thumb_hover, alpha),
      transparent: scale_alpha(self.transparent, alpha),
      selection: scale_alpha(self.selection, alpha),
      caret: scale_alpha(self.caret, alpha),
      editor_background: scale_alpha(self.editor_background, alpha),
      editor_foreground: scale_alpha(self.editor_foreground, alpha),
      editor_active_line: scale_alpha(self.editor_active_line, alpha),
      editor_line_number: scale_alpha(self.editor_line_number, alpha),
      editor_active_line_number: scale_alpha(self.editor_active_line_number, alpha),
      editor_invisible: scale_alpha(self.editor_invisible, alpha),
      secondary: scale_alpha(self.secondary, alpha),
      secondary_hover: scale_alpha(self.secondary_hover, alpha),
      secondary_foreground: scale_alpha(self.secondary_foreground, alpha),
      tab_bar: scale_alpha(self.tab_bar, alpha),
      tab_bar_segmented: scale_alpha(self.tab_bar_segmented, alpha),
      tab_foreground: scale_alpha(self.tab_foreground, alpha),
      tab_active: scale_alpha(self.tab_active, alpha),
      tab_active_foreground: scale_alpha(self.tab_active_foreground, alpha),
      title_bar: scale_alpha(self.title_bar, alpha),
      drag_border: scale_alpha(self.drag_border, alpha),
      drop_target: scale_alpha(self.drop_target, alpha),
      tiles: scale_alpha(self.tiles, alpha),
    }
  }

  pub fn light() -> Self {
    Self::from_tokens(ThemeTokens::default(), false)
  }

  pub fn dark() -> Self {
    Self::from_tokens(ThemeTokens::default(), true)
  }
}

#[cfg(test)]
mod tests {

  use woocraft_colors::{Contrast, Hct};

  use super::{
    ThemeColors, ThemeTokens, away_from_surface, hct_of_hsla, tone_of_hsla, toward_surface, wash,
  };

  /// Contrast ratio between two theme colors, measured on the tone axis.
  fn ratio(a: gpui::Hsla, b: gpui::Hsla) -> f64 {
    Contrast::ratio_of_tones(tone_of_hsla(a), tone_of_hsla(b))
  }

  /// A border marks an edge at the same strength in both modes.
  ///
  /// The rule used to be "the text colour at 10% alpha", which composites to
  /// 1.1:1 on a light surface and 1.6:1 on a dark one: invisible on one side,
  /// just right on the other.
  #[test]
  fn border_is_a_hairline_in_both_modes() {
    for colors in [ThemeColors::light(), ThemeColors::dark()] {
      assert!((colors.border.a - 1.0).abs() < 1e-6, "an edge is opaque");
      let on_background = ratio(colors.border, colors.background);
      assert!(
        (on_background - Contrast::HAIRLINE).abs() < 0.1,
        "border sits at the hairline ratio, got {on_background:.2}"
      );
      // On a raised surface the edge is weaker — the raised surface is
      // already halfway to the edge's own tone — but it still has to read as
      // an edge rather than as another elevation step.
      let on_card = ratio(colors.border, colors.card);
      assert!(
        on_card > Contrast::SURFACE,
        "an edge out-reads mere elevation on the raised surface, got {on_card:.2}"
      );
    }
  }

  /// The border carries the page's own hue, not the text's: it is derived from
  /// the surface it rules.
  ///
  /// Measured in HCT rather than off the `Hsla` channels. An `Hsla` hue is an
  /// sRGB hue, which quantises a near-neutral into sixty-degree buckets — at
  /// the old surface chroma of 0.6 the page and its own border both reported
  /// `h = 0` whether or not they agreed, so the assertion passed on a palette
  /// whose ramp was actually warm pink at the top and olive at the bottom.
  /// The HCT hue is the number the palette picks, so it is the one to check.
  ///
  /// The tolerance is the precision of the output, not a design constant: at a
  /// chroma of four, one 8-bit code value is a few degrees of HCT hue, and at
  /// the dark end of the scale a few is up to twenty. Twenty degrees at chroma
  /// four is 1.4 CAM16-UCS units — under the just-noticeable difference of
  /// about two — whereas the palette this replaced drifted ninety.
  #[test]
  fn border_keeps_the_surface_hue() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let page = hct_of_hsla(colors.background);
      let border = hct_of_hsla(colors.border);

      assert!(
        (border.hue() - page.hue()).abs() < 20.0,
        "the border sits on the page's hue, {:.1}° against {:.1}° (dark: {is_dark})",
        border.hue(),
        page.hue()
      );
      assert!(
        (border.chroma() - page.chroma()).abs() < 1.0,
        "the border is the page's own tint, {:.2} against {:.2} (dark: {is_dark})",
        border.chroma(),
        page.chroma()
      );
    }
  }

  /// The whole neutral ramp is one hue, and that hue is the brand's.
  ///
  /// This is the invariant a light theme lives or dies on. Every neutral here
  /// is the page tinted by `surface_chroma`, so any two of them that disagree
  /// on hue are a mistake — and at a chroma small enough for 8-bit output to
  /// round away, the *rounding* decides, which is what produced a pink page,
  /// a grey card and olive line numbers from one hue.
  ///
  /// The tolerance is the precision of the output: at a chroma of four one
  /// 8-bit code value is a few degrees of HCT hue, measured at up to twenty
  /// over the tone scale, and twenty degrees at that chroma is under a
  /// just-noticeable difference.
  #[test]
  fn the_neutral_ramp_is_one_hue() {
    for is_dark in [false, true] {
      for primary in [0.0, 61.5, 144.5, 259.5, 307.5] {
        let tokens = ThemeTokens {
          primary,
          ..ThemeTokens::default()
        };
        let colors = ThemeColors::from_tokens(tokens, is_dark);
        let page = hct_of_hsla(colors.background);

        for (name, color) in [
          ("card", colors.card),
          ("border", colors.border),
          ("muted_foreground", colors.muted_foreground),
          ("scrollbar_thumb", colors.scrollbar_thumb),
          ("editor_line_number", colors.editor_line_number),
          ("editor_active_line", colors.editor_active_line),
          ("foreground", colors.foreground),
        ] {
          let neutral = hct_of_hsla(color);
          let drift = (neutral.hue() - page.hue()).abs();
          let drift = drift.min(360.0 - drift);

          assert!(
            drift < 20.0,
            "{name} drifted {drift:.1}° off the page's hue at primary {primary} \
             (dark: {is_dark}): {:.1}° against {:.1}°",
            neutral.hue(),
            page.hue()
          );
        }
      }
    }
  }

  /// A tint has to be a tint in the output, not only in the request.
  ///
  /// The palette is emitted as 8-bit sRGB, and CAM16 itself reports a chroma
  /// of about 2.8 for a pure grey at this tone, so a chroma below that is a
  /// request neither the model nor the output can express: at `0.6` the page
  /// came out `#FCF8F8`, a warm pink, from a blue-violet request. This pins the
  /// tint *above the achromatic reading* at the same tone, the direction, and
  /// the one-chroma rule for the default brand hue — blue is the largest
  /// channel of every neutral, which is what "tinted toward the brand" looks
  /// like once it reaches the screen, and the ramp differs from the page by a
  /// rounding error rather than by a second tint.
  #[test]
  fn surfaces_are_tinted_not_grey() {
    let tokens = ThemeTokens::default();

    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      let page = hct_of_hsla(colors.background).chroma();

      for (name, color) in [
        ("background", colors.background),
        ("card", colors.card),
        ("border", colors.border),
        ("foreground", colors.foreground),
      ] {
        let chroma = hct_of_hsla(color).chroma();
        // What the same tone reads as when it is a pure grey: the model's own
        // floor, not a design threshold.
        let floor = Hct::new(f64::from(tokens.primary), 0.0, tone_of_hsla(color)).chroma();
        assert!(
          chroma > floor + 1.0,
          "{name} is a tint, not a grey: chroma {chroma:.2} against a grey's \
           {floor:.2} (dark: {is_dark})"
        );
        assert!(
          (chroma - page).abs() < 1.0,
          "{name} carries the page's tint at {chroma:.2}, against the page's {page:.2}"
        );

        let rgb = color.to_rgb();
        assert!(
          rgb.b > rgb.r && rgb.b > rgb.g,
          "{name} leans blue like the brand hue (dark: {is_dark})"
        );
      }
    }
  }

  /// A surface chroma the gamut cannot hold is taken down, not clipped.
  ///
  /// Every neutral comes out of one function, so letting the solver reduce the
  /// chroma per token would give the page and its card different tints. A
  /// request of a thousand is reduced to the gamut wall instead, and the wall
  /// is what the ramp is then built at.
  #[test]
  fn a_surface_chroma_over_the_wall_is_capped() {
    for is_dark in [false, true] {
      let tokens = ThemeTokens {
        surface_chroma: 1_000.0,
        ..ThemeTokens::default()
      };
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      let page = hct_of_hsla(colors.background);
      let card = hct_of_hsla(colors.card);

      assert!(
        page.chroma() < 1_000.0,
        "an impossible request comes back as a real colour"
      );
      assert!(
        card.chroma() > 0.0,
        "a capped tint is still a tint, not a grey"
      );
      // Chroma is the surface's own axis, so the wall is per tone: the light
      // page has less room at tone 98 than its card has at tone 90.
      assert!(
        page.chroma() <= card.chroma() + 1.0,
        "the page is capped at its own tone, {:.2} against the card's {:.2}",
        page.chroma(),
        card.chroma()
      );
    }
  }

  /// A track is cut into its surface at the same depth in both modes.
  ///
  /// It used to be the foreground at 30% alpha, which composites to 1.4:1 on a
  /// light surface and 4.3:1 on a dark one — the same control, faint on one
  /// side and solid on the other.
  #[test]
  fn track_is_the_same_depth_in_both_modes() {
    for mode in [false, true] {
      let theme = crate::Theme {
        colors: ThemeColors::from_tokens(ThemeTokens::default(), mode),
        ..crate::Theme::default()
      };
      let track = crate::track_color(&theme);
      assert!((track.a - 1.0).abs() < 1e-6, "a track is opaque");
      let on_background = ratio(track, theme.background);
      assert!(
        (on_background - Contrast::TRACK).abs() < 0.15,
        "track sits at the track ratio, got {on_background:.2}"
      );
      assert!(
        (theme.tab_bar_segmented.a - 1.0).abs() < 1e-6,
        "the segmented tab bar is cut at the same depth"
      );
    }
  }

  /// A fill's track is the fill's hue at a lighter weight, and the fill stays
  /// the strong half in both modes.
  ///
  /// The rail used to share the neutral track colour, which lands on the same
  /// tone as `primary` (62) in a light theme: the filled and unfilled halves of
  /// a slider differed only in hue.
  #[test]
  fn fill_track_leaves_the_fill_the_strong_half() {
    for mode in [false, true] {
      let theme = crate::Theme {
        colors: ThemeColors::from_tokens(ThemeTokens::default(), mode),
        ..crate::Theme::default()
      };
      let fill = theme.primary;
      let track = crate::fill_track_color(&theme, fill);
      let fill_tone = tone_of_hsla(fill).value();
      let track_tone = tone_of_hsla(track).value();

      assert!((track.a - 1.0).abs() < 1e-6, "a track is opaque");
      assert!(
        (track_tone - fill_tone).abs() >= 12.0,
        "the rail is a visible step off the fill: fill {fill_tone:.1} vs rail {track_tone:.1}"
      );
      assert!(
        ratio(track, theme.background) < ratio(fill, theme.background),
        "the fill keeps the stronger end of the pair"
      );
      // Same hue in, same hue out: the rail reads as a tint of the fill.
      let hue_drift = (hct_of_hsla(track).hue() - hct_of_hsla(fill).hue()).abs();
      assert!(
        hue_drift < 15.0,
        "the rail keeps the fill's hue, drifted {hue_drift:.1}°"
      );
    }
  }

  #[test]
  fn disabled_multiplies_alpha() {
    let colors = ThemeColors::light().disabled();
    assert!((colors.background.a - 0.6).abs() < 1e-6);
    assert!((colors.foreground.a - 0.6).abs() < 1e-6);
    assert!((colors.success.a - 0.6).abs() < 1e-6);
    assert!((colors.primary.a - 0.6).abs() < 1e-6);
  }

  #[test]
  fn with_alpha_scales_every_token() {
    let colors = ThemeColors::light().with_alpha(0.5);
    assert!((colors.border.a - 0.5).abs() < 1e-6);
    assert!((colors.selection.a - 0.5).abs() < 1e-6);
  }

  #[test]
  fn disabled_keeps_transparent_transparent() {
    let colors = ThemeColors::light().disabled();
    assert!(colors.transparent.a <= f32::EPSILON);
  }

  #[test]
  fn every_foreground_reaches_body_text_contrast() {
    // The contract the tone axis exists for: each surface's foreground clears
    // the body-text ratio against that surface, in both modes, for any hue.
    for is_dark in [false, true] {
      for primary in [0.0, 60.0, 120.0, 200.0, 300.0] {
        let tokens = ThemeTokens {
          primary,
          ..ThemeTokens::default()
        };
        let colors = ThemeColors::from_tokens(tokens, is_dark);

        for (name, surface, foreground) in [
          ("background", colors.background, colors.foreground),
          ("card", colors.card, colors.card_foreground),
          ("popover", colors.popover, colors.popover_foreground),
          ("accent", colors.accent, colors.accent_foreground),
          ("primary", colors.primary, colors.primary_foreground),
          ("secondary", colors.secondary, colors.secondary_foreground),
        ] {
          let achieved = ratio(surface, foreground);
          assert!(
            achieved >= Contrast::BODY_TEXT - 0.05,
            "{name} foreground at primary hue {primary} (dark: {is_dark}) \
             only reaches {achieved:.2}:1"
          );
        }
      }
    }
  }

  #[test]
  fn muted_foreground_is_solved_for_secondary_text() {
    // Secondary text is the page's own hue solved for the secondary-text
    // ratio — not the foreground at an alpha, which composited to 3.8:1 on the
    // light page and 5.2:1 on the dark one, and not the body-text floor, which
    // is where a label turns into the grey of a disabled control.
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      assert!(
        (colors.muted_foreground.a - 1.0).abs() < 1e-6,
        "it is opaque"
      );

      let achieved = ratio(colors.background, colors.muted_foreground);
      assert!(
        (achieved - Contrast::SECONDARY_TEXT).abs() < 0.15,
        "muted text sits at the secondary-text ratio in both modes, got {achieved:.2} \
         (dark: {is_dark})"
      );
      // Quieter than the ink, and the same hue family as the page.
      assert!(
        ratio(colors.background, colors.muted_foreground)
          < ratio(colors.background, colors.foreground)
      );
      // Near-neutral colors have no meaningful hue, so the property that holds
      // is the chroma: secondary text is the same tint as the page, not a hue
      // of its own.
      let chroma = hct_of_hsla(colors.muted_foreground).chroma();
      let page = hct_of_hsla(colors.background).chroma();
      assert!(
        chroma < page + 1.5,
        "secondary text carries the page's tint and no more, got chroma \
         {chroma:.1} against the page's {page:.1}"
      );
    }
  }

  #[test]
  fn fills_share_one_tone_across_hues() {
    // Accessibility must not depend on which hue a semantic color happens to
    // use, so every fill sits at the same tone.
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let reference = tone_of_hsla(colors.primary);

      for (name, fill) in [
        ("info", colors.info),
        ("success", colors.success),
        ("danger", colors.danger),
        ("orange", colors.orange),
        // The wheel aliases are the semantic fills, so they share the tone by
        // being the same value rather than by landing on it separately.
        ("red", colors.red),
        ("green", colors.green),
        ("blue", colors.blue),
      ] {
        let tone = tone_of_hsla(fill);
        assert!(
          (tone.value() - reference.value()).abs() < 0.5,
          "{name} tone {} != primary tone {} (dark: {is_dark})",
          tone.value(),
          reference.value()
        );
      }
    }
  }

  #[test]
  fn every_fill_pairs_with_its_own_foreground() {
    // Each fill carries the text color derived from *that* fill, not borrowed
    // from another role. This is the invariant a component relies on when it
    // renders `theme().danger` behind `theme().danger_foreground`.
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);

      for (name, fill, foreground) in [
        ("primary", colors.primary, colors.primary_foreground),
        ("accent", colors.accent, colors.accent_foreground),
        ("secondary", colors.secondary, colors.secondary_foreground),
        ("success", colors.success, colors.success_foreground),
        ("warning", colors.warning, colors.warning_foreground),
        ("danger", colors.danger, colors.danger_foreground),
        ("info", colors.info, colors.info_foreground),
        ("orange", colors.orange, colors.orange_foreground),
        ("red", colors.red, colors.red_foreground),
        ("green", colors.green, colors.green_foreground),
        ("blue", colors.blue, colors.blue_foreground),
      ] {
        let achieved = ratio(fill, foreground);
        assert!(
          achieved >= Contrast::BODY_TEXT - 0.05,
          "{name} foreground only reaches {achieved:.2}:1 (dark: {is_dark})"
        );

        // And it must be derived from its own fill: a fill's foreground should
        // agree with what `foreground_for` computes for it.
        let expected = super::foreground_for(fill);
        assert!(
          (expected.h - foreground.h).abs() < 1e-3
            && (expected.s - foreground.s).abs() < 1e-3
            && (expected.l - foreground.l).abs() < 1e-3,
          "{name} foreground was not derived from its own fill (dark: {is_dark})"
        );
      }
    }
  }

  #[test]
  fn foreground_polarity_matches_background() {
    let tokens = ThemeTokens::default();
    let light_colors = ThemeColors::from_tokens(tokens, false);
    let dark_colors = ThemeColors::from_tokens(tokens, true);

    // Dark text on the light background, light text on the dark background.
    assert!(
      tone_of_hsla(light_colors.foreground).value() < tone_of_hsla(light_colors.background).value()
    );
    assert!(
      tone_of_hsla(dark_colors.foreground).value() > tone_of_hsla(dark_colors.background).value()
    );
  }

  #[test]
  fn card_steps_away_from_the_background() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let bg = tone_of_hsla(colors.background).value();
      let card = tone_of_hsla(colors.card).value();

      if is_dark {
        assert!(card > bg, "a raised surface should be lighter in dark mode");
      } else {
        assert!(card < bg, "a raised surface should be darker in light mode");
      }
    }
  }

  #[test]
  fn semantic_colors_are_derived_from_their_own_hue() {
    let tokens = ThemeTokens {
      primary: 0.0,
      error: 60.0,
      warning: 120.0,
      success: 180.0,
      info: 240.0,
      ..ThemeTokens::default()
    };
    let colors = ThemeColors::from_tokens(tokens, false);

    // Each semantic fill carries its own hue token. Hue is measured in HCT, so
    // it is read back through the color rather than from the HSL channels.
    for (name, fill, hue) in [
      ("primary", colors.primary, tokens.primary),
      ("info", colors.info, tokens.info),
      ("success", colors.success, tokens.success),
      ("warning", colors.warning, tokens.warning),
      ("danger", colors.danger, tokens.error),
    ] {
      let hct = super::hct_of_hsla(fill);
      let delta = (hct.hue() - f64::from(hue)).abs() % 360.0;
      let delta = delta.min(360.0 - delta);
      assert!(delta < 3.0, "{name} hue {} != token {hue}", hct.hue());
    }
  }

  /// The token format is `serde` itself; the crate ships no wrapper around it,
  /// so this pins the field names a token file may use.
  /// Interaction feedback moves tone, so hue and chroma survive a hover or
  /// press instead of drifting toward grey the way an HSL lightness nudge does.
  #[test]
  fn tone_steps_move_tone_only() {
    // Interaction feedback moves tone, so hue and chroma survive a hover or a
    // press instead of drifting toward grey the way an HSL lightness nudge does
    // — and the step is a fraction of the gap to the surface, so the light and
    // dark themes step by the same fraction.
    let base = gpui::Hsla {
      h: 0.55,
      s: 0.6,
      l: 0.5,
      a: 0.8,
    };
    let surface = gpui::Hsla {
      h: 0.55,
      s: 0.6,
      l: 0.98,
      a: 1.0,
    };

    let toward = toward_surface(surface, base, 0.25);
    let away = away_from_surface(surface, base, 0.25);

    let before = hct_of_hsla(base);
    let toward_tone = hct_of_hsla(toward).tone().value();
    let away_tone = hct_of_hsla(away).tone().value();
    assert!(
      toward_tone > before.tone().value(),
      "toward the surface is lighter here"
    );
    assert!(away_tone < before.tone().value(), "away from it is darker");
    assert!(
      (f64::from(toward.a) - 0.8).abs() < 1e-6,
      "a tone step keeps the color's own alpha"
    );
    assert!((hct_of_hsla(toward).hue() - before.hue()).abs() < 1.0);
  }

  /// A wash on a known surface reaches its stated ratio in both modes, which is
  /// what replaces the per-mode alpha pair (`0.05` light, `0.08` dark).
  #[test]
  fn wash_is_the_same_step_in_both_modes() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      for contract in [Contrast::HINT, Contrast::SURFACE, Contrast::SELECTION] {
        let w = wash(colors.background, contract);
        assert!((w.a - 1.0).abs() < 1e-6, "a wash is opaque");
        let achieved = ratio(w, colors.background);
        assert!(
          (achieved - contract).abs() < 0.12,
          "wash at {contract} got {achieved:.2} (dark: {is_dark})"
        );
        // The wash is the surface's own hue and chroma moved in tone, so it
        // keeps the surface's hue. Measured in HCT rather than read off the HSL
        // channels: HSL's `h` is a sixty-degree bucket over a near-neutral, so
        // the two cannot be compared there.
        //
        // The bound is deliberately loose. A near-neutral surface has almost no
        // chroma, so its 8-bit output rounds the hue to whatever the quantised
        // RGB happens to say, and one more tone step can jump the reading by a
        // dozen degrees without the colour having moved. Asserting a tight
        // figure here would encode the rounding, not the design: it passed at
        // 1.3 and 1.4 and failed at 1.45 for exactly that reason.
        let drift = (hct_of_hsla(w).hue() - hct_of_hsla(colors.background).hue()).abs();
        assert!(
          drift < 30.0,
          "the wash drifted {drift:.1}° off the surface's hue (dark: {is_dark})"
        );
      }
    }
  }

  #[test]
  fn tokens_parse_from_serde() {
    let json = r#"{
      "primary": 248, "error": 24, "warning": 48, "success": 150, "info": 248,
      "accent": 130, "chroma": 34,
      "light_bg_tone": 98, "dark_bg_tone": 12, "surface_chroma": 0.6
    }"#;
    let toml = "primary = 248\nerror = 24\nwarning = 48\nsuccess = 150\ninfo = 248\naccent = 130\nchroma = 34\nlight_bg_tone = 98\ndark_bg_tone = 12\nsurface_chroma = 0.6\n";

    let from_json: ThemeTokens = serde_json::from_str(json).expect("json tokens should parse");
    let from_toml: ThemeTokens = toml::from_str(toml).expect("toml tokens should parse");

    assert_eq!(from_json.primary, 248.0);
    assert_eq!(from_toml.primary, 248.0);
    assert_eq!(from_json.light_bg_tone, 98.0);
    assert_eq!(from_json.light_bg_tone, 98.0);
    assert_eq!(from_toml.chroma, 34.0);
  }

  /// Every token whose prominence matters is one of the declared contracts, and
  /// the same contract in both modes.
  ///
  /// This is the invariant the palette used to lack: `border` and `track` were
  /// solved for a ratio while the fills were placed at a hand-picked tone, so a
  /// fill was 2.8:1 on the light page and 6.3:1 on the dark one. Listing the
  /// table is the point — a new token has to pick a contract, and picking one
  /// makes the ratio the same in both modes by construction.
  #[test]
  fn every_token_lands_on_a_declared_contract() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);

      let page = colors.background;
      let card = colors.card;

      for (name, color, surface, contract) in [
        ("foreground", colors.foreground, page, Contrast::INK),
        (
          "card_foreground",
          colors.card_foreground,
          card,
          Contrast::INK,
        ),
        (
          "muted_foreground",
          colors.muted_foreground,
          page,
          Contrast::SECONDARY_TEXT,
        ),
        (
          "tab_foreground",
          colors.tab_foreground,
          card,
          Contrast::BODY_TEXT,
        ),
        // Fills are solved against the page's ink, so that is the surface
        // their contract is stated against; the page ratio falls out of the
        // same budget and is checked separately.
        ("primary", colors.primary, colors.foreground, Contrast::FILL),
        ("danger", colors.danger, colors.foreground, Contrast::FILL),
        ("success", colors.success, colors.foreground, Contrast::FILL),
        ("orange", colors.orange, colors.foreground, Contrast::FILL),
        ("border", colors.border, page, Contrast::HAIRLINE),
        ("input", colors.input, page, Contrast::HAIRLINE),
        (
          "editor_invisible",
          colors.editor_invisible,
          page,
          Contrast::HAIRLINE,
        ),
        ("card", card, page, Contrast::SURFACE),
        ("popover", colors.popover, page, Contrast::SURFACE),
        ("scrollbar", colors.scrollbar, page, Contrast::SURFACE),
        ("drop_target", colors.drop_target, page, Contrast::SURFACE),
        ("selection", colors.selection, page, Contrast::SELECTION),
        (
          "tab_bar_segmented",
          colors.tab_bar_segmented,
          page,
          Contrast::TRACK,
        ),
        (
          "editor_line_number",
          colors.editor_line_number,
          page,
          Contrast::SECONDARY_TEXT,
        ),
        (
          "editor_active_line",
          colors.editor_active_line,
          page,
          Contrast::HINT,
        ),
        (
          "scrollbar_thumb",
          colors.scrollbar_thumb,
          page,
          // The thumb is solved against the page rather than against the ink:
          // it is a bar in a track, not a surface with glyphs on it, so it has
          // no ink to be held away from.
          Contrast::FILL * Contrast::FILL / Contrast::FILL,
        ),
      ] {
        let achieved = ratio(color, surface);
        // The solve nudges past the target so 8-bit output cannot round back
        // under it, so a solved token lands at its contract or just above —
        // within the percent that 8-bit sRGB quantisation moves a tone by.
        assert!(
          achieved >= contract * 0.98 && achieved <= contract * 1.2,
          "{name} sits at {achieved:.2}:1, not the declared contract {contract}:1 (dark: {is_dark})"
        );
      }

      // And a thumb reads stronger than the track it runs in.
      assert!(ratio(colors.scrollbar_thumb, page) > ratio(colors.scrollbar, page));
    }
  }

  /// Nothing in the palette is translucent, so nothing in it is a composite the
  /// mode decides the outcome of.
  ///
  /// The palette used to carry eight alpha tokens — muted text at 0.6, the
  /// selection at 0.3, line numbers at 0.4/0.45 — and every one of them meant a
  /// different thing on a light and a dark page, because compositing is linear
  /// in luminance while perception is not.
  #[test]
  fn structure_is_opaque_in_both_modes() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      // Every token but `transparent`. Listed rather than derived: adding a
      // token has to be a decision, and this list is where it gets made.
      macro_rules! opaque {
        ($($token:ident),* $(,)?) => {
          $(
            assert!(
              colors.$token.a > 0.999,
              concat!(stringify!($token), " carries an alpha (dark: {}): {}"),
              is_dark,
              colors.$token.a
            );
          )*
        };
      }
      opaque!(
        background,
        foreground,
        accent,
        accent_foreground,
        card,
        card_foreground,
        popover,
        popover_foreground,
        primary,
        primary_foreground,
        muted_foreground,
        border,
        input,
        success,
        success_foreground,
        warning,
        warning_foreground,
        danger,
        danger_foreground,
        info,
        info_foreground,
        red,
        red_foreground,
        green,
        green_foreground,
        blue,
        blue_foreground,
        orange,
        orange_foreground,
        scrollbar,
        scrollbar_thumb,
        scrollbar_thumb_hover,
        selection,
        caret,
        editor_background,
        editor_foreground,
        editor_active_line,
        editor_line_number,
        editor_active_line_number,
        editor_invisible,
        secondary,
        secondary_hover,
        secondary_foreground,
        tab_bar,
        tab_bar_segmented,
        tab_foreground,
        tab_active,
        tab_active_foreground,
        title_bar,
        drag_border,
        drop_target,
        tiles,
      );
    }
  }

  /// Syntax colors are solved for text against the editor background, in either
  /// mode.
  ///
  /// They used to be placed at the fill tone with the mode hard-coded to light:
  /// 2.8:1 on the light page — under the body-text ratio, for the one kind of
  /// text a reader stares at for hours — and 5.5:1 on the dark one.
  #[test]
  fn syntax_is_legible_in_both_modes() {
    let tokens = ThemeTokens::default();
    let hues = tokens.syntax;

    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      for (name, hue) in [
        ("keyword", hues.keyword),
        ("string", hues.string),
        ("function", hues.function),
        ("number", hues.number),
        ("type", hues.type_),
        ("comment", hues.comment),
      ] {
        let color = if name == "comment" {
          tokens.comment_color_in_mode(hue, is_dark)
        } else {
          tokens.syntax_color_in_mode(hue, is_dark)
        };
        let achieved = ratio(color, colors.editor_background);
        assert!(
          achieved >= Contrast::BODY_TEXT - 0.1,
          "{name} only reaches {achieved:.2}:1 in the editor (dark: {is_dark})"
        );
      }
    }

    // And they follow the mode rather than the tokens.
    assert!(
      (tone_of_hsla(tokens.syntax_color_in_mode(hues.keyword, false)).value()
        - tone_of_hsla(tokens.syntax_color_in_mode(hues.keyword, true)).value())
      .abs()
        > 5.0
    );
  }

  /// A comment keeps its hue but drops most of the chroma, so it recedes
  /// instead of holding a hue hostage.
  #[test]
  fn comments_are_quieter_than_code() {
    let tokens = ThemeTokens::default();
    for is_dark in [false, true] {
      let comment = tokens.comment_color_in_mode(tokens.syntax.comment, is_dark);
      let code = tokens.syntax_color_in_mode(tokens.syntax.keyword, is_dark);
      let comment_chroma = hct_of_hsla(comment).chroma();
      let code_chroma = hct_of_hsla(code).chroma();
      assert!(
        comment_chroma < code_chroma * 0.6,
        "a comment is quieter than code: {comment_chroma:.1} vs {code_chroma:.1}"
      );
    }
  }

  /// The syntax palette is twelve hues that are actually apart, with the token
  /// kinds that belong together sharing one.
  ///
  /// Forty token names against a hue circle that fits about twelve
  /// distinguishable colors at one tone and chroma: the aliases are the design,
  /// so they are pinned here. What is not acceptable is an *accidental* alias —
  /// the table used to have `title` at 2.8° and `variable` at 8.8°, two colors
  /// a reader cannot tell apart.
  #[test]
  fn syntax_hues_are_twelve_groups_apart() {
    use woocraft_colors::Hct;

    use super::SyntaxTokenHues;

    let hues = SyntaxTokenHues::default();
    let all = [
      hues.attribute,
      hues.boolean,
      hues.comment,
      hues.comment_doc,
      hues.constant,
      hues.constructor,
      hues.embedded,
      hues.emphasis,
      hues.emphasis_strong,
      hues.enum_,
      hues.function,
      hues.hint,
      hues.keyword,
      hues.label,
      hues.link_text,
      hues.link_uri,
      hues.number,
      hues.operator,
      hues.predictive,
      hues.preproc,
      hues.primary,
      hues.property,
      hues.punctuation,
      hues.punctuation_bracket,
      hues.punctuation_delimiter,
      hues.punctuation_list_marker,
      hues.punctuation_special,
      hues.string,
      hues.string_escape,
      hues.string_regex,
      hues.string_special,
      hues.string_special_symbol,
      hues.tag,
      hues.tag_doctype,
      hues.text_literal,
      hues.title,
      hues.type_,
      hues.variable,
      hues.variable_special,
      hues.variant,
    ];

    let mut distinct: Vec<f32> = Vec::new();
    for hue in all {
      if !distinct.iter().any(|kept| (kept - hue).abs() < 0.5) {
        distinct.push(hue);
      }
    }
    assert_eq!(
      distinct.len(),
      12,
      "twelve hues, got {}: {distinct:?}",
      distinct.len()
    );

    let tokens = ThemeTokens::default();
    let tone = tokens.fill_tone(false);
    let chroma = tokens.fill_chroma(false);
    for (index, a) in distinct.iter().enumerate() {
      for b in distinct.iter().skip(index + 1) {
        let distance =
          Hct::new(f64::from(*a), chroma, tone).distance(Hct::new(f64::from(*b), chroma, tone));
        assert!(
          distance >= 5.0,
          "{a}° and {b}° are {distance:.1} apart in CAM16-UCS"
        );
      }
    }
  }

  /// Every *semantic* fill carries one chroma and one tone, and both are
  /// reachable.
  ///
  /// This is the invariant the palette states: a role varies on hue and nothing
  /// else. The chroma is solved over the six semantic hues at both modes'
  /// tones, so none of them is gamut-mapped and the answer is one number rather
  /// than two that happen to be close.
  ///
  /// The raw wheel roles are built at the same chroma but are not capped for,
  /// so `green` and `cyan` — which sit in the gamut's tightest arc — come out
  /// gamut-mapped. That is the trade the cap makes: they are asked to be *a*
  /// green and *a* cyan, not to match a role.
  #[test]
  fn semantic_fills_share_one_chroma_and_one_tone() {
    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      let expected_chroma = tokens.fill_chroma(is_dark);
      let expected_tone = tokens.fill_tone(is_dark).value();

      for (name, fill) in [
        ("primary", colors.primary),
        ("info", colors.info),
        ("warning", colors.warning),
        ("danger", colors.danger),
        ("secondary", colors.secondary),
        ("accent", colors.accent),
        ("success", colors.success),
      ] {
        let hct = hct_of_hsla(fill);
        // 8-bit output quantises chroma by up to half a unit, so the check is
        // "same chroma", not "same float".
        assert!(
          (hct.chroma() - expected_chroma).abs() < 0.8,
          "{name} chroma {:.2} != {expected_chroma:.2} (dark: {is_dark})",
          hct.chroma()
        );
        assert!(
          (hct.tone().value() - expected_tone).abs() < 0.5,
          "{name} tone {:.2} != {expected_tone:.2} (dark: {is_dark})",
          hct.tone().value()
        );
      }

      // The wheel roles share the tone, and their chroma is the same value or
      // the wall, never more.
      for (name, fill) in [
        ("red", colors.red),
        ("green", colors.green),
        ("blue", colors.blue),
        ("orange", colors.orange),
      ] {
        let hct = hct_of_hsla(fill);
        assert!(
          hct.chroma() <= expected_chroma + 0.8,
          "{name} chroma {:.2} is above the shared {expected_chroma:.2} (dark: {is_dark})",
          hct.chroma()
        );
        assert!(
          (hct.tone().value() - expected_tone).abs() < 0.5,
          "{name} tone {:.2} != {expected_tone:.2} (dark: {is_dark})",
          hct.tone().value()
        );
      }
    }
  }

  /// The chroma is one number, not two that happen to be close.
  ///
  /// The wall moves with tone, so solving it per mode gave 39.26 and 40.06 — a
  /// palette whose dark theme is 2% more saturated than its light one for no
  /// reason a reader could name. Both modes' tones are capped for together.
  #[test]
  fn fill_chroma_does_not_depend_on_the_mode() {
    let tokens = ThemeTokens::default();
    assert!(
      (tokens.fill_chroma(false) - tokens.fill_chroma(true)).abs() < 1e-9,
      "fill chroma drifted between modes: {:.4} vs {:.4}",
      tokens.fill_chroma(false),
      tokens.fill_chroma(true)
    );
    assert!(
      (tokens.text_chroma(false) - tokens.text_chroma(true)).abs() < 1e-9,
      "syntax chroma drifted between modes"
    );
  }

  /// A fill sits the same distance from the text on it in both modes, and that
  /// distance is what the palette trades against its distance from the page.
  ///
  /// The two ratios multiply to [`Contrast::INK`], so neither can be raised
  /// without lowering the other. `Contrast::FILL` is their balance point, which
  /// is why the page ratio here is the same 3.87:1 as the ink ratio rather than
  /// the 3.0:1 a 4:1 page solve left behind.
  #[test]
  fn a_fill_keeps_one_distance_from_the_ink_in_both_modes() {
    let tokens = ThemeTokens::default();
    let light = ThemeColors::from_tokens(tokens, false);
    let dark = ThemeColors::from_tokens(tokens, true);

    for (name, a, b, page_a, page_b) in [
      (
        "primary",
        light.primary,
        dark.primary,
        light.background,
        dark.background,
      ),
      (
        "danger",
        light.danger,
        dark.danger,
        light.background,
        dark.background,
      ),
      (
        "accent",
        light.accent,
        dark.accent,
        light.background,
        dark.background,
      ),
    ] {
      let ink_a = ratio(a, light.foreground);
      let ink_b = ratio(b, dark.foreground);
      assert!(
        (ink_a - ink_b).abs() < 0.12,
        "{name} is {ink_a:.2}:1 from the ink in one mode and {ink_b:.2}:1 in the other"
      );
      assert!(
        ink_a >= Contrast::FILL * 0.98,
        "{name} is closer to the ink than the contract allows: {ink_a:.2}"
      );

      // And both of its jobs together are the ink's own budget.
      let budget_a = ratio(a, page_a) * ink_a;
      assert!(
        (budget_a - Contrast::INK).abs() < 0.4,
        "{name} spends {budget_a:.2} of the ink's {:.2} budget (light)",
        Contrast::INK
      );
      let budget_b = ratio(b, page_b) * ink_b;
      assert!(
        (budget_b - Contrast::INK).abs() < 0.4,
        "{name} spends {budget_b:.2} of the ink's {:.2} budget (dark)",
        Contrast::INK
      );
    }
  }

  /// Every fill the theme names clears the non-text floor against its page.
  ///
  /// This is the constraint that makes the balance point a balance: a fill
  /// traded further toward the ink drops under 3:1 against the page, which is
  /// the one ratio a block of color has to keep.
  #[test]
  fn every_fill_clears_the_non_text_floor() {
    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let colors = ThemeColors::from_tokens(tokens, is_dark);

      for (name, fill) in [
        ("primary", colors.primary),
        ("info", colors.info),
        ("warning", colors.warning),
        ("danger", colors.danger),
        ("secondary", colors.secondary),
        ("accent", colors.accent),
        ("success", colors.success),
        ("orange", colors.orange),
      ] {
        let achieved = ratio(fill, colors.background);
        assert!(
          achieved >= Contrast::LARGE_TEXT,
          "{name} is only {achieved:.2}:1 against the page (dark: {is_dark})"
        );
      }
    }
  }

  /// The semantic hues are distinguishable at the shared chroma.
  ///
  /// Six roles, one tone, one chroma: hue is the only axis they have, so the
  /// spacing is what keeps them from reading as the same color. The palette is
  /// capped for exactly these six, which is the trade the cap makes — the raw
  /// wheel roles below are not capped for and are spaced only by name.
  #[test]
  fn semantic_fills_are_apart_at_the_shared_chroma() {
    use woocraft_colors::Hct;

    let tokens = ThemeTokens::default();
    let tone = tokens.fill_tone(false);
    let chroma = tokens.fill_chroma(false);
    let hues = [
      ("primary", tokens.primary),
      ("info", tokens.info),
      ("warning", tokens.warning),
      ("danger", tokens.error),
      ("secondary", tokens.secondary),
      ("accent", tokens.accent),
    ];

    for (index, (name_a, a)) in hues.iter().enumerate() {
      for (name_b, b) in hues.iter().skip(index + 1) {
        let distance =
          Hct::new(f64::from(*a), chroma, tone).distance(Hct::new(f64::from(*b), chroma, tone));
        assert!(
          distance >= 4.5,
          "{name_a} and {name_b} are only {distance:.1} apart"
        );
      }
    }
  }

  /// Nothing the palette paints is gamut-mapped: the cap is taken over the hues
  /// and tones that are actually used.
  ///
  /// The cap used to be taken over the whole hue circle, which is 4 units
  /// tighter than the tightest semantic hue — every fill was held back for a
  /// cyan the palette never paints. The wheel is allowed to leave the gamut
  /// now; what is not allowed is a named role leaving it.
  #[test]
  fn no_semantic_hue_is_gamut_mapped() {
    use woocraft_colors::HctSolver;

    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let tone = tokens.fill_tone(is_dark);
      let chroma = tokens.fill_chroma(is_dark);

      for (name, hue) in [
        ("primary", tokens.primary),
        ("info", tokens.info),
        ("warning", tokens.warning),
        ("danger", tokens.error),
        ("secondary", tokens.secondary),
        ("accent", tokens.accent),
      ] {
        let achieved = HctSolver::solve_to_cam(f64::from(hue), chroma, tone.value()).chroma();
        // A chroma read back out of an 8-bit sRGB color carries about half a
        // unit of quantisation noise, so that is the resolution of this check.
        assert!(
          achieved >= chroma - 0.6,
          "{name} at {hue}° only holds {achieved:.2} of {chroma:.2} (dark: {is_dark})"
        );
      }
    }
  }

  /// Syntax tokens share one chroma and one tone for the same reason.
  #[test]
  fn syntax_shares_one_chroma_and_one_tone() {
    let tokens = ThemeTokens::default();
    let hues = tokens.syntax;
    let all = [
      hues.attribute,
      hues.boolean,
      hues.comment_doc,
      hues.constant,
      hues.constructor,
      hues.embedded,
      hues.emphasis,
      hues.enum_,
      hues.function,
      hues.hint,
      hues.keyword,
      hues.label,
      hues.link_text,
      hues.link_uri,
      hues.number,
      hues.operator,
      hues.predictive,
      hues.preproc,
      hues.primary,
      hues.property,
      hues.punctuation,
      hues.punctuation_bracket,
      hues.punctuation_delimiter,
      hues.punctuation_list_marker,
      hues.punctuation_special,
      hues.string,
      hues.string_escape,
      hues.string_regex,
      hues.string_special,
      hues.string_special_symbol,
      hues.tag,
      hues.tag_doctype,
      hues.text_literal,
      hues.title,
      hues.type_,
      hues.variable,
      hues.variable_special,
      hues.variant,
    ];

    for is_dark in [false, true] {
      let expected_chroma = tokens.text_chroma(is_dark);
      let expected_tone = tokens.text_tone(is_dark).value();
      for hue in all {
        let hct = hct_of_hsla(tokens.syntax_color_in_mode(hue, is_dark));
        assert!(
          (hct.chroma() - expected_chroma).abs() < 0.8,
          "syntax hue {hue} chroma {:.2} != {expected_chroma:.2}",
          hct.chroma()
        );
        assert!((hct.tone().value() - expected_tone).abs() < 0.5);
      }
    }
  }

  /// The wheel aliases *are* their semantic counterparts, not colours near
  /// them.
  ///
  /// `red`, `green` and `blue` used to be tokens of their own, which is how the
  /// palette ended up with two reds a reader could not tell apart and a
  /// maintainer could set to different hues. They are aliases now, and this
  /// pins that: not "close enough", but the same channel values.
  #[test]
  fn wheel_aliases_are_their_semantic_fills() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);

      for (alias, alias_fg, semantic, semantic_fg) in [
        (
          colors.red,
          colors.red_foreground,
          colors.danger,
          colors.danger_foreground,
        ),
        (
          colors.green,
          colors.green_foreground,
          colors.success,
          colors.success_foreground,
        ),
        (
          colors.blue,
          colors.blue_foreground,
          colors.primary,
          colors.primary_foreground,
        ),
      ] {
        assert_eq!(
          alias, semantic,
          "an alias drifted from its semantic fill (dark: {is_dark})"
        );
        assert_eq!(
          alias_fg, semantic_fg,
          "an alias's foreground drifted from its semantic fill (dark: {is_dark})"
        );
      }
    }
  }

  /// `orange` is `warning`, under the name a chart or a terminal slot looks
  /// for.
  ///
  /// The palette used to carry an `orange` hue a step away from `warning` — and
  /// before that a `yellow` that was a second amber under another name. Both
  /// are two swatches a reader cannot tell apart and a maintainer can set to
  /// different values, so the role is an alias.
  #[test]
  fn orange_is_warning() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      assert_eq!(colors.orange, colors.warning);
      assert_eq!(colors.orange_foreground, colors.warning_foreground);
    }
  }

  /// Chart series are spaced so that a multi-series chart can be read.
  ///
  /// The series used to be semantic fills in a cycle, which repeats: `primary`
  /// and `blue` are one hue, and `accent` sat 3.7 CAM16-UCS units from `cyan`,
  /// so a ten-series chart showed five distinguishable colours and two twins.
  #[test]
  fn series_hues_are_apart() {
    use woocraft_colors::Hct;

    let tokens = ThemeTokens::default();
    let tone = tokens.fill_tone(false);
    let chroma = tokens.fill_chroma(false);

    for (index, a) in tokens.series.iter().enumerate() {
      for b in tokens.series.iter().skip(index + 1) {
        let distance =
          Hct::new(f64::from(*a), chroma, tone).distance(Hct::new(f64::from(*b), chroma, tone));
        assert!(
          distance >= 6.0,
          "series {a}° and {b}° are only {distance:.1} apart"
        );
      }
    }
  }
}
