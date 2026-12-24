//! Colors, inline styling and inline code boxes.
//!
//! [`MarkdownPalette`] resolves the active [`Theme`](crate::Theme) into the
//! handful of colors the renderer needs, so block rendering never reads theme
//! fields directly. [`InlineRender`] turns a run of parsed inlines into one
//! text string plus the highlight runs and clickable ranges over it, which is
//! what keeps a paragraph a single shaped line (and therefore keeps line
//! breaking correct) while still supporting bold, links and inline code.

/// Renders inline content into a text element. Links become interactive text
/// so clicks map back to their URL.
/// Inline code span geometry, painted behind a single text element.
///
/// The paragraph stays **one** `StyledText` so gpui's own line breaker
/// (`icu_segmenter` / UAX #14) handles word wrapping: splitting a paragraph
/// into several flex items makes breaks only possible between items, which is
/// what put commas at the start of lines. A code span therefore cannot be a
/// real box, so its background, border and radius are painted from the text
/// layout's per-index positions instead.
pub(super) struct CodeBoxes {
  pub(super) layout: gpui::TextLayout,
  pub(super) ranges: Vec<Range<usize>>,
  pub(super) fill: Hsla,
  pub(super) border: Hsla,
  pub(super) radius: Rems,
  pub(super) line_height: Pixels,
}

impl CodeBoxes {
  pub(super) fn paint(&self, window: &mut Window) {
    let rem_size = window.rem_size();
    let pad_x = inline_code_pad_x(rem_size);
    let radius = self.radius.to_pixels(rem_size);
    // `position_for_index` yields absolute window coordinates already, so no
    // element origin is added here (adding it again is what offset the boxes
    // by the element's own position).
    let (ascent, descent) = (self.ascent(), self.descent());
    let glyph_height = ascent + descent;

    // A span that wraps is painted as one box per line segment, so a code span
    // broken across lines keeps its background instead of losing it entirely.
    let lines = self.layout.line_layouts();
    let mut line_tops = Vec::with_capacity(lines.len());
    let mut y = self.layout.bounds().origin.y;
    for _ in &lines {
      line_tops.push(y);
      y += self.line_height;
    }

    for range in &self.ranges {
      let Some(start) = self.layout.position_for_index(range.start) else {
        continue;
      };
      let Some(end) = self.layout.position_for_index(range.end) else {
        continue;
      };

      let height = glyph_height;
      let top_of = |glyph_top: Pixels| glyph_top + (self.line_height - height) * 0.5;

      if start.y == end.y {
        self.paint_box(
          window,
          start.x - pad_x,
          end.x + pad_x,
          top_of(start.y),
          height,
          radius,
        );
        continue;
      }

      // Wrapped: one box per visual line, clamped to that line's horizontal
      // extent. The first line runs from the span start to the line's right
      // edge, middle lines are full width, and the last line runs from the left
      // edge to the span end.
      let origin_x = self.layout.bounds().origin.x;
      let line_index_of = |glyph_top: Pixels| {
        line_tops
          .iter()
          .position(|top| (*top - glyph_top).abs() < self.line_height * 0.5)
      };
      let (Some(first), Some(last)) = (line_index_of(start.y), line_index_of(end.y)) else {
        continue;
      };

      for index in first..=last {
        let line_top = line_tops[index];
        let line_right = lines[index]
          .wrap_width
          .map(|width| origin_x + width)
          .unwrap_or(end.x);

        let left = if index == first { start.x } else { origin_x };
        let right = if index == last { end.x } else { line_right };

        if right > left {
          self.paint_box(
            window,
            left - pad_x,
            right + pad_x,
            top_of(line_top),
            height,
            radius,
          );
        }
      }
    }
  }

  /// Paints one code box spanning `left..right` at `top`.
  fn paint_box(
    &self, window: &mut Window, left: Pixels, right: Pixels, top: Pixels, height: Pixels,
    radius: Pixels,
  ) {
    let bounds = Bounds::new(point(left, top), size(right - left, height));
    window.paint_quad(fill(bounds, self.fill).corner_radii(radius));
    window.paint_quad(outline(bounds, self.border, BorderStyle::Solid).corner_radii(radius));
  }

  fn ascent(&self) -> Pixels {
    self
      .layout
      .line_layouts()
      .first()
      .map(|line| line.unwrapped_layout.ascent)
      .unwrap_or(self.line_height)
  }

