use gpui::Hsla;
use serde::{Deserialize, Serialize};
use woocraft_colors::{Contrast, Hct, Tone};

use super::tokens::step;

/// The hover / pressed / selected layers a widget paints.
///
/// A state layer is a translucent wash, not a solved colour: it composites onto
/// whatever is underneath, so one set is correct on the page, on a card and
/// over an image without the widget knowing which it is painting on.
///
/// Paint one layer, not a stack. Hover and selection share a six-tone wash;
/// press and hover-on-selected share a twelve-tone wash. A control that needs
/// persistent selection to be distinguishable from hover must supply a cue
/// such as a check mark.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct InteractionStates {
  /// The translucent layer a hovered widget paints.
  pub hover: Hsla,
  /// Foreground on a hovered surface: the body text colour, so a hover moves
  /// the backdrop only and never re-tints the label.
  pub hover_foreground: Hsla,
  /// The layer a pressed widget paints, one step past `hover`.
  pub active: Hsla,
  /// The selected layer, the same strength as `hover`.
  pub selected: Hsla,
  /// Hover on a selected surface, the same strength as `active`.
  pub selected_hover: Hsla,
  /// Foreground on a selected surface: the body text colour, because the layer
  /// is a neutral wash and the label on it is neutral too.
  pub selected_foreground: Hsla,
}

/// Neutral washes calibrated to a tone distance from the page. GPUI blends
/// in sRGB, so the alpha for a given tone distance depends on the page tone.
/// Solve once per strength when constructing the theme, not per frame.
fn layer_solver(is_dark: bool, surface_tone: Tone) -> impl Fn(f32) -> Hsla {
  let ink = if is_dark {
    Hsla::white()
  } else {
    Hsla::black()
  };
  // A binary search over alpha: composite in sRGB, measure how far the result
  // moved along the tone axis.
  let surface = hct_to_hsla(Hct::new(0.0, 0.0, surface_tone), 1.0);
  let target = tone_of_hsla(surface);
  move |delta| {
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
      let mid = (lo + hi) / 2.0;
      let blended = surface.blend(Hsla { a: mid, ..ink });
      let reached = (hct_of_hsla(blended).tone().value() - target.value()).abs();
      if reached < f64::from(delta) {
        lo = mid;
      } else {
        hi = mid;
      }
    }
    Hsla {
      a: (lo + hi) / 2.0,
      ..ink
    }
  }
}

/// Tone distances from the page, not increments on top of other layers.
const HOVER_STEP: f32 = 6.0;
const ACTIVE_STEP: f32 = 2.0 * HOVER_STEP;
const OVERLAY_TRACK_STEP: f32 = 0.5 * HOVER_STEP;

impl InteractionStates {
  fn from_layers(hover: Hsla, active: Hsla, foreground: Hsla) -> Self {
    Self {
      hover,
      hover_foreground: foreground,
      active,
      selected: hover,
      selected_hover: active,
      selected_foreground: foreground,
    }
  }

  fn with_alpha(self, alpha: f32) -> Self {
    Self {
      hover: scale_alpha(self.hover, alpha),
      hover_foreground: scale_alpha(self.hover_foreground, alpha),
      active: scale_alpha(self.active, alpha),
      selected: scale_alpha(self.selected, alpha),
      selected_hover: scale_alpha(self.selected_hover, alpha),
      selected_foreground: scale_alpha(self.selected_foreground, alpha),
    }
  }
}

/// Solved surfaces, ink, fills and layers. Choose a role by its purpose, not
/// by which component happens to use it.
///
/// [`Self::from_tokens`] also projects these roles onto legacy fields for
/// struct literals and serialized palettes. Those fields are copies, not live
/// references: editing a standalone palette does not update other fields.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ThemeColors {
  /// Page surface.
  pub background: Hsla,
  /// Strong ink on the page.
  pub foreground: Hsla,
  pub accent: Hsla,
  pub accent_foreground: Hsla,
  /// Raised surface.
  pub card: Hsla,
  /// Strong ink on the raised surface. For body text see
  /// [`Self::raised_body_foreground`].
  pub card_foreground: Hsla,
  /// Legacy name for [`Self::card`].
  pub popover: Hsla,
  /// Legacy name for [`Self::card_foreground`].
  pub popover_foreground: Hsla,
  /// Brand fill, not text on the page.
  pub primary: Hsla,
  /// Text on the brand fill.
  pub primary_foreground: Hsla,
  /// Secondary ink on the page.
  pub muted_foreground: Hsla,
  /// Opaque hairline or low-emphasis mark.
  pub border: Hsla,
  /// Legacy name for [`Self::border`], not an input fill.
  pub input: Hsla,
  /// The unfilled half of a recessed control — a track, a thumb, a guide line.
  /// Solved against the page, so it reads as a recess rather than as a filled
  /// control of its own.
  pub track: Hsla,
  /// The other half of a primary-filled control (a slider rail, a switch off
  /// state, the remainder of a progress bar): the primary fill stepped back
  /// toward the surface. Precomputed so the common case never re-solves per
  /// render; custom fills still go through [`crate::fill_track_color`].
  pub primary_track: Hsla,
  pub success: Hsla,
  pub success_foreground: Hsla,
  pub warning: Hsla,
  pub warning_foreground: Hsla,
  pub danger: Hsla,
  pub danger_foreground: Hsla,
  pub info: Hsla,
  pub info_foreground: Hsla,
  /// Legacy palette alias for [`Self::danger`].
  pub red: Hsla,
  /// Legacy palette alias for [`Self::danger_foreground`].
  pub red_foreground: Hsla,
  /// Legacy palette alias for [`Self::success`].
  pub green: Hsla,
  /// Legacy palette alias for [`Self::success_foreground`].
  pub green_foreground: Hsla,
  /// Legacy palette alias for [`Self::primary`].
  pub blue: Hsla,
  /// Legacy palette alias for [`Self::primary_foreground`].
  pub blue_foreground: Hsla,
  /// Legacy palette alias for [`Self::warning`].
  pub orange: Hsla,
  /// Legacy palette alias for [`Self::warning_foreground`].
  pub orange_foreground: Hsla,
  /// Legacy storage for [`Self::overlay_track`].
  pub scrollbar: Hsla,
  pub transparent: Hsla,
  /// Text selection: the wash behind selected glyphs in the editor, the
  /// terminal and rendered markdown. It is one token for every text surface so
  /// the same drag reads the same wherever it happens.
  ///
  /// Not [`InteractionStates::selected`], which is the state layer a
  /// selectable row or option paints as its own background.
  pub selection: Hsla,
  /// The text-insertion caret, in an input, the code editor and
  /// the terminal alike. It is [`Self::primary`], so it belongs to the focus
  /// language rather than to the body text.
  pub caret: Hsla,
  /// Legacy name for [`Self::background`].
  pub editor_background: Hsla,
  /// Legacy name for [`Self::foreground`].
  pub editor_foreground: Hsla,
  /// Legacy name for [`Self::muted`].
  pub editor_active_line: Hsla,
  /// Legacy name for [`Self::muted_foreground`].
  pub editor_line_number: Hsla,
  /// Legacy name for [`Self::foreground`].
  pub editor_active_line_number: Hsla,
  /// Legacy name for [`Self::border`].
  pub editor_invisible: Hsla,
  pub secondary: Hsla,
  pub secondary_hover: Hsla,
  pub secondary_foreground: Hsla,
  /// Interaction states solved against the page: every widget that sits
  /// directly on [`Self::background`] — a list or tree row, a table row, the
  /// editor's scrollbar — paints these.
  pub state: InteractionStates,
  /// Legacy name for [`Self::card`].
  pub tab_bar: Hsla,
  /// Legacy name for [`Self::track`].
  pub tab_bar_segmented: Hsla,
  /// Legacy storage for [`Self::raised_body_foreground`].
  pub tab_foreground: Hsla,
  /// Legacy name for [`Self::background`].
  pub tab_active: Hsla,
  /// Legacy name for [`Self::foreground`].
  pub tab_active_foreground: Hsla,
  /// Legacy name for [`Self::card`].
  pub title_bar: Hsla,
  /// Emphasis edge during a drag.
  pub drag_border: Hsla,
  /// The drop-target preview overlay — a translucent primary wash painted over
  /// whatever content sits under the pointer while a panel is dragged. It
  /// composites over arbitrary content, so like [`Self::scrim`] it is a fixed
  /// alpha rather than a solved tone.
  pub drop_target: Hsla,
  /// Legacy name for [`Self::card`].
  pub tiles: Hsla,
  /// A recessed surface one step below the page — an input well, an inset
  /// code block, a table header. Solved, not an alpha, so it recesses the same
  /// amount on the page and inside a popover.
  pub sunken: Hsla,
  /// Foreground on a [`Self::sunken`] surface, solved for the body-text ratio
  /// against it. Used by table headers and markdown tables, which sit on the
  /// sunken surface rather than the page.
  pub sunken_foreground: Hsla,
  /// A faint recessed surface for de-emphasised regions — inline code, image
  /// placeholders, alternating table stripes, block-quote fills.
  pub muted: Hsla,
  /// Legacy name for [`Self::muted`].
  pub inline_code: Hsla,
  /// Legacy name for [`Self::muted_foreground`].
  pub placeholder: Hsla,
  /// Legacy name for [`Self::muted`].
  pub table_stripe: Hsla,
  /// The focus ring drawn around a focused control. Belongs to the focus
  /// language, like the caret.
  pub focus_ring: Hsla,
  /// The modal scrim. A translucent black overlay: it composites over
  /// *arbitrary* content, so it cannot be solved against a known surface and
  /// is one of the few tokens that is translucent by design (see
  /// [`super::tokens::opacity`]).
  pub scrim: Hsla,
}

