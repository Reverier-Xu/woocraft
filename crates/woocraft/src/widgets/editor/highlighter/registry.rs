use std::{
  collections::HashMap,
  ops::Deref,
  sync::{Arc, LazyLock, RwLock},
};

use gpui::{App, FontWeight, HighlightStyle, Hsla, SharedString};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_repr::{Deserialize_repr, Serialize_repr};

#[cfg(feature = "tree-sitter-languages")]
use crate::widgets::editor::highlighter::languages;
use crate::{
  ActiveTheme, SyntaxTokenHues, ThemeColors, ThemeMode, ThemeTokens,
  widgets::editor::highlighter::Language,
};

pub(super) const HIGHLIGHT_NAMES: [&str; 40] = [
  "attribute",
  "boolean",
  "comment",
  "comment.doc",
  "constant",
  "constructor",
  "embedded",
  "emphasis",
  "emphasis.strong",
  "enum",
  "function",
  "hint",
  "keyword",
  "label",
  "link_text",
  "link_uri",
  "number",
  "operator",
  "predictive",
  "preproc",
  "primary",
  "property",
  "punctuation",
  "punctuation.bracket",
  "punctuation.delimiter",
  "punctuation.list_marker",
  "punctuation.special",
  "string",
  "string.escape",
  "string.regex",
  "string.special",
  "string.special.symbol",
  "tag",
  "tag.doctype",
  "text.literal",
  "title",
  "type",
  "variable",
  "variable.special",
  "variant",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageConfig {
  pub name: SharedString,
  pub language: tree_sitter::Language,
  pub injection_languages: Vec<SharedString>,
  pub highlights: SharedString,
  pub injections: SharedString,
  pub locals: SharedString,
}

impl LanguageConfig {
  pub fn new(
    name: impl Into<SharedString>, language: tree_sitter::Language,
    injection_languages: Vec<SharedString>, highlights: &str, injections: &str, locals: &str,
  ) -> Self {
    Self {
      name: name.into(),
      language,
      injection_languages,
      highlights: SharedString::from(highlights.to_string()),
      injections: SharedString::from(injections.to_string()),
      locals: SharedString::from(locals.to_string()),
    }
  }
}

/// Theme for Tree-sitter Highlight
///
/// https://docs.rs/tree-sitter-highlight/0.25.4/tree_sitter_highlight/
#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, JsonSchema, Serialize, Deserialize)]
pub struct SyntaxColors {
  pub attribute: Option<ThemeStyle>,
  pub boolean: Option<ThemeStyle>,
  pub comment: Option<ThemeStyle>,
  pub comment_doc: Option<ThemeStyle>,
  pub constant: Option<ThemeStyle>,
  pub constructor: Option<ThemeStyle>,
  pub embedded: Option<ThemeStyle>,
  pub emphasis: Option<ThemeStyle>,
  #[serde(rename = "emphasis.strong")]
  pub emphasis_strong: Option<ThemeStyle>,
  #[serde(rename = "enum")]
  pub enum_: Option<ThemeStyle>,
  pub function: Option<ThemeStyle>,
  pub hint: Option<ThemeStyle>,
  pub keyword: Option<ThemeStyle>,
  pub label: Option<ThemeStyle>,
  #[serde(rename = "link_text")]
  pub link_text: Option<ThemeStyle>,
  #[serde(rename = "link_uri")]
  pub link_uri: Option<ThemeStyle>,
  pub number: Option<ThemeStyle>,
  pub operator: Option<ThemeStyle>,
  pub predictive: Option<ThemeStyle>,
  pub preproc: Option<ThemeStyle>,
  pub primary: Option<ThemeStyle>,
  pub property: Option<ThemeStyle>,
  pub punctuation: Option<ThemeStyle>,
  #[serde(rename = "punctuation.bracket")]
  pub punctuation_bracket: Option<ThemeStyle>,
  #[serde(rename = "punctuation.delimiter")]
  pub punctuation_delimiter: Option<ThemeStyle>,
  #[serde(rename = "punctuation.list_marker")]
  pub punctuation_list_marker: Option<ThemeStyle>,
  #[serde(rename = "punctuation.special")]
  pub punctuation_special: Option<ThemeStyle>,
  pub string: Option<ThemeStyle>,
  #[serde(rename = "string.escape")]
  pub string_escape: Option<ThemeStyle>,
  #[serde(rename = "string.regex")]
  pub string_regex: Option<ThemeStyle>,
  #[serde(rename = "string.special")]
  pub string_special: Option<ThemeStyle>,
  #[serde(rename = "string.special.symbol")]
  pub string_special_symbol: Option<ThemeStyle>,
  pub tag: Option<ThemeStyle>,
  #[serde(rename = "tag.doctype")]
  pub tag_doctype: Option<ThemeStyle>,
  #[serde(rename = "text.literal")]
  pub text_literal: Option<ThemeStyle>,
  pub title: Option<ThemeStyle>,
  #[serde(rename = "type")]
  pub type_: Option<ThemeStyle>,
  pub variable: Option<ThemeStyle>,
  #[serde(rename = "variable.special")]
  pub variable_special: Option<ThemeStyle>,
  pub variant: Option<ThemeStyle>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, JsonSchema, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FontStyle {
  Normal,
  Italic,
  Underline,
}

impl From<FontStyle> for gpui::FontStyle {
  fn from(style: FontStyle) -> Self {
    match style {
      FontStyle::Normal => gpui::FontStyle::Normal,
      FontStyle::Italic => gpui::FontStyle::Italic,
      FontStyle::Underline => gpui::FontStyle::Normal,
    }
  }
}

#[derive(Debug, Clone, Copy, Hash, Eq, PartialEq, Serialize_repr, Deserialize_repr, JsonSchema)]
#[repr(u16)]
pub enum FontWeightContent {
  Thin       = 100,
  ExtraLight = 200,
  Light      = 300,
  Normal     = 400,
  Medium     = 500,
  Semibold   = 600,
  Bold       = 700,
  ExtraBold  = 800,
  Black      = 900,
}

impl From<FontWeightContent> for FontWeight {
  fn from(value: FontWeightContent) -> Self {
    match value {
      FontWeightContent::Thin => FontWeight::THIN,
      FontWeightContent::ExtraLight => FontWeight::EXTRA_LIGHT,
      FontWeightContent::Light => FontWeight::LIGHT,
      FontWeightContent::Normal => FontWeight::NORMAL,
      FontWeightContent::Medium => FontWeight::MEDIUM,
      FontWeightContent::Semibold => FontWeight::SEMIBOLD,
      FontWeightContent::Bold => FontWeight::BOLD,
      FontWeightContent::ExtraBold => FontWeight::EXTRA_BOLD,
      FontWeightContent::Black => FontWeight::BLACK,
    }
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, JsonSchema, Serialize, Deserialize)]
pub struct ThemeStyle {
  color: Option<Hsla>,
  font_style: Option<FontStyle>,
  font_weight: Option<FontWeightContent>,
}

impl From<ThemeStyle> for HighlightStyle {
  fn from(style: ThemeStyle) -> Self {
    HighlightStyle {
      color: style.color,
      font_weight: style.font_weight.map(Into::into),
      font_style: style.font_style.map(Into::into),
      ..Default::default()
    }
  }
}

impl ThemeStyle {
  #[inline]
  fn with_color(color: Hsla) -> Self {
    Self {
      color: Some(color),
      font_style: None,
      font_weight: None,
    }
  }
}

impl SyntaxColors {
  /// Builds the token styles for one mode.
  ///
  /// The mode is a parameter and not a property of the tokens: a syntax color
  /// is text, so its tone is whichever tone this mode's page can carry glyphs
  /// at. Comments go through the quiet derivation instead — same hue, a
  /// fraction of the chroma — so a comment recedes instead of occupying a hue
  /// of its own.
  pub fn from_tokens(tokens: &ThemeTokens, is_dark: bool) -> Self {
    // The chroma ceiling is shared by all forty tokens and depends only on the
    // syntax hue set and the two mode tones; solve it once and reuse it, so
    // `from_tokens` does not run the gamut solver forty times.
    let text_chroma = tokens.text_chroma(is_dark);
    Self::from_token_colors(
      &tokens.syntax,
      |hue| tokens.syntax_color_with_chroma(hue, text_chroma, is_dark),
      |hue| tokens.comment_color_with_chroma(hue, text_chroma, is_dark),
    )
  }

  /// Builds the token styles for one mode on a decorated surface (a diff line
  /// wash), keeping each token's hue and dimming comments, but solving every
  /// glyph's tone for [`woocraft_colors::Contrast::BODY_TEXT`] against
  /// `surface` rather than against the page.
  pub fn from_tokens_on_surface(tokens: &ThemeTokens, is_dark: bool, surface: Hsla) -> Self {
    let text_chroma = tokens.text_chroma(is_dark);
    Self::from_token_colors(
      &tokens.syntax,
      |hue| tokens.syntax_color_on_surface(hue, text_chroma, surface),
      |hue| tokens.comment_color_on_surface(hue, text_chroma, surface),
    )
  }

  fn from_token_colors(
    hues: &SyntaxTokenHues, syntax: impl Fn(f32) -> Hsla, comment: impl Fn(f32) -> Hsla,
  ) -> Self {
    Self {
      attribute: Some(ThemeStyle::with_color(syntax(hues.attribute))),
      boolean: Some(ThemeStyle::with_color(syntax(hues.boolean))),
      comment: Some(ThemeStyle::with_color(comment(hues.comment))),
      comment_doc: Some(ThemeStyle::with_color(comment(hues.comment_doc))),
      constant: Some(ThemeStyle::with_color(syntax(hues.constant))),
      constructor: Some(ThemeStyle::with_color(syntax(hues.constructor))),
      embedded: Some(ThemeStyle::with_color(syntax(hues.embedded))),
      emphasis: Some(ThemeStyle::with_color(syntax(hues.emphasis))),
      emphasis_strong: Some(ThemeStyle::with_color(syntax(hues.emphasis_strong))),
      enum_: Some(ThemeStyle::with_color(syntax(hues.enum_))),
      function: Some(ThemeStyle::with_color(syntax(hues.function))),
      hint: Some(ThemeStyle::with_color(syntax(hues.hint))),
      keyword: Some(ThemeStyle::with_color(syntax(hues.keyword))),
      label: Some(ThemeStyle::with_color(syntax(hues.label))),
      link_text: Some(ThemeStyle::with_color(syntax(hues.link_text))),
      link_uri: Some(ThemeStyle::with_color(syntax(hues.link_uri))),
      number: Some(ThemeStyle::with_color(syntax(hues.number))),
      operator: Some(ThemeStyle::with_color(syntax(hues.operator))),
      predictive: Some(ThemeStyle::with_color(syntax(hues.predictive))),
      preproc: Some(ThemeStyle::with_color(syntax(hues.preproc))),
      primary: Some(ThemeStyle::with_color(syntax(hues.primary))),
      property: Some(ThemeStyle::with_color(syntax(hues.property))),
      punctuation: Some(ThemeStyle::with_color(syntax(hues.punctuation))),
      punctuation_bracket: Some(ThemeStyle::with_color(syntax(hues.punctuation_bracket))),
      punctuation_delimiter: Some(ThemeStyle::with_color(syntax(hues.punctuation_delimiter))),
      punctuation_list_marker: Some(ThemeStyle::with_color(syntax(hues.punctuation_list_marker))),
      punctuation_special: Some(ThemeStyle::with_color(syntax(hues.punctuation_special))),
      string: Some(ThemeStyle::with_color(syntax(hues.string))),
      string_escape: Some(ThemeStyle::with_color(syntax(hues.string_escape))),
      string_regex: Some(ThemeStyle::with_color(syntax(hues.string_regex))),
      string_special: Some(ThemeStyle::with_color(syntax(hues.string_special))),
      string_special_symbol: Some(ThemeStyle::with_color(syntax(hues.string_special_symbol))),
      tag: Some(ThemeStyle::with_color(syntax(hues.tag))),
      tag_doctype: Some(ThemeStyle::with_color(syntax(hues.tag_doctype))),
      text_literal: Some(ThemeStyle::with_color(syntax(hues.text_literal))),
      title: Some(ThemeStyle::with_color(syntax(hues.title))),
      type_: Some(ThemeStyle::with_color(syntax(hues.type_))),
      variable: Some(ThemeStyle::with_color(syntax(hues.variable))),
      variable_special: Some(ThemeStyle::with_color(syntax(hues.variable_special))),
      variant: Some(ThemeStyle::with_color(syntax(hues.variant))),
    }
  }

  pub fn style(&self, name: &str) -> Option<HighlightStyle> {
    if name.is_empty() {
      return None;
    }

    let style = match name {
      "attribute" => self.attribute,
      "boolean" => self.boolean,
      "comment" => self.comment,
      "comment.doc" => self.comment_doc,
      "constant" => self.constant,
      "constructor" => self.constructor,
      "embedded" => self.embedded,
      "emphasis" => self.emphasis,
      "emphasis.strong" => self.emphasis_strong,
      "enum" => self.enum_,
      "function" => self.function,
      "hint" => self.hint,
      "keyword" => self.keyword,
      "label" => self.label,
      "link_text" => self.link_text,
      "link_uri" => self.link_uri,
      "number" => self.number,
      "operator" => self.operator,
      "predictive" => self.predictive,
      "preproc" => self.preproc,
      "primary" => self.primary,
      "property" => self.property,
      "punctuation" => self.punctuation,
      "punctuation.bracket" => self.punctuation_bracket,
      "punctuation.delimiter" => self.punctuation_delimiter,
      "punctuation.list_marker" => self.punctuation_list_marker,
      "punctuation.special" => self.punctuation_special,
      "string" => self.string,
      "string.escape" => self.string_escape,
      "string.regex" => self.string_regex,
      "string.special" => self.string_special,
      "string.special.symbol" => self.string_special_symbol,
      "tag" => self.tag,
      "tag.doctype" => self.tag_doctype,
      "text.literal" => self.text_literal,
      "title" => self.title,
      "type" => self.type_,
      "variable" => self.variable,
      "variable.special" => self.variable_special,
      "variant" => self.variant,
      _ => None,
    }
    .map(|s| s.into());

    if style.is_some() {
      style
    } else {
      // Fallback `keyword.modifier` to `keyword`
      if name.contains(".") {
        if let Some(prefix) = name.split(".").next() {
          return self.style(prefix);
        }

        None
      } else {
        None
      }
    }
  }

  #[inline]
  pub fn style_for_index(&self, index: usize) -> Option<HighlightStyle> {
    HIGHLIGHT_NAMES.get(index).and_then(|name| self.style(name))
  }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, JsonSchema, Serialize, Deserialize)]
pub struct StatusColors {
  #[serde(rename = "error")]
  error: Option<Hsla>,
  #[serde(rename = "error.background")]
  error_background: Option<Hsla>,
  #[serde(rename = "error.border")]
  error_border: Option<Hsla>,
  #[serde(rename = "warning")]
  warning: Option<Hsla>,
  #[serde(rename = "warning.background")]
  warning_background: Option<Hsla>,
  #[serde(rename = "warning.border")]
  warning_border: Option<Hsla>,
  #[serde(rename = "info")]
  info: Option<Hsla>,
  #[serde(rename = "info.background")]
  info_background: Option<Hsla>,
  #[serde(rename = "info.border")]
  info_border: Option<Hsla>,
  #[serde(rename = "success")]
  success: Option<Hsla>,
  #[serde(rename = "success.background")]
  success_background: Option<Hsla>,
  #[serde(rename = "success.border")]
  success_border: Option<Hsla>,
  #[serde(rename = "hint")]
  hint: Option<Hsla>,
  #[serde(rename = "hint.background")]
  hint_background: Option<Hsla>,
  #[serde(rename = "hint.border")]
  hint_border: Option<Hsla>,
}

impl StatusColors {
  /// Builds the diagnostic status colours from the active theme's derived
  /// [`ThemeColors`], so a theme-built [`HighlightTheme`] does not fall back to
  /// the page palette at call time. A JSON palette may still override any of
  /// these through the `HighlightThemeStyle` status block, but the theme-driven
  /// default is canonical and stays consistent with the theme that built it.
  fn from_theme_colors(colors: &ThemeColors) -> Self {
    // The default background is the page blended with the status fill at 20%,
    // matching the long-standing `StatusColors::*_background` fallbacks.
    let background = |fill: Hsla| colors.background.blend(fill.opacity(0.2));
    Self {
      error: Some(colors.danger),
      error_background: Some(background(colors.danger)),
      error_border: Some(colors.danger),
      warning: Some(colors.warning),
      warning_background: Some(background(colors.warning)),
      warning_border: Some(colors.warning),
      info: Some(colors.info),
      info_background: Some(background(colors.info)),
      info_border: Some(colors.info),
      success: Some(colors.success),
      success_background: Some(background(colors.success)),
      success_border: Some(colors.success),
      hint: Some(colors.muted_foreground),
      hint_background: Some(background(colors.muted_foreground)),
      hint_border: Some(colors.muted_foreground),
    }
  }

  #[inline]
  pub fn error(&self, cx: &App) -> Hsla {
    self.error.unwrap_or(cx.theme().danger)
  }

  #[inline]
  pub fn error_background(&self, cx: &App) -> Hsla {
    let bg = cx.theme().background;
    self
      .error_background
      .unwrap_or(bg.blend(self.error(cx).opacity(0.2)))
  }

  #[inline]
  pub fn error_border(&self, cx: &App) -> Hsla {
    self.error_border.unwrap_or(self.error(cx))
  }

  #[inline]
  pub fn warning(&self, cx: &App) -> Hsla {
    self.warning.unwrap_or(cx.theme().warning)
  }

  #[inline]
  pub fn warning_background(&self, cx: &App) -> Hsla {
    let bg = cx.theme().background;
    self
      .warning_background
      .unwrap_or(bg.blend(self.warning(cx).opacity(0.2)))
  }

  #[inline]
  pub fn warning_border(&self, cx: &App) -> Hsla {
    self.warning_border.unwrap_or(self.warning(cx))
  }

  #[inline]
  pub fn info(&self, cx: &App) -> Hsla {
    self.info.unwrap_or(cx.theme().info)
  }

  #[inline]
  pub fn info_background(&self, cx: &App) -> Hsla {
    let bg = cx.theme().background;
    self
      .info_background
      .unwrap_or(bg.blend(self.info(cx).opacity(0.2)))
  }

  #[inline]
  pub fn info_border(&self, cx: &App) -> Hsla {
    self.info_border.unwrap_or(self.info(cx))
  }

  #[inline]
  pub fn success(&self, cx: &App) -> Hsla {
    self.success.unwrap_or(cx.theme().success)
  }

  #[inline]
  pub fn success_background(&self, cx: &App) -> Hsla {
    let bg = cx.theme().background;
    self
      .success_background
      .unwrap_or(bg.blend(self.success(cx).opacity(0.2)))
  }

  #[inline]
  pub fn success_border(&self, cx: &App) -> Hsla {
    self.success_border.unwrap_or(self.success(cx))
  }

  #[inline]
  pub fn hint(&self, cx: &App) -> Hsla {
    self.hint.unwrap_or(cx.theme().muted_foreground)
  }

  #[inline]
  pub fn hint_background(&self, cx: &App) -> Hsla {
    let bg = cx.theme().background;
    self
      .hint_background
      .unwrap_or(bg.blend(self.hint(cx).opacity(0.2)))
  }

  #[inline]
  pub fn hint_border(&self, cx: &App) -> Hsla {
    self.hint_border.unwrap_or(self.hint(cx))
  }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Hash, JsonSchema, Serialize, Deserialize)]