  fn descent(&self) -> Pixels {
    self
      .layout
      .line_layouts()
      .first()
      .map(|line| line.unwrapped_layout.descent)
      .unwrap_or_default()
  }
}

use std::{
  ops::Range,
  sync::{Arc, LazyLock, RwLock},
};

use gpui::{
  BorderStyle, Bounds, FontWeight, HighlightStyle, Hsla, Pixels, Rems, SharedString,
  StrikethroughStyle, UnderlineStyle, Window, fill, outline, point, px, size,
};

use super::{
  DOCUMENT_SIZE,
  element::inline_code_pad_x,
  parser::{MarkdownBlockQuoteKind, MarkdownInline},
  processor::MarkdownCustomInline,
};
use crate::{HighlightTheme, Theme, ThemeSpacing, default_font, step, toward_surface};

pub(super) struct MarkdownPalette {
  pub(super) foreground: Hsla,
  pub(super) muted_foreground: Hsla,
  pub(super) link: Hsla,
  pub(super) border: Hsla,
  pub(super) inline_code_background: Hsla,
  /// Neutral fill for placeholders (images, missing assets).
  pub(super) placeholder_background: Hsla,
  pub(super) code_block_background: Hsla,
  pub(super) quote_background: Hsla,
  /// Header fill, from the `sunken` surface so markdown tables
  /// match the data table component.
  pub(super) table_header_background: Hsla,
  pub(super) info: Hsla,
  pub(super) success: Hsla,
  pub(super) warning: Hsla,
  pub(super) danger: Hsla,
  pub(super) syntax: Arc<HighlightTheme>,
  pub(super) mono_family: SharedString,
  /// Container radius for code blocks, quotes, tables and image surfaces.
  pub(super) radius: Rems,
  /// Component radius for inline code boxes, which are inline components
  /// rather than container surfaces.
  pub(super) inline_code_radius: Rems,
  /// Border color of inputs and code surfaces, matching [`crate::Editor`].
  pub(super) input_border: Hsla,
  /// Row stripe of alternating table rows, matching
  /// [`crate::Theme::table_stripe`].
  pub(super) table_stripe: Hsla,
  /// Header text color, solved against the header surface.
  pub(super) table_head_foreground: Hsla,
  /// Selection highlight, from the theme's own selection color.
  pub(super) selection: Hsla,
  /// Color of list markers: the theme primary at 80% opacity, so bullets and
  /// numbers read as structure without competing with body text.
  pub(super) list_marker: Hsla,
  /// Marker color of the item under the pointer, at full opacity.
  pub(super) list_marker_hovered: Hsla,
  /// Layout spacing scale, from the theme, so block spacing follows the same
  /// grid as the rest of the design system.
  pub(super) spacing: ThemeSpacing,
  /// Line height used by [`crate::Editor`] for code.
  pub(super) code_line_height: Rems,
}

impl MarkdownPalette {
  /// The active theme's palette, memoized per [`Theme::revision`].
  ///
  /// Building a palette runs two gamut solves (the list-marker tone and the
  /// table-header foreground) plus a highlight-theme build, so the result is
  /// cached as an `Arc` keyed on the revision and shared by every markdown
  /// render/measure until the theme changes.
  pub(super) fn new(theme: &Theme) -> Arc<Self> {
    let revision = theme.revision();
    {
      let cached = MARKDOWN_PALETTE_CACHE
        .read()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
      if let Some((cached_revision, palette)) = cached.as_ref()
        && *cached_revision == revision
      {
        return palette.clone();
      }
    }

    let built = Arc::new(Self::build(theme));
    *MARKDOWN_PALETTE_CACHE
      .write()
      .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some((revision, built.clone()));
    built
  }

  fn build(theme: &Theme) -> Self {
    Self {
      foreground: theme.foreground,
      muted_foreground: theme.muted_foreground,
      link: theme.primary,
      border: theme.border,
      // The recessed surfaces come from the theme's solved tokens, not ad-hoc
      // washes: inline code and quotes are `muted`, placeholders reuse the
      // `muted` surface, and the code block keeps the editor's own surface.
      inline_code_background: theme.inline_code,
      placeholder_background: theme.muted,
      code_block_background: theme.editor_background,
      quote_background: theme.muted,
      table_header_background: theme.sunken,
      info: theme.info,
      success: theme.success,
      warning: theme.warning,
      danger: theme.danger,
      syntax: HighlightTheme::from_theme(theme),
      mono_family: default_font().family,
      radius: theme.radius_container,
      inline_code_radius: theme.radius,
      input_border: theme.input,
      table_stripe: theme.table_stripe,
      table_head_foreground: theme.sunken_foreground,
      selection: theme.selection,
      // Markers read as structure, so they sit the same fraction of the way
      // back toward the page as any other faded state.
      list_marker: toward_surface(theme.background, theme.primary, step::TOWARD),
      list_marker_hovered: theme.primary,
      spacing: theme.spacing,
      code_line_height: DOCUMENT_SIZE.text_line_height(),
    }
  }

