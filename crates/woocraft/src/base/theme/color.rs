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
  pub yellow: Hsla,
  pub yellow_foreground: Hsla,
  pub cyan: Hsla,
  pub cyan_foreground: Hsla,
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
  #[serde(default = "default_red_hue")]
  pub red: f32,
  #[serde(default = "default_green_hue")]
  pub green: f32,
  #[serde(default = "default_blue_hue")]
  pub blue: f32,
  #[serde(default = "default_yellow_hue")]
  pub yellow: f32,
  #[serde(default = "default_cyan_hue")]
  pub cyan: f32,
  pub accent: f32,
  #[serde(default = "default_secondary_hue")]
  pub secondary: f32,
  /// The most chroma a fill asks for.
  ///
  /// Every fill shares one chroma and one tone, so the only axis a role varies
  /// on is hue. This is the *request*, not the result: what the sRGB gamut can
  /// hold varies by more than 2.5x across the hue circle, so the fills are
  /// built at the largest chroma every hue can hold at the fill tone — see
  /// [`Self::fill_chroma`]. Holding a fixed number here is what let the palette
  /// overflow the gamut: a chroma that fitted one tone silently clipped as soon
  /// as the tone was solved from a contrast contract, and the tight hues came
  /// out duller than their neighbours.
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
  /// small but non-zero: a trace of the primary hue is what keeps a surface
  /// from looking flat grey.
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

fn default_red_hue() -> f32 {
  ROLE_HUES.red
}

fn default_green_hue() -> f32 {
  ROLE_HUES.green
}

fn default_blue_hue() -> f32 {
  ROLE_HUES.blue
}

fn default_yellow_hue() -> f32 {
  ROLE_HUES.yellow
}

fn default_cyan_hue() -> f32 {
  ROLE_HUES.cyan
}

/// The hue of each role, spaced by measured CAM16-UCS distance at the fill tone
/// and chroma.
///
/// Twelve roles, eleven hues: `blue` is the same hue as `primary`, because the
/// raw blue role *is* the brand blue until a theme says otherwise. Every other
/// pair is 24° or more apart, which is the closest two hues can be before they
/// read as the same colour at this chroma.
///
/// Each hue is the closest one to what the role is called — `error` is the
/// red-orange end, `red` the crimson one, `warning` orange, `yellow` yellow,
/// `success` the green, `green` the emerald that follows it, `cyan` cyan,
/// `info` azure, `primary`/`blue` blue, `secondary` violet, `accent` magenta.
/// Splitting the families is what keeps them apart: `danger` and `red` were the
/// same color, and so were `accent` and `cyan` at ten degrees.
struct RoleHues {
  primary: f32,
  error: f32,
  warning: f32,
  success: f32,
  info: f32,
  red: f32,
  green: f32,
  blue: f32,
  yellow: f32,
  cyan: f32,
  accent: f32,
  secondary: f32,
}