pub struct HighlightThemeStyle {
  #[serde(rename = "editor.background")]
  pub editor_background: Option<Hsla>,
  #[serde(rename = "editor.foreground")]
  pub editor_foreground: Option<Hsla>,
  #[serde(rename = "editor.active_line.background")]
  pub editor_active_line: Option<Hsla>,
  #[serde(rename = "editor.line_number")]
  pub editor_line_number: Option<Hsla>,
  #[serde(rename = "editor.active_line_number")]
  pub editor_active_line_number: Option<Hsla>,
  #[serde(rename = "editor.invisible")]
  pub editor_invisible: Option<Hsla>,
  #[serde(flatten)]
  pub status: StatusColors,
  #[serde(rename = "syntax")]
  pub syntax: SyntaxColors,
}

/// Theme for Tree-sitter Highlight from JSON theme file.
///
/// This json is compatible with the Zed theme format.
///
/// https://zed.dev/docs/extensions/languages#syntax-highlighting
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightTheme {
  pub name: String,
  #[serde(default)]
  pub appearance: ThemeMode,
  pub style: HighlightThemeStyle,
}

impl Deref for HighlightTheme {
  type Target = SyntaxColors;

  fn deref(&self) -> &Self::Target {
    &self.style.syntax
  }
}

impl HighlightTheme {
  pub(crate) fn from_tokens_with_mode(tokens: ThemeTokens, appearance: ThemeMode) -> Self {
    let colors = ThemeColors::from_tokens(tokens, appearance.is_dark());
    Self {
      name: if appearance.is_dark() {
        "Woocraft Dark".to_string()
      } else {
        "Woocraft Light".to_string()
      },
      appearance,
      style: HighlightThemeStyle {
        editor_background: Some(colors.editor_background),
        editor_foreground: Some(colors.editor_foreground),
        editor_active_line: Some(colors.editor_active_line),
        editor_line_number: Some(colors.editor_line_number),
        editor_active_line_number: Some(colors.editor_active_line_number),
        editor_invisible: Some(colors.editor_invisible),
        status: StatusColors::from_theme_colors(&colors),
        syntax: SyntaxColors::from_tokens(&tokens, appearance.is_dark()),
      },
    }
  }