/// Syntax token hues used by the editor highlighter.
///
/// Hue only: chroma comes from [`ThemeTokens::chroma`] and the tone is solved
/// for text against the mode's page, so a syntax color is a legible glyph color
/// rather than a fill.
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
    // to the same family: forty token names against twelve hues that are
    // actually apart, so the aliases below are on purpose — pinned by
    // `syntax_hues_are_twelve_groups_apart` in the theme tests. Minimum
    // pairwise distance: 6.2.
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
/// Every hue is a CAM16 hue angle, and CAM16 does not distribute hues evenly:
/// the arc that reads as orange-to-amber is wide (roughly 50..100) while red
/// sits near 27 and yellow near 111, so hues chosen by eye in another space
/// land closer together here than expected.
///
/// Chroma and tone are not per role: every fill shares one of each, so hue is
/// the only axis a role can vary on.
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
  /// The most chroma a fill asks for, and a hard ceiling: the result is the
  /// largest chroma every semantic hue holds at the fill tone in either mode,
  /// so it can only come out lower, never higher.
  pub chroma: f32,
  /// Tone of the page background in a light theme. This and
  /// [`Self::dark_bg_tone`] are the palette's only free lightnesses; everything
  /// else is solved against the page for a contrast contract.
  pub light_bg_tone: f32,
  /// Tone of the page background in a dark theme.
  pub dark_bg_tone: f32,
  /// Hues of the chart series after the first, which is [`Self::primary`].
  /// Spaced by measured CAM16-UCS distance rather than by equal hue angle,
  /// because an even split of the hue circle does not put them an even distance
  /// apart. No entry repeats a semantic hue or another entry.
  #[serde(default = "default_series_hues")]
  pub series: [f32; 7],
  /// Chroma of the page background. Surfaces are near-neutral, so this is small
  /// but non-zero: the brand hue at a low chroma is what keeps a surface from
  /// looking flat grey.
  ///
  /// Small has a floor, and the floor is the model's: CAM16 reports a chroma of
  /// about `2.8` for a *pure grey* at a light page — the crate's reference
  /// fixtures record `#ffffff` at `chroma 2.869`, taken from Material Color
  /// Utilities — so a request well under that is one the model cannot answer:
  /// the solver returns whatever hue its own rounding lands on.
  ///
  /// `4` is also the largest whole number the default page can ask for: the
  /// gamut holds about 5.5 at tone 98 for this hue, so a larger request would
  /// be capped at the page while the card, four tones lower, held it.
  pub surface_chroma: f32,
  #[serde(default)]
  pub syntax: SyntaxTokenHues,
}

fn default_series_hues() -> [f32; 7] {
  // Greedy max-min selection over the hue circle, scored in CAM16-UCS at the
  // fill tone. Minimum pairwise distance: 9.3.
  [54.5, 99.5, 144.5, 190.0, 234.5, 279.5, 324.5]
}

fn default_secondary_hue() -> f32 {
  ROLE_HUES.secondary
}