  pub(super) fn quote_accent(&self, kind: Option<MarkdownBlockQuoteKind>) -> Hsla {
    match kind {
      Some(MarkdownBlockQuoteKind::Note) => self.info,
      Some(MarkdownBlockQuoteKind::Tip) => self.success,
      Some(MarkdownBlockQuoteKind::Important) => self.link,
      Some(MarkdownBlockQuoteKind::Warning) => self.warning,
      Some(MarkdownBlockQuoteKind::Caution) => self.danger,
      None => self.border,
    }
  }
}

/// Global cache of the theme-derived [`MarkdownPalette`], keyed by the active
/// [`Theme::revision`](crate::Theme::revision).
type MarkdownPaletteCache = RwLock<Option<(u64, Arc<MarkdownPalette>)>>;

static MARKDOWN_PALETTE_CACHE: LazyLock<MarkdownPaletteCache> = LazyLock::new(|| RwLock::new(None));

/// Inline styles accumulated while flattening a markdown inline tree into a
/// single text line with styled runs.
#[derive(Clone, Copy, Default)]
struct InlineStyle {
  strong: bool,
  emphasis: bool,
  strikethrough: bool,
  link: bool,
  code: bool,
}

impl InlineStyle {
  fn highlight(self, palette: &MarkdownPalette) -> Option<HighlightStyle> {
    if !(self.strong || self.emphasis || self.strikethrough || self.link || self.code) {
      return None;
    }

    let mut style = HighlightStyle::default();

    if self.code {
      style.color = Some(palette.foreground);
    }

    if self.strong {
      style.font_weight = Some(FontWeight::BOLD);
    }

    if self.emphasis {
      style.font_style = Some(gpui::FontStyle::Italic);
    }

    if self.strikethrough {
      style.strikethrough = Some(StrikethroughStyle {
        thickness: px(1.),
        color: Some(palette.muted_foreground),
      });
    }

    if self.link {
      style.color = Some(palette.link);
      style.underline = Some(UnderlineStyle {
        thickness: px(1.),
        color: Some(palette.link),
        wavy: false,
      });
    }

    // An inline code span's box (fill, border, radius, padding) is painted by
    // `render_inlines`: a highlight background covers exactly the glyph
    // advance at full line height, so it cannot have padding, a border or
    // rounded corners. Only the text color is applied here.

    Some(style)
  }
}

/// Flat inline text with its style runs, link ranges and inline code ranges.
#[derive(Default)]
pub(super) struct InlineText {
  pub(super) text: String,
  pub(super) highlights: Vec<(Range<usize>, HighlightStyle)>,
  /// Byte ranges of inline code spans, painted with a rounded background by
  /// the renderer.
  pub(super) code_ranges: Vec<Range<usize>>,
  pub(super) links: Vec<(Range<usize>, SharedString)>,
}

/// One segment of an inline sequence: either a flattened text run or a native
/// custom inline node that splits the surrounding text.
pub(super) enum InlineSegment {
  Text(InlineText),
  Custom(MarkdownCustomInline),
}

/// Flat inline content prepared for rendering.
///
/// Without custom nodes this is one [`InlineSegment::Text`], which keeps the
/// whole paragraph in a single `StyledText` so word wrapping is owned by gpui.
/// A custom inline node splits the sequence into text/custom segments.
pub(super) struct InlineRender {
  pub(super) segments: Vec<InlineSegment>,
  /// Whole plain text of the inlines, with custom nodes represented by their
  /// payload; used for alt text and table measurement.
  pub(super) text: String,
}