  /// The theme-derived highlight theme for `theme`, cached per theme revision.
  ///
  /// Building a highlight theme runs the gamut solver once per syntax token, so
  /// the active theme's result is memoized keyed on [`Theme::revision`]; every
  /// render-path caller (Markdown, the editor viewport, hover definitions)
  /// shares the same `Arc` instead of rebuilding it.
  pub fn from_theme(theme: &crate::Theme) -> Arc<Self> {
    let revision = theme.revision();
    {
      let cached = THEME_HIGHLIGHT_CACHE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
      if let Some((cached_revision, theme)) = cached.as_ref()
        && *cached_revision == revision
      {
        return theme.clone();
      }
    }

    let built = Arc::new(Self::from_tokens_with_mode(*theme.tokens(), theme.mode()));
    *THEME_HIGHLIGHT_CACHE
      .write()
      .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((revision, built.clone()));
    built
  }

  /// The theme-derived highlight theme for a decorated surface (a diff line
  /// wash), cached per theme revision and surface.
  ///
  /// Syntax colors are text: on a line that is no longer the page, their tone
  /// has to be solved against that line's surface to keep the body-text
  /// contract. The surface comes from a theme token, so there are only a
  /// handful of distinct surfaces per theme.
  pub(crate) fn from_theme_on_surface(theme: &crate::Theme, surface: Hsla) -> Arc<Self> {
    let revision = theme.revision();
    let key = surface_cache_key(surface);
    {
      let cached = SURFACE_HIGHLIGHT_CACHE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
      if cached.revision == revision
        && let Some(theme) = cached.entries.get(&key)
      {
        return theme.clone();
      }
    }

    let tokens = *theme.tokens();
    let appearance = theme.mode();
    let colors = ThemeColors::from_tokens(tokens, appearance.is_dark());
    let built = Arc::new(Self {
      name: if appearance.is_dark() {
        "Woocraft Dark Diff".to_string()
      } else {
        "Woocraft Light Diff".to_string()
      },
      appearance,
      style: HighlightThemeStyle {
        editor_background: Some(surface),
        editor_foreground: Some(colors.editor_foreground),
        editor_active_line: Some(colors.editor_active_line),
        editor_line_number: Some(colors.editor_line_number),
        editor_active_line_number: Some(colors.editor_active_line_number),
        editor_invisible: Some(colors.editor_invisible),
        status: StatusColors::from_theme_colors(&colors),
        syntax: SyntaxColors::from_tokens_on_surface(&tokens, appearance.is_dark(), surface),
      },
    });

    let mut cached = SURFACE_HIGHLIGHT_CACHE
      .write()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if cached.revision != revision {
      cached.revision = revision;
      cached.entries.clear();
    }
    cached.entries.insert(key, built.clone());
    built
  }