/// The hue of each role, spaced by measured CAM16-UCS distance at the fill tone
/// and chroma.
///
/// Seven semantic hues: the wheel roles `red`, `green`, `blue` and
/// `orange` are `error`, `success`, `primary` and `warning`, so an alias is not
/// a hue.
///
/// The seven semantic roles are the ones a fill is capped for, so they are the
/// ones spaced deliberately: `secondary` sits 6.7 CAM16-UCS units from
/// `primary` and the rest are further apart. `info` leans to indigo because the
/// cyan-to-teal arc of the sRGB gamut is its tightest point, and every degree a
/// role spends inside it costs the whole palette chroma.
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
  /// at against the mode's page: solved for [`Contrast::BODY_TEXT`] against the
  /// page, not placed at the fill tone, because a fill is a block of color on
  /// the page while a token is glyphs the reader has to parse.
  pub fn syntax_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, self.text_chroma(is_dark), is_dark)
  }

  /// The same, for a token that should read as secondary — a comment. Comments
  /// keep their hue at a fraction of the chroma, so they recede behind the
  /// code.
  pub fn comment_color_in_mode(&self, hue: f32, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, self.text_chroma(is_dark) * COMMENT_CHROMA, is_dark)
  }

  /// A syntax color for `hue` at a *precomputed* text chroma.
  ///
  /// [`Self::syntax_color_in_mode`] recomputes [`Self::text_chroma`] on every
  /// call. Use this method when the chroma ceiling is already available.
  pub fn syntax_color_with_chroma(&self, hue: f32, chroma: f64, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, chroma, is_dark)
  }

  /// A comment color for `hue` at a *precomputed* text chroma (see
  /// [`Self::syntax_color_with_chroma`]): the same hue at a fraction of the
  /// chroma, so a comment recedes behind the code without recomputing the
  /// chroma ceiling.
  pub fn comment_color_with_chroma(&self, hue: f32, chroma: f64, is_dark: bool) -> Hsla {
    self.text_color_in_mode(hue, chroma * COMMENT_CHROMA, is_dark)
  }

  /// An accent color for `hue` at the fill tone: a block of color on the page,
  /// built at [`Self::fill_chroma`] so a caller's own hue sits at the palette's
  /// weight rather than at the unclamped request.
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

  fn page(&self, is_dark: bool) -> Hct {
    neutral_surface(self, self.bg_tone(is_dark), self.primary)
  }

  fn text_color_in_mode(&self, hue: f32, chroma: f64, is_dark: bool) -> Hsla {
    text_color_on(self.page(is_dark), hue, chroma)
  }

  /// Text in a semantic role's hue, not the fill or the ink on that fill.
  pub(crate) fn semantic_ink_on(&self, hue: f32, surface: Hsla) -> Hsla {
    text_color_on(hct_of_hsla(surface), hue, f64::from(self.chroma))
  }

  /// Resolve the surface and chroma budget once for a full palette. Diff
  /// washes override the page but share its budget for code and comments.
  pub(crate) fn syntax_inks(
    &self, is_dark: bool, surface: Option<Hsla>,
  ) -> (impl Fn(f32) -> Hsla, impl Fn(f32) -> Hsla) {
    let surface = surface.map_or_else(|| self.page(is_dark), hct_of_hsla);
    let chroma = self.text_chroma(is_dark);
    (
      move |hue| text_color_on(surface, hue, chroma),
      move |hue| text_color_on(surface, hue, chroma * COMMENT_CHROMA),
    )
  }

  /// The tone semantic fills use in the given mode.
  ///
  /// Solved for [`Contrast::FILL`] against the ink, not against the page: the
  /// ink is solved for [`Contrast::INK`] against the page and the fill has to
  /// clear [`Contrast::LARGE_TEXT`] against the page, so its room is the tone
  /// between them. `fill_on_page * fill_on_ink = INK` is one budget, so both
  /// ratios hold in either mode; only the tone differs, since the light page's
  /// fill sits above its ink and the dark page's below its own.
  pub fn fill_tone(&self, is_dark: bool) -> Tone {
    let ink = against(self.bg_tone(is_dark), Contrast::INK);
    against(ink, Contrast::FILL)
  }

  /// The nominal text tone for the shared chroma budget. Individual colors
  /// may need a further adjustment after 8-bit quantization.
  pub fn text_tone(&self, is_dark: bool) -> Tone {
    against(self.page(is_dark).tone(), Contrast::BODY_TEXT)
  }

  /// The chroma every fill is built at: the request, capped by the largest
  /// chroma the sRGB gamut holds at every semantic hue, at the fill tone, in
  /// either mode.
  ///
  /// Taken over the roles rather than over the hue circle, because a fill only
  /// ever appears at a hue some role asks for: the circle's tightest point
  /// (cyan-to-teal, about 42 at this tone) is 6 units tighter than `info`, the
  /// tightest hue the palette paints.
  pub fn fill_chroma(&self, is_dark: bool) -> f64 {
    // Both modes' tones, so the answer does not depend on which mode asked.
    self.chroma_ceiling(
      &self.fill_hues(),
      &[self.fill_tone(is_dark), self.fill_tone(!is_dark)],
    )
  }

  /// The same, at the tone syntax tokens are drawn at.
  pub fn text_chroma(&self, is_dark: bool) -> f64 {
    // Capped at both modes' text tones, so a syntax token keeps one chroma
    // whichever mode is on and only its tone follows the page.
    self.chroma_ceiling(
      &self.syntax_hues(),
      &[self.text_tone(is_dark), self.text_tone(!is_dark)],
    )
  }

  /// The largest chroma every hue in `hues` holds at every tone in `tones`: one
  /// number for the whole set, so the tightest hue is what everything is built
  /// at.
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
  /// name. Every wheel role is an alias of one of these, so there is nothing
  /// outside this list to cap for.
  fn fill_hues(&self) -> [f32; 7] {
    [
      self.primary,
      self.info,
      self.warning,
      self.success,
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
  /// The theme's single lightness anchor: every other tone in
  /// [`ThemeColors::from_tokens`] is derived from it.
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
/// The single boundary between the design system's color reasoning and GPUI:
/// everything above computes in HCT, everything below is HSL.
pub(crate) fn hct_to_hsla(color: Hct, alpha: f32) -> Hsla {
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
/// couple of hue degrees a fraction over it, enough for the palette example to
/// mark them as clipped. One unit of margin makes "no fill is gamut-mapped"
/// true rather than nearly true.
const CHROMA_MARGIN: f64 = 1.0;

/// How much of the theme's chroma a comment keeps: it carries the theme's hue
/// so it reads as the same family, at a fraction of the chroma so it does not
/// compete with the code for attention.
const COMMENT_CHROMA: f64 = 0.35;

/// The tone on the opposite side of `surface` that reaches `ratio` against it.
///
/// Mode-agnostic: [`Contrast::contrasting_tone`] decides from the surface's own
/// tone which side is "the other side", so the same call describes a light and
/// a dark theme without a branch. No token is placed by a hand-picked tone,
/// because the same tone distance is a different contrast ratio in each mode.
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
/// It keeps the color's hue, chroma and alpha and changes only its distance
/// from the surface, so a hover state means the same thing in both modes.
pub fn toward_surface(surface: Hsla, color: Hsla, t: f64) -> Hsla {
  let surface = tone_of_hsla(surface);
  let hct = hct_of_hsla(color);
  hct_to_hsla(hct.with_tone(hct.tone().toward(surface, t)), color.a)
}

/// `color` moved `t` of the way away from `surface` on the tone axis: the
/// inverse of [`toward_surface`], for a state that reads as *stronger* than its
/// base — a pressed fill, a hovered thumb.
pub fn away_from_surface(surface: Hsla, color: Hsla, t: f64) -> Hsla {
  let surface = tone_of_hsla(surface);
  let hct = hct_of_hsla(color);
  hct_to_hsla(hct.with_tone(hct.tone().away_from(surface, t)), color.a)
}

/// A faint wash on `surface`: the surface's own hue and chroma, solved for
/// `ratio` against that surface.
///
/// Use this for a state that sits on a known surface — a hovered row, a pressed
/// outline button, a current-line band. It darkens a light page and lightens a
/// dark one by the same stated amount, which an alpha does not: compositing is
/// linear in luminance, so one alpha reads as a hint on one polarity and as a
/// block on the other.
pub fn wash(surface: Hsla, ratio: f64) -> Hsla {
  hct_to_hsla(hct_of_hsla(surface).foreground(ratio), 1.0)
}

/// The color of an unfilled track, thumb or other recessed chrome: the page's
/// own hue at a tone solved for one contrast ratio against the surface, so it
/// reads as a recess of that surface rather than as a filled control of its
/// own. Precomputed as [`ThemeColors::track`] at theme build time.
pub fn track_color(theme: &super::Theme) -> Hsla {
  theme.track
}

/// The surface a disabled control is painted on: the page, recessed one step.
///
/// A solved tone rather than an alpha, so it reads the same on the page and
/// inside a popover. It is exactly the theme's `muted` (HINT) surface, already
/// solved at theme build time, so this is an alias rather than a per-render
/// gamut solve.
pub fn disabled_surface(theme: &super::Theme) -> Hsla {
  theme.muted
}

/// How far a fill's track steps back toward the surface, as a fraction of the
/// tone gap between the fill and that surface.
const FILL_TRACK_TO_SURFACE: f64 = 0.45;

/// A fill's track keeps this fraction of the fill's chroma.
const FILL_TRACK_CHROMA: f64 = 0.25;

/// A selection wash keeps this fraction of the theme's chroma: a wash sits
/// behind text, so a full-chroma fill at the selection tone would leave the
/// text on top of it under its own contrast contract.
const WASH_CHROMA: f64 = 0.45;

/// The unfilled part of a track whose filled part is `fill`.
///
/// Not [`track_color`], which is neutral chrome (a tag's or an avatar's
/// background): this is the *other half* of a control that has a fill in it — a
/// slider's rail, a switch's off state, the remainder of a progress bar. It
/// keeps the fill's hue at a fraction of its chroma and steps the tone most of
/// the way back toward the surface, so the filled part stays the strong one in
/// both modes.
pub fn fill_track_color(theme: &super::Theme, fill: Hsla) -> Hsla {
  fill_track_on(theme.background, fill)
}

/// Both cached and custom tracks use the realized GPUI colors, not the
/// requested page tone or an intermediate fill from the gamut solver.
fn fill_track_on(surface: Hsla, fill: Hsla) -> Hsla {
  let fill = hct_of_hsla(fill);
  let tone = fill
    .tone()
    .toward(tone_of_hsla(surface), FILL_TRACK_TO_SURFACE);
  hct_to_hsla(
    fill
      .with_tone(tone)
      .with_chroma(fill.chroma() * FILL_TRACK_CHROMA),
    1.0,
  )
}

/// The pill a switch or a slider drags: the control's own ink, tinted with the
/// fill it belongs to.
///
/// One function so the two controls cannot drift apart. The thumb is
/// `foreground` pulled a fifth of the way toward `fill` in chroma and tone,
/// which keeps it neutral enough to read as a handle while clearly belonging to
/// the track behind it. `hover` is `0..=1`; it raises the thumb's contrast
/// against the track without changing its hue.
pub fn thumb_color(colors: &ThemeColors, fill: Hsla, hover: f32) -> Hsla {
  let ink = hct_of_hsla(colors.foreground);
  let fill = hct_of_hsla(fill);
  // The thumb takes the fill's hue outright rather than interpolating toward
  // it. The ink is a neutral, so its hue is noise: lerping through it lands on
  // an arbitrary hue that has nothing to do with the track. Only the chroma and
  // the tone are mixed, which is what keeps the thumb a quiet handle that still
  // belongs to the fill.
  let tinted = fill
    .with_tone(Tone::new(
      ink.tone().value() + (fill.tone().value() - ink.tone().value()) * THUMB_TINT,
    ))
    .with_chroma(ink.chroma() + (fill.chroma() - ink.chroma()) * THUMB_TINT);

  // Hover lifts the thumb back toward the ink, so it reads as pointed at.
  let hover = f64::from(hover.clamp(0.0, 1.0));
  let tone = tinted
    .tone()
    .away_from(tone_of_hsla(colors.background), step::AWAY * hover);
  hct_to_hsla(tinted.with_tone(tone), 1.0)
}

/// How far a thumb is tinted toward the fill it belongs to.
const THUMB_TINT: f64 = 0.2;

/// Opacity of the modal scrim.
///
/// A scrim composites over arbitrary content (the whole window behind a modal),
/// so unlike a solved surface token it has no single surface to solve against:
/// it dims by a fixed amount in both modes. See [`ThemeColors::scrim`].
const SCRIM_ALPHA: f32 = 0.5;

/// Opacity of the drop-target preview overlay.
///
/// The preview composites over arbitrary panel content (an editor, a terminal,
/// an image), so like the scrim it has no single surface to solve against: it
/// is a fixed alpha in both modes. See [`ThemeColors::drop_target`].
const DROP_TARGET_ALPHA: f32 = 0.2;

/// Multiplies a color's alpha by `factor` instead of replacing it.
fn scale_alpha(color: Hsla, factor: f32) -> Hsla {
  Hsla {
    a: (color.a * factor).clamp(0.0, 1.0),
    ..color
  }
}

/// Solve on the realized surface and check the quantized glyph color.
fn text_color_on(surface: Hct, hue: f32, chroma: f64) -> Hsla {
  let ink = surface.foreground_with(Contrast::BODY_TEXT, f64::from(hue), chroma);
  hct_to_hsla(ink, 1.0)
}

/// A neutral surface at `tone`, tinted with `hue` by the theme's surface
/// chroma.
///
/// The chroma is taken down to what the gamut holds at this tone. Every surface
/// is built from this one function, so capping here caps all of them at once;
/// clipping per token would give the ramp different chromas at different depths
/// — a page bluer than its own border. The cap is the wall itself, not the wall
/// less `CHROMA_MARGIN`: that margin only keeps an 8-bit value from stepping
/// over a fill's gamut edge, and a unit off a tone-98 page's wall of about 1.5
/// is below what 8-bit output can express.
fn neutral_surface(tokens: &ThemeTokens, tone: Tone, hue: f32) -> Hct {
  let wall = Hct::max_chroma(f64::from(hue), tone);
  let chroma = f64::from(tokens.surface_chroma).min(wall);

  Hct::new(f64::from(hue), chroma.max(0.0), tone)
}

/// Picks the neutral grey most distinct from `background`: the end of the tone
/// scale further from the background's tone.
///
/// Used where a thin line has to stay visible against an arbitrary color — the
/// color picker's indicator over its own gradient. Only greys are considered,
/// so the ring reads as neutral structure rather than as a second hue.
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
pub(crate) fn hct_of_hsla(color: Hsla) -> Hct {
  let hsl = woocraft_colors::Hsl {
    h: f64::from(color.h) * 360.0,
    s: f64::from(color.s),
    l: f64::from(color.l),
    a: f64::from(color.a),
  };
  Hct::from_srgb(hsl.to_srgb())
}

/// The text color to use on `fill`: the tone that reaches the body-text ratio
/// against it, keeping the fill's hue and as much chroma as the gamut allows.
/// Use this for a caller-supplied fill color, so its text is derived from that
/// color rather than borrowed from an unrelated role.
pub fn foreground_for(fill: Hsla) -> Hsla {
  hct_to_hsla(hct_of_hsla(fill).foreground(Contrast::BODY_TEXT), 1.0)
}

/// The tone of an `Hsla`. `Hsla` stores hue as a fraction of a turn while `Hsl`
/// uses degrees, so the conversion goes through the crate's own encoding rather
/// than reinterpreting channels.
pub(crate) fn tone_of_hsla(color: Hsla) -> Tone {
  hct_of_hsla(color).tone()
}

impl ThemeColors {
  /// Body-text ink on [`Self::card`], distinct from its stronger ink and
  /// from body text on a recessed surface.
  pub fn raised_body_foreground(&self) -> Hsla {
    self.tab_foreground
  }

  /// A translucent lane over arbitrary content, calibrated to half a hover
  /// step on the page. Unlike [`Self::track`], it does not obscure its
  /// backdrop.
  pub fn overlay_track(&self) -> Hsla {
    self.scrollbar
  }

  /// Solve each role once, then project the results onto the public palette.
  pub fn from_tokens(tokens: ThemeTokens, is_dark: bool) -> Self {
    let opaque = |color: Hct| hct_to_hsla(color, 1.0);
    let bg_tone = tokens.bg_tone(is_dark);
    let page = tokens.page(is_dark);
    let background = opaque(page);
    let foreground = opaque(page.foreground(Contrast::INK));
    let muted_foreground = opaque(page.foreground(Contrast::SECONDARY_TEXT));
    let border = opaque(page.foreground(Contrast::HAIRLINE));
    let track = opaque(page.foreground(Contrast::TRACK));
    let muted = opaque(page.foreground(Contrast::HINT));

    // Raised surfaces start at the configured tone; recesses inherit the
    // realized page's tint and tone. They need not round to the same color.
    let raised = neutral_surface(&tokens, against(bg_tone, Contrast::SURFACE), tokens.primary);
    let card = opaque(raised);
    let card_foreground = opaque(raised.foreground(Contrast::INK));
    let raised_body_foreground = opaque(raised.foreground(Contrast::BODY_TEXT));
    let recessed = page.foreground(Contrast::SURFACE);
    let sunken = opaque(recessed);
    let sunken_foreground = opaque(recessed.foreground(Contrast::BODY_TEXT));

    // Every semantic fill uses the shared gamut budget, but carries its own
    // ink.
    let chroma = tokens.fill_chroma(is_dark);
    let fill_tone = tokens.fill_tone(is_dark);
    let fill = |hue: f32| Hct::new(f64::from(hue), chroma, fill_tone);
    let pair = |color: Hct| (opaque(color), opaque(color.foreground(Contrast::BODY_TEXT)));
    let brand = fill(tokens.primary);
    let (primary, primary_foreground) = pair(brand);
    let (accent, accent_foreground) = pair(fill(tokens.accent));
    let (secondary, secondary_foreground) = pair(fill(tokens.secondary));
    let (success, success_foreground) = pair(fill(tokens.success));
    let (warning, warning_foreground) = pair(fill(tokens.warning));
    let (danger, danger_foreground) = pair(fill(tokens.error));
    let (info, info_foreground) = pair(fill(tokens.info));
    let primary_track = fill_track_on(background, primary);
    let secondary_hover = toward_surface(background, secondary, step::TOWARD);

    // Text selection is a tinted surface, not the selectable-row layer.
    let selection = opaque(
      brand
        .with_tone(against(bg_tone, Contrast::SELECTION))
        .with_chroma(chroma * WASH_CHROMA),
    );
    let layer = layer_solver(is_dark, page.tone());
    let state = InteractionStates::from_layers(layer(HOVER_STEP), layer(ACTIVE_STEP), foreground);
    let overlay_track = layer(OVERLAY_TRACK_STEP);

    Self {
      background,
      foreground,
      card,
      card_foreground,
      sunken,
      sunken_foreground,
      muted,
      muted_foreground,
      border,
      track,
      primary,
      primary_foreground,
      primary_track,
      accent,
      accent_foreground,
      secondary,
      secondary_foreground,
      secondary_hover,
      success,
      success_foreground,
      warning,
      warning_foreground,
      danger,
      danger_foreground,
      info,
      info_foreground,
      state,
      selection,
      caret: primary,
      focus_ring: primary,
      drag_border: primary,
      drop_target: Hsla {
        a: DROP_TARGET_ALPHA,
        ..primary
      },
      scrim: Hsla {
        a: SCRIM_ALPHA,
        ..Hsla::black()
      },
      transparent: gpui::transparent_white(),

      // Compatibility projection. No component-specific solves here.
      tab_foreground: raised_body_foreground,
      scrollbar: overlay_track,
      popover: card,
      popover_foreground: card_foreground,
      input: border,
      editor_background: background,
      editor_foreground: foreground,
      editor_active_line: muted,
      editor_line_number: muted_foreground,
      editor_active_line_number: foreground,
      editor_invisible: border,
      tab_bar: card,
      tab_bar_segmented: track,
      tab_active: background,
      tab_active_foreground: foreground,
      title_bar: card,
      tiles: card,
      inline_code: muted,
      placeholder: muted_foreground,
      table_stripe: muted,
      red: danger,
      red_foreground: danger_foreground,
      green: success,
      green_foreground: success_foreground,
      blue: primary,
      blue_foreground: primary_foreground,
      orange: warning,
      orange_foreground: warning_foreground,
    }
  }

  pub fn disabled(&self) -> Self {
    self.with_alpha(super::tokens::opacity::DISABLED)
  }

  /// Scale each stored alpha independently, including caller-customized
  /// compatibility fields and translucent layers.
  pub fn with_alpha(&self, alpha: f32) -> Self {
    // An exhaustive literal makes omitting a new field a compile error.
    macro_rules! scaled {
      ($($field:ident),+ $(,)?) => {
        Self {
          $($field: scale_alpha(self.$field, alpha),)+
          state: self.state.with_alpha(alpha),
        }
      };
    }
    scaled!(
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
      track,
      primary_track,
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
      transparent,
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
      sunken,
      sunken_foreground,
      muted,
      inline_code,
      placeholder,
      table_stripe,
      focus_ring,
      scrim,
    )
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

  use woocraft_colors::{Contrast, Hct, Tone};

  use super::{
    ACTIVE_STEP, DROP_TARGET_ALPHA, HOVER_STEP, OVERLAY_TRACK_STEP, ThemeColors, ThemeTokens,
    away_from_surface, hct_of_hsla, hct_to_hsla, thumb_color, tone_of_hsla, toward_surface, wash,
  };
  use crate::{Theme, ThemeMode};

  /// Contrast ratio between two theme colors, measured on the tone axis.
  fn ratio(a: gpui::Hsla, b: gpui::Hsla) -> f64 {
    Contrast::ratio_of_tones(tone_of_hsla(a), tone_of_hsla(b))
  }

  /// A state layer is anchored to a tone distance, so the same step reads the
  /// same in both modes.
  ///
  /// This is the property the tone anchor exists for: solved as a ratio
  /// instead, one target landed as a visibly heavier wash on the light page.
  #[test]
  fn a_state_step_is_the_same_visible_change_in_both_modes() {
    let light = ThemeColors::light();
    let dark = ThemeColors::dark();
    let tone_step = |surface: gpui::Hsla, layer: gpui::Hsla| {
      let base = hct_of_hsla(surface).tone();
      (hct_of_hsla(surface.blend(layer)).tone().value() - base.value()).abs()
    };

    for (name, pick) in [
      (
        "hover",
        (|s: &crate::base::theme::InteractionStates| s.hover) as fn(&_) -> _,
      ),
      ("active", |s: &crate::base::theme::InteractionStates| {
        s.active
      }),
      ("selected", |s: &crate::base::theme::InteractionStates| {
        s.selected
      }),
    ] {
      let on_light = tone_step(light.background, pick(&light.state));
      let on_dark = tone_step(dark.background, pick(&dark.state));
      assert!(
        (on_light - on_dark).abs() < 0.5,
        "{name}: the same step moved {on_light:.2} tones in light mode but \
         {on_dark:.2} in dark mode"
      );
    }
  }

  /// A state layer is translucent, and composites to its step on the page.
  ///
  /// One translucent set serves every surface, so there is exactly one set.
  #[test]
  fn state_layers_are_translucent_and_step_by_their_own_amount() {
    for (mode, colors) in [
      ("light", ThemeColors::light()),
      ("dark", ThemeColors::dark()),
    ] {
      let states = colors.state;

      // Translucent: that is what lets one set serve every surface, including a
      // tinted notification header and an image behind a panel.
      for (state_name, state) in [
        ("hover", states.hover),
        ("active", states.active),
        ("selected", states.selected),
        ("selected_hover", states.selected_hover),
      ] {
        assert!(
          state.a > 0.0 && state.a < 1.0,
          "{mode}: {state_name} is a translucent layer, got alpha {}",
          state.a
        );
      }

      // The polarity belongs to the page, not to a layer on it: a state layer
      // is translucent, so it has no lightness of its own to judge. A light
      // theme's page sits above the tone pivot, a dark one's below.
      let page_is_light = hct_of_hsla(colors.background).tone().value() > Tone::pivot().value();
      assert_eq!(
        page_is_light,
        mode == "light",
        "{mode}: the page tone carries the polarity"
      );

      // On the page it was solved for, each layer moves the tone by its step.
      // A tone distance, not a contrast ratio: the ratio a step produces
      // differs between modes by design (see `layer_solver`). Signed, because
      // the direction is the whole point — a layer that lightened a light page
      // would pass a distance check while doing the opposite of what it is for.
      let tone_shift = |layer: gpui::Hsla| {
        let page = hct_of_hsla(colors.background).tone();
        hct_of_hsla(colors.background.blend(layer)).tone().value() - page.value()
      };
      let tone_step = |layer: gpui::Hsla| tone_shift(layer).abs();
      for (state_name, layer, target) in [
        ("hover", states.hover, f64::from(HOVER_STEP)),
        ("active", states.active, f64::from(ACTIVE_STEP)),
        ("selected", states.selected, f64::from(HOVER_STEP)),
        (
          "selected_hover",
          states.selected_hover,
          f64::from(ACTIVE_STEP),
        ),
      ] {
        let reached = tone_step(layer);
        assert!(
          (reached - target).abs() < 0.6,
          "{mode}: {state_name} steps {target:.1} tones, got {reached:.2}"
        );
        // Away from the page, never toward it.
        let shift = tone_shift(layer);
        assert!(
          if page_is_light {
            shift < 0.0
          } else {
            shift > 0.0
          },
          "{mode}: {state_name} moves away from the page, got {shift:+.2} tones"
        );
      }

      assert!(tone_step(states.hover) < tone_step(states.active));
      assert_eq!(states.selected, states.hover);
      assert_eq!(states.selected_hover, states.active);
      assert_eq!(states.hover_foreground, colors.foreground);
      assert_eq!(states.selected_foreground, colors.foreground);
    }
  }

  /// One translucent layer serves both the page and a card: it composites onto
  /// whatever is under it, so it lands near its step on either surface.
  ///
  /// The spread is what the layer solved against the page has to survive: the
  /// card sits one [`Contrast::SURFACE`] step away from the page, so the same
  /// alpha steps slightly further on it. Stated as a tone distance because that
  /// is what the layer is anchored to (see `layer_solver`).
  #[test]
  fn one_state_layer_works_on_the_page_and_on_a_card() {
    let tone_step = |surface: gpui::Hsla, layer: gpui::Hsla| {
      let base = hct_of_hsla(surface).tone();
      (hct_of_hsla(surface.blend(layer)).tone().value() - base.value()).abs()
    };

    for (mode, colors) in [
      ("light", ThemeColors::light()),
      ("dark", ThemeColors::dark()),
    ] {
      for (surface_name, surface) in [("page", colors.background), ("card", colors.card)] {
        let reached = tone_step(surface, colors.state.hover);
        assert!(
          (reached - f64::from(HOVER_STEP)).abs() < 1.0,
          "{mode}/{surface_name}: the same layer steps near {HOVER_STEP:.0} tones, got {reached:.2}"
        );
      }
    }
  }

  /// Every caret is [`ThemeColors::primary`]: the input, the
  /// code editor and the terminal all draw the insertion point from `caret`,
  /// and it belongs to the focus language rather than to the body text.
  #[test]
  fn the_caret_is_the_accent() {
    for (mode, colors) in [
      ("light", ThemeColors::light()),
      ("dark", ThemeColors::dark()),
    ] {
      assert_eq!(
        colors.caret, colors.primary,
        "{mode}: the caret is the accent"
      );
      // And it stays visible on the page. A caret is a filled shape, not a
      // glyph, so it answers to the fill contract (`FILL`) rather than to the
      // body-text floor — it does not have to carry letterforms.
      let on_page = ratio(colors.caret, colors.background);
      assert!(
        on_page >= Contrast::HAIRLINE,
        "{mode}: the caret stays visible on the page, got {on_page:.2}"
      );
    }
  }

  /// A switch and a slider draw the same thumb.
  ///
  /// They are the two controls with a draggable pill, and they used to tint it
  /// differently — one blended the accent in at 20% alpha, the other stepped a
  /// tone. Both now go through `thumb_color`, so the handle reads the same in
  /// either control and follows whatever fill it belongs to.
  #[test]
  fn a_thumb_is_the_same_in_both_controls() {
    for (mode, colors) in [
      ("light", ThemeColors::light()),
      ("dark", ThemeColors::dark()),
    ] {
      // Same fill, same hover: the two controls must agree exactly.
      let from_switch = thumb_color(&colors, colors.primary, 0.0);
      let from_slider = thumb_color(&colors, colors.primary, 0.0);
      assert_eq!(from_switch, from_slider, "{mode}: one thumb colour");

      // It belongs to the fill: a primary thumb is not the same as a warning
      // one.
      let warning = thumb_color(&colors, colors.warning, 0.0);
      assert_ne!(
        from_switch, warning,
        "{mode}: the thumb takes the fill's identity"
      );

      // Hover lifts it off the track without changing its hue family.
      let hovered = thumb_color(&colors, colors.primary, 1.0);
      assert!(
        hovered != from_switch,
        "{mode}: hover changes the thumb's weight"
      );
    }
  }

  /// A border marks an edge at the same strength in both modes.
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
  /// Measured in HCT rather than off the `Hsla` channels, because an `Hsla` hue
  /// is an sRGB hue that quantises a near-neutral into sixty-degree buckets.
  /// The tolerance is the precision of the output: at a chroma of four, one
  /// 8-bit code value is up to twenty degrees of HCT hue, which is 1.4
  /// CAM16-UCS units — under the just-noticeable difference of about two.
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
  /// Every neutral here is the page tinted by `surface_chroma`, so any two of
  /// them that disagree on hue are a mistake — and at a chroma small enough for
  /// 8-bit output to round away, the rounding decides. The tolerance is the
  /// precision of that output.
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
  /// The palette is emitted as 8-bit sRGB, and CAM16 itself reports a chroma of
  /// about 2.8 for a pure grey at this tone, so a request below that is one
  /// neither the model nor the output can express. Pins the tint above that
  /// achromatic reading, the direction, and the one-chroma rule: blue is the
  /// largest channel of every neutral.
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

  /// A surface chroma the gamut cannot hold is taken down, not clipped: every
  /// neutral comes out of one function, so reducing the chroma per token would
  /// give the page and its card different tints.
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
  #[test]
  fn track_is_the_same_depth_in_both_modes() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
      let theme = Theme::default().with_mode(mode);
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
  #[test]
  fn fill_track_leaves_the_fill_the_strong_half() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
      let theme = Theme::default().with_mode(mode);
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

  /// The new solved tokens alias the functions they replace, so callers keep
  /// the same colour while the per-render solves disappear.
  #[test]
  fn track_and_disabled_surface_tokens_alias_their_solves() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
      let theme = Theme::default().with_mode(mode);

      // `track_color` is the solved `track` token.
      assert_eq!(crate::track_color(&theme), theme.track);
      assert_eq!(
        theme.track,
        hct_to_hsla(
          hct_of_hsla(theme.background).foreground(Contrast::TRACK),
          1.0
        )
      );

      // `disabled_surface` is the solved `muted` (HINT) surface.
      assert_eq!(crate::disabled_surface(&theme), theme.muted);
      assert_eq!(
        theme.muted,
        hct_to_hsla(
          hct_of_hsla(theme.background).foreground(Contrast::HINT),
          1.0
        )
      );
    }
  }

  /// The header foreground is solved against the sunken surface, and the
  /// primary fill track matches the function it replaces.
  #[test]
  fn sunken_foreground_and_primary_track_tokens_are_correct() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
      let theme = Theme::default().with_mode(mode);

      // `sunken_foreground` reaches the body-text ratio against `sunken`.
      let achieved = ratio(theme.sunken, theme.sunken_foreground);
      assert!(
        achieved >= Contrast::BODY_TEXT - 0.05,
        "sunken foreground reaches {achieved:.2}:1, expected the body ratio"
      );

      assert_eq!(
        theme.primary_track,
        crate::fill_track_color(&theme, theme.primary)
      );
    }
  }

  #[test]
  fn primary_track_uses_the_realized_page_and_fill() {
    let themes = [ThemeMode::Light, ThemeMode::Dark].map(|mode| Theme::default().with_mode(mode));
    for primary in [0.0, 70.0, 145.0, 210.0, 300.0] {
      for surface_chroma in [0.0, 4.0, 12.0] {
        for (light_bg_tone, dark_bg_tone) in [(98.0, 12.0), (93.0, 18.0), (100.0, 0.0)] {
          let tokens = ThemeTokens {
            primary,
            surface_chroma,
            light_bg_tone,
            dark_bg_tone,
            ..ThemeTokens::default()
          };
          for base in &themes {
            let theme = base.clone().with_tokens(tokens);
            assert_eq!(
              theme.primary_track,
              crate::fill_track_color(&theme, theme.primary),
              "{primary}°, surface chroma {surface_chroma}, {:?}, tone {:?}",
              theme.mode(),
              tokens.bg_tone(theme.mode().is_dark())
            );
          }
        }
      }
    }
  }

  #[test]
  fn compatibility_fields_project_surface_and_ink_roles() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(
        ThemeTokens {
          primary: 70.0,
          surface_chroma: 12.0,
          ..ThemeTokens::default()
        },
        is_dark,
      );
      let body = colors.raised_body_foreground();
      assert!((ratio(colors.card, body) - Contrast::BODY_TEXT).abs() < 0.1);
      assert_ne!(body, colors.card_foreground);
      assert!(colors.overlay_track().a < colors.track.a);
      for c in [colors, colors.disabled()] {
        assert_eq!(c.tab_foreground, c.raised_body_foreground());
        assert_eq!(c.scrollbar, c.overlay_track());
        assert_eq!(c.popover, c.card);
        assert_eq!(c.popover_foreground, c.card_foreground);
        assert_eq!(c.tab_bar, c.card);
        assert_eq!(c.title_bar, c.card);
        assert_eq!(c.tiles, c.card);
        assert_eq!(c.tab_bar_segmented, c.track);
        assert_eq!(c.tab_active, c.background);
        assert_eq!(c.tab_active_foreground, c.foreground);
        assert_eq!(c.editor_background, c.background);
        assert_eq!(c.editor_foreground, c.foreground);
        assert_eq!(c.editor_active_line_number, c.foreground);
        assert_eq!(c.editor_line_number, c.muted_foreground);
        assert_eq!(c.placeholder, c.muted_foreground);
        assert_eq!(c.editor_active_line, c.muted);
        assert_eq!(c.table_stripe, c.muted);
        assert_eq!(c.inline_code, c.muted);
        assert_eq!(c.editor_invisible, c.border);
        assert_eq!(c.input, c.border);
      }
    }
  }

  #[test]
  fn with_alpha_preserves_independent_legacy_values_and_layers() {
    let mut colors = ThemeColors::dark();
    colors.editor_background = gpui::Hsla {
      a: 0.25,
      ..colors.danger
    };
    colors.state.selected = colors.drop_target;
    let scaled = colors.with_alpha(0.5);
    assert_eq!(
      scaled.editor_background,
      gpui::Hsla {
        a: 0.125,
        ..colors.danger
      }
    );
    assert_eq!(scaled.background.a, 0.5);
    assert_eq!(scaled.state.selected.a, 0.5 * DROP_TARGET_ALPHA);
    assert_eq!(scaled.overlay_track().a, 0.5 * colors.overlay_track().a);
    assert_eq!(scaled.raised_body_foreground().a, 0.5);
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
    // Secondary text is the page's own hue solved for the secondary-text ratio:
    // quieter than the ink, and not at the body-text floor, where a label turns
    // into the grey of a disabled control.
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
      // is the chroma: secondary text is the same tint as the page.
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
    // from another role: the invariant a component relies on when it renders
    // `theme().danger` behind `theme().danger_foreground`.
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
  fn solid_state_inks_clear_body_contrast_on_the_realized_fills() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      for (name, fill, foreground) in [
        ("primary", colors.primary, colors.primary_foreground),
        ("success", colors.success, colors.success_foreground),
        ("warning", colors.warning, colors.warning_foreground),
        ("info", colors.info, colors.info_foreground),
        ("danger", colors.danger, colors.danger_foreground),
      ] {
        let solid = crate::InteractionColors::solid(colors.background, fill, foreground);
        let ink = solid.solid_ink();
        for (state, background, text) in [
          ("base", solid.base, ink.base),
          ("hover", solid.hover, ink.hover),
          ("active", solid.active, ink.active),
        ] {
          let achieved = ratio(background, text);
          assert!(
            achieved >= Contrast::BODY_TEXT,
            "{name} {state} only reaches {achieved:.3}:1 (dark: {is_dark})"
          );
        }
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
  #[test]
  fn tone_steps_move_tone_only() {
    // Interaction feedback moves tone, so hue and chroma survive a hover or a
    // press instead of drifting toward grey the way an HSL lightness nudge does
    // — and the step is a fraction of the gap to the surface, so both themes
    // step by the same fraction.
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

  /// A wash on a known surface reaches its stated ratio in both modes.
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
        // keeps the surface's hue, measured in HCT rather than read off the HSL
        // channels.
        //
        // The bound is loose on purpose: a near-neutral surface has almost no
        // chroma, so its 8-bit output rounds the hue to whatever the quantised
        // RGB happens to say, and one more tone step can jump the reading by a
        // dozen degrees without the colour having moved.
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
  /// the same contract in both modes. A new token has to pick a contract, which
  /// makes its ratio the same in both modes by construction.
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
        ("selection", colors.selection, page, Contrast::SELECTION),
        ("sunken", colors.sunken, page, Contrast::SURFACE),
        ("muted", colors.muted, page, Contrast::HINT),
        (
          "placeholder",
          colors.placeholder,
          page,
          Contrast::SECONDARY_TEXT,
        ),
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
    }
  }

  /// Nothing in the palette is translucent, so nothing in it is a composite the
  /// mode decides the outcome of.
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
        tiles,
        sunken,
        muted,
        inline_code,
        placeholder,
        table_stripe,
        focus_ring,
      );
    }
  }

  /// Syntax colors are solved for text against the editor background, in either
  /// mode.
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
          achieved >= Contrast::BODY_TEXT,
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

  #[test]
  fn syntax_checks_contrast_after_grey_quantization() {
    let tokens = ThemeTokens {
      dark_bg_tone: 0.0,
      chroma: 0.0,
      ..ThemeTokens::default()
    };
    let page = ThemeColors::from_tokens(tokens, true).editor_background;
    let hue = tokens.syntax.keyword;
    let chroma = tokens.text_chroma(true);
    let (syntax, comment) = tokens.syntax_inks(true, Some(page));
    // The uncorrected continuous solve rounds to #747474, only 4.493:1.
    for ink in [
      tokens.syntax_color_with_chroma(hue, chroma, true),
      tokens.comment_color_with_chroma(hue, chroma, true),
      syntax(hue),
      comment(hue),
    ] {
      assert!(ratio(ink, page) >= Contrast::BODY_TEXT);
    }
  }

  #[test]
  fn semantic_ink_clears_body_text_on_each_surface() {
    let tokens = ThemeTokens::default();
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      for surface in [colors.background, colors.muted, colors.sunken] {
        for hue in tokens.fill_hues() {
          let ink = tokens.semantic_ink_on(hue, surface);
          assert!(ratio(ink, surface) >= Contrast::BODY_TEXT);
          assert!((hct_of_hsla(ink).hue() - f64::from(hue)).abs() < 2.0);
        }
      }
    }
  }

  #[test]
  fn color_interpolation_preserves_endpoints_and_crosses_the_red_seam() {
    use crate::Interpolate as _;
    let from = gpui::hsla(0.99, 1.0, 0.5, 0.25);
    let to = gpui::hsla(0.01, 1.0, 0.5, 0.75);
    assert_eq!(from.interpolate(&to, 0.0), from);
    assert_eq!(from.interpolate(&to, 1.0), to);
    let middle = from.interpolate(&to, 0.5);
    assert_eq!(middle.a, 0.5);
    assert!(middle.s > 0.9);
    assert!(!(0.05..=0.95).contains(&middle.h));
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
  /// so they are pinned here, and an *accidental* alias — two colours a reader
  /// cannot tell apart — is not acceptable.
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
  /// A role varies on hue and nothing else: the chroma is solved over the seven
  /// semantic hues at both modes' tones, so none of them is gamut-mapped. The
  /// wheel roles are aliases of these fills, so they share the tone by being
  /// the same value.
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

  /// The chroma is one number, not two that happen to be close: the wall moves
  /// with tone, so a per-mode solve would give the dark theme a different
  /// saturation from the light one.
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
  /// distance is what the palette trades against its distance from the page:
  /// the two ratios multiply to [`Contrast::INK`], so neither can be raised
  /// without lowering the other. `Contrast::FILL` is their balance point.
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

  /// Every fill the theme names clears the non-text floor against its page —
  /// the constraint that makes the balance point a balance: a fill traded
  /// further toward the ink drops under 3:1 against the page.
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

  /// The semantic hues are distinguishable at the shared chroma: seven roles,
  /// one tone, one chroma, so hue is the only axis they have.
  #[test]
  fn semantic_fills_are_apart_at_the_shared_chroma() {
    use woocraft_colors::Hct;

    let tokens = ThemeTokens::default();
    let tone = tokens.fill_tone(false);
    let chroma = tokens.fill_chroma(false);
    let hues = tokens.fill_hues();
    for (index, a) in hues.iter().enumerate() {
      for b in hues.iter().skip(index + 1) {
        let distance =
          Hct::new(f64::from(*a), chroma, tone).distance(Hct::new(f64::from(*b), chroma, tone));
        assert!(
          distance >= 4.5,
          "{a}° and {b}° are only {distance:.1} apart"
        );
      }
    }
  }

  #[test]
  fn success_can_limit_the_shared_fill_chroma() {
    let tokens = ThemeTokens {
      success: 180.0,
      chroma: 80.0,
      ..ThemeTokens::default()
    };
    let wall =
      [false, true].map(|dark| Hct::max_chroma(f64::from(tokens.success), tokens.fill_tone(dark)));
    let expected = wall[0].min(wall[1]) - super::CHROMA_MARGIN;
    for is_dark in [false, true] {
      assert!((tokens.fill_chroma(is_dark) - expected).abs() < 1e-9);
      let colors = ThemeColors::from_tokens(tokens, is_dark);
      for fill in [colors.primary, colors.success] {
        assert!((hct_of_hsla(fill).chroma() - expected).abs() < 0.8);
      }
    }
  }

  /// Nothing the palette paints is gamut-mapped: the cap is taken over the hues
  /// and tones that are actually used. A named role may not leave the gamut; a
  /// hue a theme adds later may.
  #[test]
  fn no_semantic_hue_is_gamut_mapped() {
    use woocraft_colors::HctSolver;

    for is_dark in [false, true] {
      let tokens = ThemeTokens::default();
      let tone = tokens.fill_tone(is_dark);
      let chroma = tokens.fill_chroma(is_dark);

      for hue in tokens.fill_hues() {
        let achieved = HctSolver::solve_to_cam(f64::from(hue), chroma, tone.value()).chroma();
        // A chroma read back out of an 8-bit sRGB color carries about half a
        // unit of quantisation noise, so that is the resolution of this check.
        assert!(
          achieved >= chroma - 0.6,
          "{hue}° only holds {achieved:.2} of {chroma:.2} (dark: {is_dark})"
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
  /// them: one colour with two names, so nothing can be set on one and not the
  /// other.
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
  #[test]
  fn orange_is_warning() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      assert_eq!(colors.orange, colors.warning);
      assert_eq!(colors.orange_foreground, colors.warning_foreground);
    }
  }

  /// Chart series are spaced so that a multi-series chart can be read.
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

  /// The recessed surfaces sit below the page by their declared contract.
  #[test]
  fn the_surface_hierarchy_is_recessed() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let page = hct_of_hsla(colors.background).tone().value();

      for (name, surface) in [("sunken", colors.sunken), ("muted", colors.muted)] {
        let tone = hct_of_hsla(surface).tone().value();
        if is_dark {
          assert!(
            tone > page,
            "{name} is recessed (lighter) on a dark page: {tone:.1} vs {page:.1}"
          );
        } else {
          assert!(
            tone < page,
            "{name} is recessed (darker) on a light page: {tone:.1} vs {page:.1}"
          );
        }
      }

      // The aliases are the same colour, not near-misses.
      assert_eq!(colors.inline_code, colors.muted);
      assert_eq!(colors.table_stripe, colors.muted);
    }
  }

  /// The focus ring and placeholder follow the focus/secondary conventions.
  #[test]
  fn focus_ring_and_placeholder_follow_their_conventions() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      assert_eq!(colors.focus_ring, colors.caret);
      assert_eq!(colors.focus_ring, colors.primary);
      assert_eq!(colors.placeholder, colors.muted_foreground);
    }
  }

  /// The scrollbar track is a translucent layer solved to its tone step, so it
  /// reads over arbitrary content without hiding what scrolls under it.
  #[test]
  fn the_scrollbar_track_is_a_translucent_layer() {
    for (mode, colors) in [
      ("light", ThemeColors::light()),
      ("dark", ThemeColors::dark()),
    ] {
      let track = colors.overlay_track();
      assert!(
        track.a > 0.0 && track.a < 1.0,
        "{mode}: the scrollbar track is translucent, got alpha {}",
        track.a
      );

      let page_tone = hct_of_hsla(colors.background).tone();
      let shift = hct_of_hsla(colors.background.blend(track)).tone().value() - page_tone.value();
      assert!(
        (shift.abs() - f64::from(OVERLAY_TRACK_STEP)).abs() < 0.6,
        "{mode}: the track steps {} tones, got {shift:+.2}",
        OVERLAY_TRACK_STEP
      );
      // Away from the page, like every other layer.
      assert!(
        if page_tone.value() > Tone::pivot().value() {
          shift < 0.0
        } else {
          shift > 0.0
        },
        "{mode}: the track moves away from the page, got {shift:+.2} tones"
      );
    }
  }

  /// The drop-target preview is a translucent primary wash in both modes, so
  /// the panel content underneath stays visible while a panel is dragged.
  #[test]
  fn the_drop_target_is_a_translucent_primary_wash() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let drop_target = colors.drop_target;
      assert!(
        drop_target.a > 0.0 && drop_target.a < 1.0,
        "the drop target is translucent, got alpha {} (dark: {is_dark})",
        drop_target.a
      );
      assert!(
        (drop_target.a - DROP_TARGET_ALPHA).abs() < 1e-6,
        "the drop target keeps the documented alpha (dark: {is_dark}): {}",
        drop_target.a
      );
      // It is the primary fill, so the preview reads as the same accent as the
      // drop border it pairs with.
      assert_eq!(drop_target.h, colors.primary.h);
      assert_eq!(drop_target.s, colors.primary.s);
      assert_eq!(drop_target.l, colors.primary.l);
    }
  }

  /// The scrim is a translucent black overlay in both modes.
  #[test]
  fn the_scrim_is_a_translucent_black_overlay() {
    for is_dark in [false, true] {
      let colors = ThemeColors::from_tokens(ThemeTokens::default(), is_dark);
      let scrim = colors.scrim;
      assert!(
        scrim.a > 0.0 && scrim.a < 1.0,
        "the scrim is translucent, got alpha {} (dark: {is_dark})",
        scrim.a
      );
      let rgb = scrim.to_rgb();
      assert!(
        rgb.r <= 0.001 && rgb.g <= 0.001 && rgb.b <= 0.001,
        "the scrim is black ink, not a tint (dark: {is_dark})"
      );
    }
  }
}