impl InlineText {
  fn push_inlines(
    &mut self, inlines: &[MarkdownInline], style: InlineStyle, palette: &MarkdownPalette,
    segments: &mut Vec<InlineSegment>,
  ) {
    for inline in inlines {
      match inline {
        MarkdownInline::Text(text) => self.push_text(text, style, palette),
        MarkdownInline::Code(code) => {
          let start = self.text.len();
          self.push_text(
            code,
            InlineStyle {
              code: true,
              ..style
            },
            palette,
          );
          let end = self.text.len();
          if start < end {
            self.code_ranges.push(start..end);
          }
        }
        MarkdownInline::Emphasis(inlines) => self.push_inlines(
          inlines,
          InlineStyle {
            emphasis: true,
            ..style
          },
          palette,
          segments,
        ),
        MarkdownInline::Strong(inlines) => self.push_inlines(
          inlines,
          InlineStyle {
            strong: true,
            ..style
          },
          palette,
          segments,
        ),
        MarkdownInline::Strikethrough(inlines) => self.push_inlines(
          inlines,
          InlineStyle {
            strikethrough: true,
            ..style
          },
          palette,
          segments,
        ),
        MarkdownInline::Link { url, inlines, .. } => {
          let start = self.text.len();
          if inlines.is_empty() {
            self.push_text(
              url,
              InlineStyle {
                link: true,
                ..style
              },
              palette,
            );
          } else {
            self.push_inlines(
              inlines,
              InlineStyle {
                link: true,
                ..style
              },
              palette,
              segments,
            );
          }
          let end = self.text.len();
          if start < end {
            self.links.push((start..end, url.clone()));
          }
        }
        MarkdownInline::Image { url, alt, .. } => {
          let start = self.text.len();
          if alt.is_empty() {
            self.push_text(
              url,
              InlineStyle {
                link: true,
                ..style
              },
              palette,
            );
          } else {
            self.push_inlines(
              alt,
              InlineStyle {
                link: true,
                ..style
              },
              palette,
              segments,
            );
          }
          let end = self.text.len();
          if start < end {
            self.links.push((start..end, url.clone()));
          }
        }
        // A soft break is rendered as a space, so wrapped prose flows as one
        // line instead of preserving the source line width.
        MarkdownInline::SoftBreak => self.push_text(" ", style, palette),
        MarkdownInline::HardBreak => self.text.push('\n'),
        MarkdownInline::FootnoteReference(label) => {
          let text = format!("[^{label}]");
          let start = self.text.len();
          self.text.push_str(&text);
          let end = self.text.len();
          self.highlights.push((
            start..end,
            HighlightStyle {
              color: Some(palette.link),
              font_weight: Some(FontWeight::SEMIBOLD),
              ..Default::default()
            },
          ));
        }
        // Raw inline HTML is not rendered.
        MarkdownInline::Html(_) => {}
        MarkdownInline::Custom(custom) => {
          if !self.text.is_empty() {
            segments.push(InlineSegment::Text(std::mem::take(self)));
          }
          segments.push(InlineSegment::Custom(custom.clone()));
        }
      }
    }
  }

  fn push_text(&mut self, text: &str, style: InlineStyle, palette: &MarkdownPalette) {
    if text.is_empty() {
      return;
    }

    let start = self.text.len();
    self.text.push_str(text);
    let end = self.text.len();

    if let Some(highlight) = style.highlight(palette) {
      self.highlights.push((start..end, highlight));
    }
  }
}

impl InlineRender {
  pub(super) fn build(inlines: &[MarkdownInline], palette: &MarkdownPalette) -> Self {
    let mut segments = Vec::new();
    let mut current = InlineText::default();
    current.push_inlines(inlines, InlineStyle::default(), palette, &mut segments);
    if !current.text.is_empty() {
      segments.push(InlineSegment::Text(current));
    }

    for segment in &mut segments {
      if let InlineSegment::Text(run) = segment {
        run.highlights = merge_highlights(std::mem::take(&mut run.highlights));
      }
    }

    let mut text = String::new();
    for segment in &segments {
      match segment {
        InlineSegment::Text(run) => text.push_str(&run.text),
        InlineSegment::Custom(custom) => text.push_str(&custom.payload),
      }
    }

    Self { segments, text }
  }
}

/// Merges adjacent highlights that share the same style, keeping the run list
/// small for long paragraphs with uniform styling.
fn merge_highlights(
  highlights: Vec<(Range<usize>, HighlightStyle)>,
) -> Vec<(Range<usize>, HighlightStyle)> {
  let mut merged: Vec<(Range<usize>, HighlightStyle)> = Vec::with_capacity(highlights.len());

  for (range, style) in highlights {
    if range.is_empty() {
      continue;
    }

    match merged.last_mut() {
      Some((previous, previous_style))
        if previous.end == range.start && *previous_style == style =>
      {
        previous.end = range.end;
      }
      _ => merged.push((range, style)),
    }
  }

  merged
}