  pub fn default_dark() -> Arc<Self> {
    Arc::new(Self::from_tokens_with_mode(
      ThemeTokens::default(),
      ThemeMode::Dark,
    ))
  }

  pub fn default_light() -> Arc<Self> {
    Arc::new(Self::from_tokens_with_mode(
      ThemeTokens::default(),
      ThemeMode::Light,
    ))
  }
}

/// Global cache of the theme-derived [`HighlightTheme`], keyed by the active
/// [`Theme::revision`](crate::Theme::revision).
type ThemeHighlightCache = RwLock<Option<(u64, Arc<HighlightTheme>)>>;

static THEME_HIGHLIGHT_CACHE: LazyLock<ThemeHighlightCache> = LazyLock::new(|| RwLock::new(None));

/// Surface-keyed highlight themes for decorated editor lines.
struct SurfaceHighlightCache {
  revision: u64,
  entries: HashMap<u32, Arc<HighlightTheme>>,
}

static SURFACE_HIGHLIGHT_CACHE: LazyLock<RwLock<SurfaceHighlightCache>> = LazyLock::new(|| {
  RwLock::new(SurfaceHighlightCache {
    revision: u64::MAX,
    entries: HashMap::new(),
  })
});

/// Quantizes an opaque theme surface to an 8-bit-per-channel key. Diff
/// surfaces are theme tokens (a small closed set), and the quantization only
/// distinguishes them from each other, never reconstructs a color.
fn surface_cache_key(surface: Hsla) -> u32 {
  let channel = |value: f32| ((value.clamp(0.0, 1.0) * 255.0).round() as u32) & 0xFF;
  (channel(surface.h) << 16) | (channel(surface.s) << 8) | channel(surface.l)
}