static ROLE_HUES: RoleHues = RoleHues {
  primary: 259.5,
  error: 20.0,
  warning: 61.5,
  success: 144.5,
  info: 235.5,
  red: 355.5,
  green: 186.5,
  blue: 259.5,
  yellow: 103.5,
  cyan: 210.5,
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
      red: ROLE_HUES.red,
      green: ROLE_HUES.green,
      blue: ROLE_HUES.blue,
      yellow: ROLE_HUES.yellow,
      cyan: ROLE_HUES.cyan,
      accent: ROLE_HUES.accent,
      secondary: ROLE_HUES.secondary,
      chroma: 45.0,
      light_bg_tone: 98.0,
      dark_bg_tone: 12.0,
      series: default_series_hues(),
      surface_chroma: 0.6,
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
  pub fn fill_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    hct_to_hsla(
      Hct::new(
        f64::from(hue),
        f64::from(self.chroma),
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
  /// Solved, not picked: the fill reaches [`Contrast::FILL`] against the page
  /// in either mode, so a filled control is exactly as prominent whichever mode
  /// is on. A hand-picked pair of fill tones cannot do that, because the same
  /// tone distance is a different contrast ratio on each side of the scale.
  ///
  /// `FILL` is also the ratio at which the two pages' solutions meet, so the
  /// fills of a light and a dark theme land within two tones of each other: a
  /// fill is one color in both modes, and only the page under it differs.
  pub fn fill_tone(&self, is_dark: bool) -> Tone {
    against(self.bg_tone(is_dark), Contrast::FILL)
  }

  /// The tone body text — including syntax tokens — is readable at.
  pub fn text_tone(&self, is_dark: bool) -> Tone {
    against(self.bg_tone(is_dark), Contrast::BODY_TEXT)
  }

  /// The chroma every fill is built at: the request, capped by the largest
  /// chroma the sRGB gamut holds at *every* hue at this mode's fill tone.
  ///
  /// Solved rather than picked, because a fixed chroma cannot be right for more
  /// than one tone. The cap is taken over the whole hue circle, not over the
  /// hues this theme happens to use, so a role whose hue is changed later
  /// cannot quietly come out duller than its neighbours.
  pub fn fill_chroma(&self, is_dark: bool) -> f64 {
    self.chroma_ceiling(self.fill_tone(is_dark))
  }

  /// The same, at the tone syntax tokens are drawn at.
  pub fn text_chroma(&self, is_dark: bool) -> f64 {
    self.chroma_ceiling(self.text_tone(is_dark))
  }

  fn chroma_ceiling(&self, tone: Tone) -> f64 {
    f64::from(self.chroma).min(Hct::max_chroma_over_hues(tone) - CHROMA_MARGIN)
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
fn neutral_surface(tokens: &ThemeTokens, tone: Tone, hue: f32) -> Hct {
  Hct::new(f64::from(hue), f64::from(tokens.surface_chroma), tone)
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
    // One chroma and one tone for every fill, in both modes: the only axis a
    // role varies on is hue. Chroma is set high enough that the wide arcs (red,
    // magenta, purple) stay vivid, which means the narrow ones — cyan-to-teal,
    // and amber in a light theme — are gamut-mapped down. That is deliberate:
    // holding chroma low enough for every hue would grey out the whole palette.
    // The palette example draws the resulting wall on its hue bar.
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
    let red = fill(tokens.red);
    let green = fill(tokens.green);
    let blue = fill(tokens.blue);
    let yellow = fill(tokens.yellow);
    let cyan = fill(tokens.cyan);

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
    let red_foreground = fill_foreground(red);
    let green_foreground = fill_foreground(green);
    let blue_foreground = fill_foreground(blue);
    let yellow_foreground = fill_foreground(yellow);
    let cyan_foreground = fill_foreground(cyan);

    // Every surface picks a foreground that reaches the ink ratio against it.
    // No candidate list, no audit: the tone axis answers this, and asking for
    // more than the minimum keeps body text solidly readable instead of landing
    // at the threshold.
    let foreground = background.foreground(Contrast::INK);
    let card_foreground = card.foreground(Contrast::INK);
    let popover_foreground = card_foreground;
    let accent_foreground = fill_foreground(accent);
    let primary_foreground = primary.foreground(Contrast::BODY_TEXT);
    // Secondary text is the page's own hue solved for the body-text ratio, so
    // it is quieter than `foreground` by a stated amount and by the same amount
    // in both modes. It used to be the foreground at 60% alpha, which
    // composited to 3.8:1 on the light page and 5.2:1 on the dark one — below
    // the body-text ratio in one mode and well above it in the other.
    let muted_foreground = hct_to_hsla(background.foreground(Contrast::BODY_TEXT), 1.0);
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
    let editor_line_number = track;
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
      yellow: hct_to_hsla(yellow, 1.0),
      yellow_foreground,
      cyan: hct_to_hsla(cyan, 1.0),
      cyan_foreground,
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
      yellow: scale_alpha(self.yellow, alpha),
      yellow_foreground: scale_alpha(self.yellow_foreground, alpha),
      cyan: scale_alpha(self.cyan, alpha),
      cyan_foreground: scale_alpha(self.cyan_foreground, alpha),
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

  use woocraft_colors::Contrast;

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
  #[test]
  fn border_keeps_the_surface_hue() {
    let colors = ThemeColors::from_tokens(ThemeTokens::default(), false);
    assert!((colors.border.h - colors.background.h).abs() < 1e-6);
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
  fn muted_foreground_is_solved_for_body_text() {
    // Secondary text is the page's own hue solved for the body-text ratio — not
    // the foreground at an alpha, which composited to 3.8:1 on the light page
    // and 5.2:1 on the dark one: below the contract in one mode, far above it
    // in the other.
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      assert!(
        (colors.muted_foreground.a - 1.0).abs() < 1e-6,
        "it is opaque"
      );

      let achieved = ratio(colors.background, colors.muted_foreground);
      assert!(
        (achieved - Contrast::BODY_TEXT).abs() < 0.15,
        "muted text sits at the body-text ratio in both modes, got {achieved:.2} (dark: {is_dark})"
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
      assert!(
        chroma < 3.0,
        "secondary text stays as neutral as the page, got chroma {chroma:.1}"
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
        ("red", colors.red),
        ("green", colors.green),
        ("blue", colors.blue),
        ("yellow", colors.yellow),
        ("cyan", colors.cyan),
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
        ("red", colors.red, colors.red_foreground),
        ("green", colors.green, colors.green_foreground),
        ("blue", colors.blue, colors.blue_foreground),
        ("yellow", colors.yellow, colors.yellow_foreground),
        ("cyan", colors.cyan, colors.cyan_foreground),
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
      red: 270.0,
      green: 300.0,
      blue: 330.0,
      yellow: 15.0,
      cyan: 345.0,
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
      ("red", colors.red, tokens.red),
      ("green", colors.green, tokens.green),
      ("blue", colors.blue, tokens.blue),
      ("yellow", colors.yellow, tokens.yellow),
      ("cyan", colors.cyan, tokens.cyan),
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
        assert!(
          (w.h - colors.background.h).abs() < 1e-6,
          "and keeps the surface's hue"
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
          Contrast::BODY_TEXT,
        ),
        (
          "tab_foreground",
          colors.tab_foreground,
          card,
          Contrast::BODY_TEXT,
        ),
        ("primary", colors.primary, page, Contrast::FILL),
        ("danger", colors.danger, page, Contrast::FILL),
        ("success", colors.success, page, Contrast::FILL),
        ("cyan", colors.cyan, page, Contrast::FILL),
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
          Contrast::TRACK,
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
          Contrast::FILL,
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
        yellow,
        yellow_foreground,
        cyan,
        cyan_foreground,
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

  /// Every fill carries one chroma and one tone, and both are reachable.
  ///
  /// This is the invariant the palette states: a role varies on hue and nothing
  /// else. It used to be a claim rather than a fact, because the shared chroma
  /// was a fixed number and the gamut's ceiling moves with tone: at the solved
  /// fill tones the request exceeded the wall for cyan, accent and the two
  /// yellows, so those roles came out duller than their neighbours — a chart or
  /// a badge row showed it.
  #[test]
  fn fills_share_one_chroma_and_one_tone() {
    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      let expected_chroma = tokens.fill_chroma(is_dark);
      let expected_tone = tokens.fill_tone(is_dark).value();

      for (name, fill) in [
        ("primary", colors.primary),
        ("info", colors.info),
        ("blue", colors.blue),
        ("accent", colors.accent),
        ("secondary", colors.secondary),
        ("success", colors.success),
        ("green", colors.green),
        ("warning", colors.warning),
        ("yellow", colors.yellow),
        ("danger", colors.danger),
        ("red", colors.red),
        ("cyan", colors.cyan),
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
    }
  }

  /// A fill is the same color in both modes; only the page under it changes.
  ///
  /// This is what `Contrast::FILL` was chosen for: at 4:1 the light and the
  /// dark page solve to the same fill tone, so the chroma the gamut holds there
  /// is the same too. A palette whose fills drift between modes is two
  /// palettes.
  #[test]
  fn fills_match_across_modes() {
    let tokens = ThemeTokens::default();

    let light_tone = tokens.fill_tone(false).value();
    let dark_tone = tokens.fill_tone(true).value();
    assert!(
      (light_tone - dark_tone).abs() < 2.0,
      "fill tones drifted apart: {light_tone:.1} vs {dark_tone:.1}"
    );

    let light_chroma = tokens.fill_chroma(false);
    let dark_chroma = tokens.fill_chroma(true);
    assert!(
      (light_chroma - dark_chroma).abs() < 1.5,
      "fill chroma drifted apart: {light_chroma:.2} vs {dark_chroma:.2}"
    );

    // And the same role is recognisably the same color in both modes.
    let light = ThemeColors::from_tokens(tokens, false);
    let dark = ThemeColors::from_tokens(tokens, true);
    for (name, a, b) in [
      ("primary", light.primary, dark.primary),
      ("danger", light.danger, dark.danger),
      ("cyan", light.cyan, dark.cyan),
    ] {
      let distance = hct_of_hsla(a).distance(hct_of_hsla(b));
      assert!(
        distance < 6.0,
        "{name} is a different color in each mode ({distance:.1} apart)"
      );
    }
  }

  /// Nothing in the fill set is gamut-mapped, so the palette example's dimmed
  /// band has nothing to mark.
  ///
  /// The cap is taken over the whole hue circle rather than over the hues in
  /// use, so changing a role's hue cannot put it back over the wall.
  #[test]
  fn every_hue_holds_the_fill_chroma() {
    use woocraft_colors::HctSolver;

    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let tone = tokens.fill_tone(is_dark);
      let chroma = tokens.fill_chroma(is_dark);

      for hue in 0..360 {
        let achieved = HctSolver::solve_to_cam(f64::from(hue), chroma, tone.value()).chroma();
        // A chroma read back out of an 8-bit sRGB color carries about half a
        // unit of quantisation noise, so that is the resolution of this check:
        // anything larger would mean the request really did leave the gamut.
        assert!(
          achieved >= chroma - 0.6,
          "hue {hue}° only holds {achieved:.2} of {chroma:.2} (dark: {is_dark})"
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

  /// The roles are distinguishable by hue, which is the only axis they have.
  ///
  /// `blue` is the documented duplicate of `primary` — the raw blue role is the
  /// brand blue — so it is excluded. Every other pair has to clear the
  /// just-noticeable difference by a comfortable margin.
  #[test]
  fn fill_hues_are_distinguishable() {
    use woocraft_colors::Hct;

    let tokens = ThemeTokens::default();
    let tone = tokens.fill_tone(false);
    let chroma = tokens.fill_chroma(false);
    let hues = [
      ("primary", tokens.primary),
      ("info", tokens.info),
      ("accent", tokens.accent),
      ("secondary", tokens.secondary),
      ("success", tokens.success),
      ("green", tokens.green),
      ("warning", tokens.warning),
      ("yellow", tokens.yellow),
      ("danger", tokens.error),
      ("red", tokens.red),
      ("cyan", tokens.cyan),
    ];

    for (index, (name_a, a)) in hues.iter().enumerate() {
      for (name_b, b) in hues.iter().skip(index + 1) {
        let distance =
          Hct::new(f64::from(*a), chroma, tone).distance(Hct::new(f64::from(*b), chroma, tone));
        assert!(
          distance >= 4.0,
          "{name_a} and {name_b} are only {distance:.1} apart"
        );
      }
    }

    // And the documented duplicate really is one.
    assert!((tokens.blue - tokens.primary).abs() < 0.5);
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