/// Registry for code highlighter languages.
pub struct LanguageRegistry {
  languages: RwLock<HashMap<SharedString, LanguageConfig>>,
}

impl LanguageRegistry {
  /// Returns the singleton instance of the `LanguageRegistry` with default
  /// languages and themes.
  pub fn singleton() -> &'static LazyLock<LanguageRegistry> {
    static INSTANCE: LazyLock<LanguageRegistry> = LazyLock::new(|| LanguageRegistry {
      languages: RwLock::new({
        #[cfg(feature = "tree-sitter-languages")]
        {
          languages::Language::all()
            .map(|language| {
              (
                SharedString::from(language.name().to_string()),
                language.config(),
              )
            })
            .collect()
        }
        #[cfg(not(feature = "tree-sitter-languages"))]
        {
          HashMap::new()
        }
      }),
    });
    &INSTANCE
  }

  /// Registers a new language configuration to the registry.
  pub fn register(&self, lang: &str, config: &LanguageConfig) {
    self
      .languages
      .write()
      // A poisoned lock here means a prior write panicked mid-insert; the map
      // is still usable, so recover the guard and keep the registry coherent.
      .unwrap_or_else(|poisoned| poisoned.into_inner())
      .insert(lang.to_string().into(), config.clone());
  }

  /// Returns a list of all registered language names.
  pub fn languages(&self) -> Vec<SharedString> {
    self
      .languages
      .read()
      // Same rationale as `register`: the inner map is valid after a poison.
      .unwrap_or_else(|poisoned| poisoned.into_inner())
      .keys()
      .cloned()
      .collect()
  }

  /// Returns the language configuration for the given language name.
  pub fn language(&self, name: &str) -> Option<LanguageConfig> {
    // Try to get by name first, there may have a custom language registered
    // Then try to get built-in language to support short language names, e.g.
    // "js" for "javascript"
    let languages = self
      .languages
      .read()
      // Same rationale as `register`: the inner map is valid after a poison.
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    languages
      .get(name)
      .or_else(|| languages.get(Language::from_name(name).name()))
      .cloned()
  }
}
