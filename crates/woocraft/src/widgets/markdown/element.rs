//! Markdown rendering component.
//!
//! [`Markdown`] renders CommonMark and GitHub flavored markdown as native gpui
//! elements: headings, paragraphs with styled inline runs, bulleted and
//! numbered lists (including nested lists and task list markers), tables,
//! block quotes, horizontal rules, footnotes and code blocks. Code blocks are
//! syntax highlighted through the same tree-sitter highlighter the editor
//! uses, and can copy their content from a header button.
//!
//! Everything is drawn with the active [`Theme`](crate::Theme): text colors,
//! link colors, code backgrounds, borders, list markers and syntax colors all
//! follow the light/dark switch. Links are clickable: the default behavior
//! opens the URL through `cx.open_url`, and [`Markdown::on_link_click`]
//! replaces it when an application needs its own routing.
//!
//! # Features
//! - **Rich inline text**: strong, emphasis, strikethrough, inline code, links
//!   and soft/hard line breaks
//! - **Block structure**: headings `H1`–`H6`, paragraphs, nested lists, task
//!   lists (markers reuse the design system's `Checkbox`), tables with measured
//!   columns, block quotes (including `> [!NOTE]` kinds), rules and footnotes
//! - **Highlighted code blocks**: fenced code is highlighted per language with
//!   the editor's tree-sitter highlighter and can be copied to the clipboard
//! - **Clickable links**: open URLs or dispatch through a custom handler
//! - **Text selection**: drag to select, double click for a word, triple click
//!   for a line, with copy / select-all in the context menu
//! - **Theme aware**: all colors, fonts and radii derive from the active theme
//! - **Cacheable parse**: [`ParsedMarkdown`] can be parsed once and reused
//!   across frames with [`Markdown::from_shared`]
//! - **Extensible syntax**: [`MarkdownProcessor`] hooks rewrite the source
//!   before parsing and the block tree afterwards, and can emit
//!   [`MarkdownBlock::Custom`] / [`MarkdownInline::Custom`] nodes
//! - **Native gpui components in the body**: [`Markdown::custom_block`] and
//!   [`Markdown::custom_inline`] render custom nodes with any gpui element;
//!   [`Markdown::prepend_block`] / [`Markdown::append_block`] inject blocks
//!   without re-parsing the cached document
//!
//! # Limitations
//! - Remote images are not fetched. Inline images render as links; a paragraph
//!   that only contains an image renders a placeholder, and an application can
//!   install [`Markdown::image_handler`] to draw real images. Images whose URL
//!   the application's asset source can serve are drawn for real.
//! - Source-position mapping is not implemented; selection works on rendered
//!   text, not on the original source offsets.
//! - Inline HTML is dropped (except `<br>`); block-level HTML renders as plain
//!   text.
//!
//! # Example
//! ```no_run
//! use woocraft::{Markdown, ParsedMarkdown};
//!
//! let parsed = ParsedMarkdown::parse("# Hello\n\nSome **bold** text.");
//! let _ = Markdown::from_parsed(parsed.clone()).on_link_click(|url, _window, cx| {
//!   cx.open_url(url);
//! });
//! ```

use std::{
  collections::{HashMap, VecDeque},
  hash::{Hash, Hasher},
  ops::Range,
  rc::Rc,
  sync::{Arc, LazyLock, Mutex},
};

use gpui::{
  AnyElement, App, ClipboardItem, DispatchPhase, Div, ElementId, HighlightStyle,
  InteractiveElement as _, InteractiveText, IntoElement, MouseButton, MouseDownEvent,
  MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Rems, RenderOnce, SharedString,
  StyleRefinement, Styled, StyledText, TextLayout, Window, div, prelude::FluentBuilder as _, px,
  relative, rems,
};
use ropey::Rope;

use super::{
  DOCUMENT_SIZE,
  cursor::{MarkdownCursor, TextEndCursor},
  palette::{CodeBoxes, InlineRender, InlineSegment, InlineText, MarkdownPalette},
  parser::{
    MarkdownBlock, MarkdownCodeBlock, MarkdownHeadingLevel, MarkdownInline, MarkdownList,
    ParsedMarkdown,
  },
  processor::{MarkdownCustomBlock, MarkdownCustomInline, MarkdownExtensions, MarkdownProcessor},
  selection::{
    MarkdownSelection, TextLayers, next_run_start, selectable_text, with_selection_highlight,
  },
  table::render_table,
};
use crate::{
  ActiveTheme, Button, ButtonVariants as _, Checkbox, Disableable as _, Divider, HighlightTheme,
  Icon, IconLabel, IconName, MenuExt as _, PopupMenu, PopupMenuItem, Scroll, Sizable as _, Size,
  StyleSized as _, StyledExt as _, SyntaxHighlighter, Tooltip, h_flex, t, v_flex,
};

/// Callback type used by [`Markdown::on_link_click`].
type LinkClickHandler = Rc<dyn Fn(&str, &mut Window, &mut App) + 'static>;

/// Callback type used by [`Markdown::on_selection_change`].
pub(super) type SelectionChangeHandler = Rc<dyn Fn(Option<String>)>;

/// Extends the markdown context menu with application-specific items.
///
/// Called when the menu opens, after the built-in items, so an application can
/// append its own actions without replacing copy/select-all. `selected_text`
/// is the current selection, if any.
pub type MarkdownContextMenuBuilder =
  Rc<dyn Fn(PopupMenu, Option<String>, &mut Window, &mut App) -> PopupMenu + 'static>;

/// Builds a real element for a markdown image, replacing the default
/// placeholder.
///
/// The handler receives the image URL and the plain-text alt text, and can
/// return any element: an `img` element backed by an application asset
/// source, a cached bitmap, a skeleton while loading, and so on.
///
/// ```no_run
/// use gpui::{IntoElement as _, ParentElement as _, div};
/// use woocraft::Markdown;
///
/// let source = "![alt](https://example.com/image.png)";
/// let _ = Markdown::new(source).image_handler(|_url, alt, _window, _cx| {
///   div().child(alt.to_string()).into_any_element()
/// });
/// ```
pub type MarkdownImageHandler =
  Rc<dyn Fn(&str, &str, &mut Window, &mut App) -> AnyElement + 'static>;

#[derive(Clone)]
pub(super) struct RenderContext<'a> {
  pub(super) palette: &'a MarkdownPalette,
  pub(super) on_link_click: Option<&'a LinkClickHandler>,
  pub(super) image_handler: Option<&'a MarkdownImageHandler>,
  pub(super) custom_blocks:
    &'a HashMap<SharedString, super::processor::MarkdownCustomBlockRenderer>,
  pub(super) custom_inlines:
    &'a HashMap<SharedString, super::processor::MarkdownCustomInlineRenderer>,
  pub(super) copy_code_button: bool,
  /// Whether blocks emit their own trailing margin. Disabled inside a block
  /// quote, where the quote's padding and `gap` provide the spacing instead.
  pub(super) block_spacing: bool,
  /// Namespace for element ids, unique per parsed document.
  pub(super) id_prefix: SharedString,
  /// Shared text selection for this document, if selection is enabled.
  pub(super) selection: Option<MarkdownSelection>,
  /// Optional trailing caret drawn at the end of the last text run.
  pub(super) cursor: Option<MarkdownCursor>,
}

impl RenderContext<'_> {
  /// Trailing margin of a block: one `xs` spacing step at the top level,
  /// nothing inside a quote (whose padding and `gap` own the spacing).
  pub(super) fn block_margin(&self) -> Rems {
    if self.block_spacing {
      self.palette.spacing.xs
    } else {
      rems(0.)
    }
  }
}

/// Builds the overlay that paints the trailing cursor at the end of `layout`.
fn trailing_cursor_overlay(
  layout: &TextLayout, index: usize, ctx: &RenderContext<'_>,
) -> Option<AnyElement> {
  let cursor = ctx.cursor.as_ref()?;
  Some(TextEndCursor::new(layout.clone(), index, cursor.color).into_any_element())
}

/// A standalone cursor block for a document (or trailing block) with no text
/// run to attach the overlay to.
fn standalone_cursor(ctx: &RenderContext<'_>, window: &Window) -> AnyElement {
  let Some(cursor) = ctx.cursor.as_ref() else {
    return div().into_any_element();
  };
  let height = crate::Size::Medium.caret_height(body_line_height(window));
  div()
    .flex_shrink_0()
    .w(crate::CARET_THICKNESS)
    .h(height)
    .bg(cursor.color)
    .into_any_element()
}

fn empty_inline_root(ctx: &RenderContext<'_>, ids: &mut usize) -> gpui::Stateful<Div> {
  let empty_id = *ids;
  *ids += 1;
  div()
    .id(ElementId::NamedInteger(
      ctx.id_prefix.clone(),
      empty_id as u64,
    ))
    .w_full()
}

fn render_custom_inline(
  custom: &MarkdownCustomInline, ctx: &RenderContext<'_>, window: &mut Window, cx: &mut App,
) -> AnyElement {
  if let Some(renderer) = ctx.custom_inlines.get(&custom.kind) {
    return div()
      .flex_shrink_0()
      .child(renderer(custom, window, cx))
      .into_any_element();
  }

  let fallback = if custom.payload.is_empty() {
    format!("{{{}}}", custom.kind)
  } else {
    custom.payload.to_string()
  };
  div()
    .flex_shrink_0()
    .text_color(ctx.palette.muted_foreground)
    .child(fallback)
    .into_any_element()
}

pub(super) fn render_inlines(
  inlines: &[MarkdownInline], ctx: &RenderContext<'_>, ids: &mut usize, window: &mut Window,
  cx: &mut App, trailing: bool,
) -> gpui::Stateful<Div> {
  let built = InlineRender::build(inlines, ctx.palette);

  if built.segments.is_empty() {
    return empty_inline_root(ctx, ids);
  }

  let has_custom = built
    .segments
    .iter()
    .any(|segment| matches!(segment, InlineSegment::Custom(_)));
  if !has_custom {
    let InlineSegment::Text(run) = &built.segments[0] else {
      unreachable!("a segment list without custom nodes is one text run")
    };
    return render_inline_text(run, ctx, ids, window, trailing, true);
  }

  let last_index = built.segments.len().saturating_sub(1);
  let mut children = Vec::with_capacity(built.segments.len() + 1);
  for (index, segment) in built.segments.iter().enumerate() {
    match segment {
      InlineSegment::Text(run) => {
        let is_trailing = trailing && index == last_index;
        children
          .push(render_inline_text(run, ctx, ids, window, is_trailing, false).into_any_element());
      }
      InlineSegment::Custom(custom) => {
        children.push(render_custom_inline(custom, ctx, window, cx));
      }
    }
  }
  if trailing && matches!(built.segments.last(), Some(InlineSegment::Custom(_))) {
    children.push(standalone_cursor(ctx, window));
  }

  let root_id = *ids;
  *ids += 1;
  h_flex()
    .id(ElementId::NamedInteger(
      ctx.id_prefix.clone(),
      root_id as u64,
    ))
    .w_full()
    .flex_wrap()
    .items_center()
    .children(children)
}

/// Wraps a `StyledText` in a selectable, pointer-aware container.
///
/// Shared by inline prose and code blocks: both register their text with the
/// document selection and map pointer positions back to offsets, so a drag can
/// start in a paragraph and end inside a code block.
///
/// `text` is the exact string the `StyledText` was built from; it is what gets
/// registered with the selection (the field on `StyledText` is private).
fn render_inline_text(
  run: &InlineText, ctx: &RenderContext<'_>, ids: &mut usize, window: &mut Window, trailing: bool,
  fill_width: bool,
) -> gpui::Stateful<Div> {
  let built_text = run.text.clone();
  // Selection is a highlight run, not a hand-painted overlay: the text engine
  // already knows where every glyph is, so it draws the background for us
  // (wrapping, alignment and font fallback included). This replaces the canvas
  // overlay that had to recompute those positions by hand.
  let selection_highlights =
    with_selection_highlight(&run.highlights, next_run_start(ctx), run.text.len(), ctx);

  let mut styled = StyledText::new(built_text.clone());
  let styled_layout = styled.layout().clone();
  let highlights = selection_highlights.unwrap_or_else(|| run.highlights.clone());
  if !highlights.is_empty() {
    styled = styled.with_highlights(highlights);
  }
  if !run.code_ranges.is_empty() {
    styled = styled.with_font_family_overrides(
      run
        .code_ranges
        .iter()
        .cloned()
        .map(|range| (range, ctx.palette.mono_family.clone())),
    );
  }

  // The code boxes are painted behind the text from the layout the text
  // element produces, so wrapping, alignment and font fallback all stay with
  // gpui.
  let code_boxes = (!run.code_ranges.is_empty()).then(|| CodeBoxes {
    layout: styled.layout().clone(),
    ranges: run.code_ranges.clone(),
    fill: ctx.palette.inline_code_background,
    border: ctx.palette.border,
    radius: ctx.palette.inline_code_radius,
    line_height: body_line_height(window),
  });

  let background = code_boxes.map(|boxes| {
    gpui::canvas(
      move |_, _, _| (),
      move |_, _, window, _| boxes.paint(window),
    )
    .absolute()
    .size_full()
    .into_any_element()
  });

  let content: AnyElement = if run.links.is_empty() {
    styled.into_any_element()
  } else {
    let id = *ids;
    *ids += 1;

    let links = Rc::new(run.links.clone());
    let ranges: Vec<Range<usize>> = links.iter().map(|(range, _)| range.clone()).collect();
    let handler = ctx.on_link_click.cloned();
    let clickable = links.clone();

    // Track which link the pointer is over so the context menu can offer
    // "copy link" only when it applies.
    let hover_selection = ctx.selection.clone();
    let hover_links = clickable.clone();

    InteractiveText::new(
      ElementId::NamedInteger(ctx.id_prefix.clone(), id as u64),
      styled,
    )
    .on_hover(move |index, _, _, cx| {
      let Some(selection) = hover_selection.as_ref() else {
        return;
      };
      let url = index.and_then(|index| {
        hover_links
          .iter()
          .find(|(range, _)| range.contains(&index))
          .map(|(_, url)| url.clone())
      });
      selection.set_hovered_link(url);
      cx.refresh_windows();
    })
    .on_click(ranges, move |index, window, cx| {
      let Some((_, url)) = clickable.get(index) else {
        return;
      };

      match handler.as_ref() {
        Some(handler) => handler(url, window, cx),
        None => cx.open_url(url),
      }
    })
    .into_any_element()
  };

  // Selection, cursor and the highlight behind the run are shared with code
  // blocks, so a drag can span a paragraph and a fence.
  let selection_id = *ids;
  *ids += 1;
  let cursor = trailing
    .then(|| trailing_cursor_overlay(&styled_layout, built_text.len(), ctx))
    .flatten();
  selectable_text(
    content,
    styled_layout,
    &built_text,
    ElementId::NamedInteger(ctx.id_prefix.clone(), selection_id as u64),
    ctx,
    TextLayers {
      behind: background,
      suffix: cursor,
      fill_width,
    },
    window,
  )
}

fn render_blocks(
  blocks: &[MarkdownBlock], ctx: &RenderContext<'_>, ids: &mut usize, window: &mut Window,
  cx: &mut App, trailing: bool,
) -> Vec<AnyElement> {
  let refs: Vec<&MarkdownBlock> = blocks.iter().collect();
  render_block_refs(&refs, ctx, ids, window, cx, trailing)
}

fn render_block_refs(
  blocks: &[&MarkdownBlock], ctx: &RenderContext<'_>, ids: &mut usize, window: &mut Window,
  cx: &mut App, trailing: bool,
) -> Vec<AnyElement> {
  let last = blocks.len().saturating_sub(1);
  let mut rendered = Vec::with_capacity(blocks.len() + 1);

  for (index, block) in blocks.iter().enumerate() {
    let is_last = index == last;
    let block_ctx = if is_last {
      RenderContext {
        block_spacing: false,
        ..ctx.clone()
      }
    } else {
      ctx.clone()
    };
    let hosts_cursor = is_last && trailing && block_hosts_cursor(block);
    rendered.push(render_block(
      block,
      &block_ctx,
      hosts_cursor,
      ids,
      window,
      cx,
    ));
    // A trailing block with no text run of its own (a rule, an image, raw
    // HTML, an empty paragraph) cannot host the inline overlay; draw the
    // cursor as its own small block right after it.
    if is_last && trailing && ctx.cursor.is_some() && !block_hosts_cursor(block) {
      rendered.push(standalone_cursor(ctx, window));
    }
  }
  rendered
}

/// Whether `block` has an inline text run that can host the trailing cursor.
fn block_hosts_cursor(block: &MarkdownBlock) -> bool {
  match block {
    MarkdownBlock::Paragraph(inlines) => {
      !inlines.is_empty() && !matches!(inlines.as_slice(), [MarkdownInline::Image { .. }])
    }
    MarkdownBlock::Heading { inlines, .. } => !inlines.is_empty(),
    MarkdownBlock::CodeBlock(code) => !code.code.is_empty(),
    MarkdownBlock::BlockQuote { blocks, .. } => blocks.last().is_some_and(block_hosts_cursor),
    MarkdownBlock::List(list) => list
      .items
      .last()
      .and_then(|item| item.blocks.last())
      .is_some_and(block_hosts_cursor),
    MarkdownBlock::FootnoteDefinition { blocks, .. } => {
      blocks.last().is_some_and(block_hosts_cursor)
    }
    MarkdownBlock::Table(table) => table
      .rows
      .last()
      .unwrap_or(&table.header)
      .cells
      .last()
      .is_some_and(|cell| !cell.is_empty()),
    _ => false,
  }
}

fn render_block(
  block: &MarkdownBlock, ctx: &RenderContext<'_>, trailing: bool, ids: &mut usize,
  window: &mut Window, cx: &mut App,
) -> AnyElement {
  match block {
    MarkdownBlock::Paragraph(inlines) => {
      // A paragraph holding a single image is treated as a block image
      // instead of an inline text run.
      if let [MarkdownInline::Image { url, alt, .. }] = inlines.as_slice() {
        return render_image(url, alt, ctx, window, cx);
      }

      render_inlines(inlines, ctx, ids, window, cx, trailing)
        .mb(ctx.block_margin())
        .into_any_element()
    }
    MarkdownBlock::Heading { level, inlines } => {
      render_heading(*level, inlines, ctx, ids, window, cx, trailing)
    }
    MarkdownBlock::CodeBlock(code) => render_code_block(code, ctx, ids, window, trailing),
    MarkdownBlock::BlockQuote { kind, blocks } => {
      let accent = ctx.palette.quote_accent(*kind);
      // `render_blocks` drops the trailing margin of the last inner block, so
      // the symmetric padding below is the only bottom spacing and the text is
      // vertically centered. Inter-block spacing inside the quote is kept.
      let inner = render_blocks(blocks, ctx, ids, window, cx, trailing);

      v_flex()
        .w_full()
        .mb(ctx.palette.spacing.sm)
        .component_padding(DOCUMENT_SIZE)
        .rounded(ctx.palette.radius)
        .border_l_3()
        .border_color(accent)
        .bg(ctx.palette.quote_background)
        .children(inner)
        .into_any_element()
    }
    MarkdownBlock::List(list) => {
      // Each list gets its own discriminator: without it, item 0 of two sibling
      // lists would share a hover group and an element id.
      let list_id = *ids;
      *ids += 1;
      render_list(list, list_id, ctx, ids, window, cx, trailing)
    }
    MarkdownBlock::Table(table) => render_table(table, ctx, ids, window, cx, trailing),
    MarkdownBlock::Rule => Divider::horizontal()
      .my(ctx.palette.spacing.md)
      .into_any_element(),
    // Raw block HTML cannot be rendered without an HTML layout engine, so it
    // is shown as its source text, muted so it reads as "unrendered" rather
    // than as body copy.
    MarkdownBlock::Html(html) => div()
      .w_full()
      .mb(ctx.block_margin())
      .text_color(ctx.palette.muted_foreground)
      .child(html.clone())
      .into_any_element(),
    MarkdownBlock::Custom(custom) => render_custom_block(custom, ctx, window, cx),
    MarkdownBlock::FootnoteDefinition { label, blocks } => v_flex()
      .w_full()
      .mb(ctx.block_margin())
      .gap(ctx.palette.spacing.x2s)
      .child(
        div()
          .text_color(ctx.palette.muted_foreground)
          .child(format!("[^{label}]")),
      )
      .child(
        v_flex()
          .w_full()
          .pl(ctx.palette.spacing.sm)
          .children(render_blocks(blocks, ctx, ids, window, cx, trailing)),
      )
      .into_any_element(),
  }
}

fn render_custom_block(
  custom: &MarkdownCustomBlock, ctx: &RenderContext<'_>, window: &mut Window, cx: &mut App,
) -> AnyElement {
  if let Some(renderer) = ctx.custom_blocks.get(&custom.kind) {
    return div()
      .w_full()
      .mb(ctx.block_margin())
      .child(renderer(custom, window, cx))
      .into_any_element();
  }

  let fallback = if custom.payload.is_empty() {
    format!("{{{}}}", custom.kind)
  } else {
    custom.payload.to_string()
  };
  div()
    .w_full()
    .mb(ctx.block_margin())
    .text_color(ctx.palette.muted_foreground)
    .child(fallback)
    .into_any_element()
}

pub(super) fn render_heading(
  level: MarkdownHeadingLevel, inlines: &[MarkdownInline], ctx: &RenderContext<'_>,
  ids: &mut usize, window: &mut Window, cx: &mut App, trailing: bool,
) -> AnyElement {
  let text = render_inlines(inlines, ctx, ids, window, cx, trailing).line_height(relative(1.25));

  match level {
    MarkdownHeadingLevel::H1 => text.text_3xl().font_bold(),
    MarkdownHeadingLevel::H2 => text.text_2xl().font_bold(),
    MarkdownHeadingLevel::H3 => text.text_xl().font_semibold(),
    MarkdownHeadingLevel::H4 => text.text_lg().font_semibold(),
    MarkdownHeadingLevel::H5 => text.text_base().font_semibold(),
    MarkdownHeadingLevel::H6 => text.text_sm().font_semibold(),
  }
  .mt(ctx.palette.spacing.md)
  .mb(ctx.block_margin())
  .into_any_element()
}

pub(super) fn render_code_block(
  block: &MarkdownCodeBlock, ctx: &RenderContext<'_>, ids: &mut usize, window: &mut Window,
  trailing: bool,
) -> AnyElement {
  // Each code block consumes four ids: the horizontally scrollable body, the
  // copy button, the selectable code text, and the header's language label.
  let id = *ids;
  *ids += 4;

  let language = block.language.as_deref().unwrap_or("");
  let runs = highlighted_runs(language, &block.code, &ctx.palette.syntax);

  // Selection is merged into the cached runs only when one is active, so the
  // common no-selection render shares the cached `Arc` and does not deep-clone
  // the style-run vector.
  let selection_highlights =
    with_selection_highlight(runs.as_ref(), next_run_start(ctx), block.code.len(), ctx);

  let mut styled = StyledText::new(block.code.clone());
  match selection_highlights {
    Some(highlights) if !highlights.is_empty() => styled = styled.with_highlights(highlights),
    _ if !runs.is_empty() => {
      styled = styled.with_highlights(runs.as_ref().iter().cloned());
    }
    _ => {}
  }
  let code_layout = styled.layout().clone();
  if !block.code.is_empty() {
    styled =
      styled.with_font_family_overrides([(0..block.code.len(), ctx.palette.mono_family.clone())]);
  }

  let copy_button = ctx.copy_code_button.then(|| {
    let code = block.code.clone();
    let copy_label = t!("markdown.copy_code");
    Button::new(ElementId::NamedInteger(
      ctx.id_prefix.clone(),
      id as u64 + 1,
    ))
    .icon(Icon::new(IconName::Copy))
    .with_size(DOCUMENT_SIZE)
    .flat()
    .tooltip(move |window, cx| Tooltip::new(copy_label.clone()).build(window, cx))
    .on_click(move |_, _, cx| {
      cx.write_to_clipboard(ClipboardItem::new_string(code.to_string()));
    })
  });

  let language_label = (!language.is_empty()).then(|| {
    IconLabel::new(ElementId::NamedInteger(
      ctx.id_prefix.clone(),
      id as u64 + 3,
    ))
    .icon(Icon::new(IconName::Code))
    .label(language.to_string())
    .with_size(DOCUMENT_SIZE)
  });

  let show_header = !language.is_empty() || copy_button.is_some();

  // The surface mirrors `Editor` in code mode: `editor_background`, the theme
  // radius, an `input` border and the editor's 1.5 line height.
  v_flex()
    .w_full()
    .mb(ctx.block_margin())
    .rounded(ctx.palette.radius)
    .border_1()
    .border_color(ctx.palette.input_border)
    .bg(ctx.palette.code_block_background)
    .text_color(ctx.palette.foreground)
    .line_height(ctx.palette.code_line_height)
    .overflow_hidden()
    .when(show_header, |this| {
      this.child(
        h_flex()
          .w_full()
          .items_center()
          .justify_between()
          .container_size(DOCUMENT_SIZE)
          .container_gap(DOCUMENT_SIZE)
          .bg(ctx.palette.table_header_background)
          .text_color(ctx.palette.table_head_foreground)
          .border_b_1()
          .border_color(ctx.palette.input_border)
          .when_some(language_label, |row, label| row.child(label))
          .when_some(copy_button, |row, button| row.child(button)),
      )
    })
    .child(
      Scroll::horizontal()
        .w_full()
        .id(ElementId::NamedInteger(ctx.id_prefix.clone(), id as u64))
        .child(
          div()
            .flex_none()
            .whitespace_nowrap()
            .min_w_full()
            .component_padding(DOCUMENT_SIZE)
            .child(
              // Code is selectable through the same path as prose.
              selectable_text(
                styled.into_any_element(),
                code_layout.clone(),
                &block.code,
                ElementId::NamedInteger(ctx.id_prefix.clone(), id as u64 + 2),
                ctx,
                TextLayers {
                  behind: None,
                  suffix: trailing
                    .then(|| trailing_cursor_overlay(&code_layout, block.code.len(), ctx))
                    .flatten(),
                  fill_width: true,
                },
                window,
              ),
            ),
        ),
    )
    .into_any_element()
}

pub(super) fn render_list(
  list: &MarkdownList, list_id: usize, ctx: &RenderContext<'_>, ids: &mut usize,
  window: &mut Window, cx: &mut App, trailing: bool,
) -> AnyElement {
  // One text line, resolved from the window's text style. Markers are centered
  // inside a box of this height so they line up with the text's optical center
  // (gpui centers glyphs within the line box).
  let line_height = body_line_height(window);
  // The gutter is one rem by default, which already fits a bullet and a number
  // of a few digits. Only very long numbering needs more, so the widest marker
  // in *this* list is measured and the gutter grows to fit it. Every item
  // shares the resulting gutter, so their text starts at the same x.
  let gutter = if list.ordered {
    list
      .items
      .iter()
      .enumerate()
      .filter(|(_, item)| item.task.is_none())
      .map(|(index, _)| marker_width(&format!("{}.", list.start + index as u64), window))
      .fold(marker_gutter().0, f32::max)
  } else {
    marker_gutter().0
  };
  let gutter = rems(gutter);
  let mut items = Vec::with_capacity(list.items.len());

  let last_item = list.items.len().saturating_sub(1);
  for (index, item) in list.items.iter().enumerate() {
    let content = v_flex()
      .flex_1()
      .min_w_0()
      .gap(ctx.palette.spacing.x2s)
      .children(render_blocks(
        &item.blocks,
        ctx,
        ids,
        window,
        cx,
        trailing && index == last_item,
      ));

    // Each item is its own hover group, so only the marker under the pointer
    // brightens to full opacity instead of the whole list. The list id keeps
    // sibling lists from sharing groups.
    let item_key = (list_id as u64) << 16 | index as u64;
    let group = SharedString::from(format!("md-li-{}", item_key));

    let marker: AnyElement = match item.task {
      Some(checked) => {
        let id = *ids;
        *ids += 1;
        render_task_marker(
          ElementId::NamedInteger(ctx.id_prefix.clone(), id as u64),
          checked,
          window,
        )
      }
      // Both marker kinds are plain colored glyphs: a number followed by a
      // period, or an asterisk. They share one gutter and one color so the two
      // list kinds read as the same component.
      None if list.ordered => marker_line(
        line_height,
        div()
          .min_w(gutter)
          .flex()
          .justify_end()
          .text_color(ctx.palette.list_marker)
          .group_hover(group.clone(), |this| {
            this.text_color(ctx.palette.list_marker_hovered)
          })
          .child(format!("{}.", list.start + index as u64)),
      ),
      // The bullet is right-aligned in the same gutter as the numbers, so both
      // list kinds end their marker at the content edge and their text starts
      // at the same x. Left-aligning the bullet instead (its natural width is
      // one glyph) leaves it visually to the left of a number's last digit.
      None => marker_line(
        line_height,
        div()
          .min_w(gutter)
          .flex()
          .justify_end()
          .text_color(ctx.palette.list_marker)
          .group_hover(group.clone(), |this| {
            this.text_color(ctx.palette.list_marker_hovered)
          })
          .child("*"),
      ),
    };

    // `items_start` aligns the marker with the top of the item's first line, so
    // bullets, numbers and task boxes all sit on the text without any
    // hand-tuned height.
    // `group` only registers a hitbox (and therefore only makes `group_hover`
    // fire) for elements that also have an id, so the row carries one.
    items.push(
      h_flex()
        .id(ElementId::NamedInteger(
          ctx.id_prefix.clone(),
          ROW_ID_BASE + item_key,
        ))
        .w_full()
        .items_start()
        .gap(ctx.palette.spacing.xs)
        .group(group)
        .child(marker)
        .child(content),
    );
  }

  v_flex()
    .w_full()
    .mb(ctx.block_margin())
    .children(items)
    .into_any_element()
}

/// Line height of the document body, as a multiple of the inherited font size.
/// The document root applies it via `line_height(relative(..))`; render code
/// that needs the value before the root style is applied (marker and code-box
/// centering) must derive it from [`Size::Medium::text_line_height`] instead of
/// reading `window.text_style()`, which still reports the parent's style at
/// that point.
///
/// The body sits at the default (1em) size tier, so the ratio is the Medium
/// tier's line height — the same `1.5` [`crate::Editor`] lays code out with.
pub(super) fn body_line_height(window: &Window) -> Pixels {
  let rem_size = window.rem_size();
  let font_size = window.text_style().font_size.to_pixels(rem_size);
  font_size * Size::Medium.text_line_height().0
}

/// Offset that keeps list row ids from colliding with the ids allocated for
/// links, code blocks and task markers in the same document.
const ROW_ID_BASE: u64 = 1 << 40;

/// Default gutter reserved for a list marker: one rem, which fits a bullet and
/// a one- or two-digit number. Longer numbering widens the gutter per list (see
/// `render_list`).
fn marker_gutter() -> Rems {
  rems(1.0)
}

/// Width of one marker string, so a list can size its gutter to its widest
/// number instead of guessing.
fn marker_width(text: &str, window: &Window) -> f32 {
  let text_style = window.text_style();
  let rem_size = window.rem_size();
  let font_size = text_style.font_size.to_pixels(rem_size);
  let runs = [text_style.to_run(text.len())];
  let width = window
    .text_system()
    .shape_line(text.to_string().into(), font_size, &runs, None)
    .width;

  // `Pixels` has no public accessor, so convert through a ratio instead.
  let one_rem = rems(1.).to_pixels(rem_size);
  width / one_rem
}

/// Wraps a list marker in a one-line-tall box with the marker centered, so
/// bullets and numbers sit on the text's optical center instead of being
/// top-aligned against the line box.
fn marker_line(line_height: Pixels, marker: Div) -> AnyElement {
  h_flex()
    .flex_shrink_0()
    .items_center()
    .h(line_height)
    .child(marker)
    .into_any_element()
}

/// Renders the read-only checkbox of a task list item.
///
/// This is the design system's [`Checkbox`] itself, disabled so it neither
/// takes focus nor toggles. A task marker has to match every other checkbox in
/// the application — box size, corner radius, fill and border colors, check
/// glyph — so it is reused rather than approximated with a hand-drawn box.
fn render_task_marker(id: ElementId, checked: bool, window: &Window) -> AnyElement {
  // `medium` keeps the box at the body text size (`small` would shrink it
  // relative to the surrounding 1em copy).
  //
  // Vertical alignment: gpui centers a line's glyphs inside the line box
  // (`padding_top = (line_height - ascent - descent) / 2`), so the text's
  // optical center sits at half the line height. The checkbox box is only
  // `component_height / 2` tall (1em), so aligning it by its own top edge
  // leaves it above the text. Giving the marker a one-line-tall box and
  // centering the checkbox inside it puts the box on the text's center line.
  //
  // One text line at this document's line height. `window.text_style()` cannot
  // be used directly: `render` runs before the root style is applied, so it
  // still reports the parent's (default) line height rather than this
  // document's 1.5 ratio.
  let line_height = body_line_height(window);

  h_flex()
    .flex_shrink_0()
    .items_center()
    .h(line_height)
    .child(Checkbox::new(id).checked(checked).disabled(true).medium())
    .into_any_element()
}

/// Horizontal padding around an inline code span, in rems, before the border
/// is accounted for.
///
/// The box draws a 1px border on each side, and padding is measured inside the
/// border, so using this value directly would give the text `0.25rem + 1px` of
/// visual breathing room. `inline_code_pad_x` subtracts that pixel back, the
/// same way `Size::component_py` compensates its border (negative padding is
/// not representable in taffy). There is no vertical padding: the box is sized
/// by the text's own line box, so it stays flush with the surrounding prose.
const INLINE_CODE_PAD_X: f32 = 0.25;

/// Border width of an inline code box, in pixels.
const INLINE_CODE_BORDER: f32 = 1.0;

/// Horizontal padding actually applied, border excluded.
///
/// Clamped at zero: at very small rem sizes `0.25rem` can be narrower than the
/// 1px border, and a negative padding would produce an inverted rectangle.
pub(super) fn inline_code_pad_x(rem_size: Pixels) -> Pixels {
  let pad = rems(INLINE_CODE_PAD_X).to_pixels(rem_size) - px(INLINE_CODE_BORDER);
  pad.max(px(0.))
}

/// Narrowest a measured column may become, so a one-character column still
/// reads as a column.
pub(super) const TABLE_MIN_COLUMN_WIDTH: f32 = 4.0;
/// Widest a measured column may become before its content wraps.
pub(super) const TABLE_MAX_COLUMN_WIDTH: f32 = 32.0;

/// Measures the natural width of every column by shaping its widest cell.
///
/// Columns size to their content instead of splitting the row evenly: a table
/// of `| a | b |` no longer gives both columns half the pane. Returns pixel
/// widths clamped to [`TABLE_MIN_COLUMN_WIDTH`]..[`TABLE_MAX_COLUMN_WIDTH`].
fn render_image(
  url: &str, alt: &[MarkdownInline], ctx: &RenderContext<'_>, window: &mut Window, cx: &mut App,
) -> AnyElement {
  let alt_text = InlineRender::build(alt, ctx.palette).text;

  if let Some(handler) = ctx.image_handler {
    return handler(url, &alt_text, window, cx);
  }

  let title = if alt_text.is_empty() {
    url
  } else {
    alt_text.as_str()
  };

  // An asset-backed URL draws the image; a remote one cannot be loaded here.
  if is_remote_url(url) || !asset_exists(url, cx) {
    return render_image_placeholder(url, title, ctx);
  }

  v_flex()
    .w_full()
    .mb(ctx.block_margin())
    .gap(ctx.palette.spacing.x2s)
    .items_center()
    .child(
      gpui::img(url.to_string())
        .max_w_full()
        .rounded(ctx.palette.radius),
    )
    .when(!alt_text.is_empty(), |this| {
      this.child(
        div()
          .text_color(ctx.palette.muted_foreground)
          .child(alt_text.clone()),
      )
    })
    .into_any_element()
}

/// Whether an image URL points outside the asset source.
fn is_remote_url(url: &str) -> bool {
  let lower = url.trim_start().to_ascii_lowercase();
  lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("data:")
}

/// Whether the application's asset source can load `path`.
fn asset_exists(path: &str, cx: &App) -> bool {
  matches!(cx.asset_source().load(path), Ok(Some(_)))
}

/// Dashed placeholder used for images that cannot be loaded, so the document
/// still shows that an image belongs there.
fn render_image_placeholder(url: &str, title: &str, ctx: &RenderContext<'_>) -> AnyElement {
  v_flex()
    .w_full()
    .mb(ctx.block_margin())
    .gap(ctx.palette.spacing.x2s)
    .component_padding(DOCUMENT_SIZE)
    .rounded(ctx.palette.radius)
    .border_1()
    .border_dashed()
    .border_color(ctx.palette.border)
    .bg(ctx.palette.placeholder_background)
    .child(
      h_flex()
        .gap(ctx.palette.spacing.xs)
        .items_center()
        .child(
          div()
            .px(ctx.palette.spacing.x2s)
            .rounded_sm()
            .bg(ctx.palette.border)
            .text_color(ctx.palette.muted_foreground)
            .child(t!("markdown.image")),
        )
        .child(div().font_semibold().child(title.to_string())),
    )
    .child(
      div()
        .text_color(ctx.palette.muted_foreground)
        .child(url.to_string()),
    )
    .into_any_element()
}

/// Returns the canonical highlighter language for a fenced code block's info
/// string, or `None` when the language is unknown or highlighting is disabled.
fn canonical_language(language: &str) -> Option<SharedString> {
  #[cfg(not(feature = "tree-sitter-languages"))]
  {
    let _ = language;
    None
  }

  #[cfg(feature = "tree-sitter-languages")]
  {
    let language = crate::Language::from_name(&language.to_ascii_lowercase());
    (language != crate::Language::Plain).then(|| SharedString::from(language.name()))
  }
}

/// Maximum number of syntax highlight results kept in the process-wide cache.
const HIGHLIGHT_CACHE_CAPACITY: usize = 128;

/// Highlighted style runs for a code block.
type HighlightRuns = Arc<Vec<(Range<usize>, HighlightStyle)>>;

/// Verified cache key: the canonical language, the code and the syntax theme
/// the runs were highlighted with.
///
/// `HighlightTheme` has no cheap content equality (its style fields are the
/// relevant inputs and live behind a `Deref`), but the theme-derived themes are
/// one shared `Arc` per theme revision (see `HighlightTheme::from_theme`), so
/// pointer identity is a correct and collision-free syntax identity.
struct HighlightCacheKey {
  language: SharedString,
  code: SharedString,
  syntax: Arc<HighlightTheme>,
}

impl Clone for HighlightCacheKey {
  fn clone(&self) -> Self {
    Self {
      language: self.language.clone(),
      code: self.code.clone(),
      syntax: self.syntax.clone(),
    }
  }
}

impl PartialEq for HighlightCacheKey {
  fn eq(&self, other: &Self) -> bool {
    self.language == other.language
      && self.code == other.code
      && Arc::ptr_eq(&self.syntax, &other.syntax)
  }
}

impl Eq for HighlightCacheKey {}

impl Hash for HighlightCacheKey {
  fn hash<H: Hasher>(&self, state: &mut H) {
    self.language.hash(state);
    self.code.hash(state);
    // Hash the syntax colors, not the pointer: the map bucket key must stay
    // stable across cache generations, and two equal keys (same colors) should
    // land in the same bucket. Pointer identity is what `eq` checks.
    self.syntax.style.syntax.hash(state);
  }
}

/// Process-wide cache of highlighted code blocks, keyed by the verified
/// `(language, code, syntax)` identity and evicted FIFO so more than
/// [`HIGHLIGHT_CACHE_CAPACITY`] blocks no longer clear the whole cache.
struct HighlightCache {
  entries: HashMap<HighlightCacheKey, HighlightRuns>,
  /// Insertion order of the keys, oldest first, for FIFO eviction.
  order: VecDeque<HighlightCacheKey>,
}

static HIGHLIGHT_CACHE: LazyLock<Mutex<HighlightCache>> = LazyLock::new(|| {
  Mutex::new(HighlightCache {
    entries: HashMap::new(),
    order: VecDeque::new(),
  })
});

/// Returns highlighted style runs for a code block, using a process-wide
/// cache so re-rendering the same document does not reparse the syntax tree.
///
/// The cache key is verified (language, code and syntax identity), so a hash
/// collision re-highlights instead of returning another block's runs. Hits
/// share one `Arc`, so the common no-selection render does not deep-clone the
/// style-run vector.
pub(super) fn highlighted_runs(
  language: &str, code: &str, syntax: &Arc<HighlightTheme>,
) -> HighlightRuns {
  if language.is_empty() || code.is_empty() {
    return Arc::new(Vec::new());
  }

  let Some(language) = canonical_language(language) else {
    return Arc::new(Vec::new());
  };

  let key = HighlightCacheKey {
    language: language.clone(),
    code: SharedString::from(code),
    syntax: syntax.clone(),
  };

  {
    let cache = HIGHLIGHT_CACHE
      .lock()
      .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(runs) = cache.entries.get(&key) {
      return runs.clone();
    }
  }

  let mut highlighter = SyntaxHighlighter::new(language.as_ref());
  highlighter.update(None, &Rope::from(code));
  let runs: HighlightRuns = Arc::new(highlighter.styles(&(0..code.len()), syntax));

  let mut cache = HIGHLIGHT_CACHE
    .lock()
    .unwrap_or_else(|poisoned| poisoned.into_inner());
  if cache.entries.len() >= HIGHLIGHT_CACHE_CAPACITY {
    // Evict the oldest entry instead of clearing every cached block, so a
    // document with more than 128 code blocks does not re-highlight all of
    // them on every frame.
    if let Some(evicted) = cache.order.pop_front() {
      cache.entries.remove(&evicted);
    }
  }
  cache.entries.insert(key.clone(), runs.clone());
  cache.order.push_back(key);

  runs
}

/// Markdown renderer.
///
/// Build the element with [`Markdown::new`], which parses the source, or with
/// [`Markdown::from_parsed`] when the parse result is cached. The element
/// renders its blocks into a vertical stack, filling the available width;
/// wrap it in a scroll container to make long documents scrollable.
///
/// ```no_run
/// use gpui::{ParentElement as _, Styled};
/// use woocraft::{Markdown, Scroll};
///
/// let _ = Scroll::vertical().flex_1().child(Markdown::new(
///   "# Title\n\nParagraph with a [link](https://example.com).",
/// ));
/// ```
/// Text selection inside one rendered markdown document.
///
/// Each rendered text run registers itself and its byte range, so a pointer
/// position can be mapped back to a document offset. Offsets are relative to
/// the concatenation of all runs in render order, which is what the copy
/// action, the context menu and `on_selection_change` slice.
#[derive(Default, Clone, IntoElement)]
pub struct Markdown {
  style: StyleRefinement,
  parsed: Rc<ParsedMarkdown>,
  id_prefix: Option<SharedString>,
  on_link_click: Option<LinkClickHandler>,
  image_handler: Option<MarkdownImageHandler>,
  copy_code_button: bool,
  selectable: bool,
  on_selection_change: Option<Rc<dyn Fn(Option<String>)>>,
  context_menu_builder: Option<MarkdownContextMenuBuilder>,
  cursor: Option<MarkdownCursor>,
  extensions: MarkdownExtensions,
}

impl Markdown {
  /// Creates a markdown element by parsing the given source.
  ///
  /// Parsing happens eagerly; for documents that are rendered every frame,
  /// cache a [`ParsedMarkdown`] and use [`Markdown::from_parsed`] instead.
  pub fn new(source: impl Into<SharedString>) -> Self {
    let source = source.into();
    Self::from_parsed(ParsedMarkdown::parse(&source))
  }

  /// Creates a markdown element from an already parsed document.
  pub fn from_parsed(parsed: ParsedMarkdown) -> Self {
    Self::from_shared(Rc::new(parsed))
  }

  /// Creates a markdown element from a shared parse result.
  ///
  /// Use this when the parsed document is cached behind an `Rc` (for example
  /// in view state) so rebuilding the element every frame does not clone the
  /// block tree.
  pub fn from_shared(parsed: Rc<ParsedMarkdown>) -> Self {
    Self {
      style: StyleRefinement::default(),
      parsed,
      id_prefix: None,
      on_link_click: None,
      image_handler: None,
      copy_code_button: true,
      selectable: true,
      on_selection_change: None,
      context_menu_builder: None,
      cursor: None,
      extensions: MarkdownExtensions::default(),
    }
  }

  /// Replaces the source text, re-parsing it with the current processors.
  pub fn source(mut self, source: impl Into<SharedString>) -> Self {
    let source = source.into();
    let parsed = {
      let processors = self.extensions.processor_refs();
      ParsedMarkdown::parse_with(&source, &processors)
    };
    self.parsed = Rc::new(parsed);
    self
  }

  /// Registers a markdown syntax processor.
  ///
  /// Processors extend the built-in CommonMark/GFM parser: source hooks rewrite
  /// the source before parsing, block hooks rewrite the parsed tree and can
  /// emit custom block/inline nodes. When a processor is added to an existing
  /// element, the document is re-parsed from its stored source with the full
  /// processor pipeline.
  ///
  /// ```no_run
  /// use woocraft::{Markdown, MarkdownBlock, MarkdownInline, MarkdownProcessor};
  ///
  /// struct MentionProcessor;
  /// impl MarkdownProcessor for MentionProcessor {
  ///   fn name(&self) -> &str { "mention" }
  ///   fn process_blocks(&self, blocks: &mut Vec<MarkdownBlock>) {
  ///     for block in blocks {
  ///       block.visit_inline_lists_mut(&mut |inlines| {
  ///         for inline in inlines.iter_mut() {
  ///           if let MarkdownInline::Text(text) = inline
  ///             && let Some(name) = text.strip_prefix('@')
  ///           {
  ///             *inline = MarkdownInline::custom("mention", name.to_string());
  ///           }
  ///         }
  ///       });
  ///     }
  ///   }
  /// }
  ///
  /// let markdown = Markdown::new("Hello @ada").processor(MentionProcessor);
  /// ```
  pub fn processor(mut self, processor: impl MarkdownProcessor + 'static) -> Self {
    self.extensions.add_processor(processor);
    self.reparse();
    self
  }

  /// Registers a renderer for custom blocks of `kind`.
  ///
  /// The renderer returns any native gpui element and replaces the fallback
  /// text for matching [`MarkdownBlock::Custom`] nodes.
  ///
  /// ```no_run
  /// use gpui::{IntoElement as _, ParentElement as _, div};
  /// use woocraft::{Markdown, MarkdownBlock};
  ///
  /// let markdown = Markdown::new("# Title\n\nParagraph")
  ///   .custom_block("badge", |block, _window, _cx| {
  ///     div().child(block.payload.to_string()).into_any_element()
  ///   })
  ///   .prepend_block(MarkdownBlock::custom("badge", "beta"));
  /// ```
  pub fn custom_block(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.extensions.add_custom_block(kind, renderer);
    self
  }

  /// Registers a renderer for custom inline nodes of `kind`.
  ///
  /// The renderer returns any native gpui element, which is laid out inline
  /// with the surrounding paragraph or heading text.
  pub fn custom_inline(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.extensions.add_custom_inline(kind, renderer);
    self
  }

  /// Prepends a block to the rendered document.
  ///
  /// The block is rendered ahead of the parsed content without re-parsing or
  /// cloning the cached document tree. Pair it with [`Markdown::custom_block`]
  /// to inject a native gpui component into the body.
  pub fn prepend_block(mut self, block: MarkdownBlock) -> Self {
    self.extensions.add_prepend_block(block);
    self
  }

  /// Appends a block to the rendered document without re-parsing the source.
  pub fn append_block(mut self, block: MarkdownBlock) -> Self {
    self.extensions.add_append_block(block);
    self
  }

  /// Merges a reusable bundle of markdown processors, renderers and injected
  /// blocks.
  ///
  /// When the bundle contains processors the document is re-parsed with the
  /// complete pipeline; renderers and injected blocks only affect rendering.
  pub fn extensions(mut self, extensions: MarkdownExtensions) -> Self {
    let has_processors = extensions.has_processors();
    self.extensions.merge(extensions);
    if has_processors {
      self.reparse();
    }
    self
  }

  fn reparse(&mut self) {
    let source = self.parsed.source().to_owned();
    let parsed = {
      let processors = self.extensions.processor_refs();
      ParsedMarkdown::parse_with(&source, &processors)
    };
    self.parsed = Rc::new(parsed);
  }

  /// Overrides the default link behavior, which is `cx.open_url(url)`.
  ///
  /// Use this to route links inside an application (open a file, focus a
  /// panel, show a confirmation dialog, …) instead of handing them to the
  /// system browser.
  pub fn on_link_click(mut self, handler: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
    self.on_link_click = Some(Rc::new(handler));
    self
  }

  /// Installs a handler that draws real elements for markdown images.
  ///
  /// Without a handler, a paragraph that only contains an image renders a
  /// placeholder with the alt text and URL, and inline images render as
  /// links.
  pub fn image_handler(
    mut self, handler: impl Fn(&str, &str, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.image_handler = Some(Rc::new(handler));
    self
  }

  /// Overrides the namespace of the interactive element ids inside the
  /// document.
  ///
  /// The default prefix is derived from the source text, which keeps two
  /// different documents apart. Rendering the *same* document twice in one
  /// window (two panels showing one preview, a diff of itself, …) needs
  /// distinct prefixes, otherwise link and scroll state is shared:
  ///
  /// ```no_run
  /// use std::rc::Rc;
  /// use woocraft::{Markdown, ParsedMarkdown};
  ///
  /// let parsed = Rc::new(ParsedMarkdown::parse("# Title"));
  /// let _ = Markdown::from_shared(parsed.clone()).id_prefix("preview-left");
  /// let _ = Markdown::from_shared(parsed.clone()).id_prefix("preview-right");
  /// ```
  pub fn id_prefix(mut self, prefix: impl Into<SharedString>) -> Self {
    self.id_prefix = Some(prefix.into());
    self
  }

  /// Shows or hides the copy button in the header of code blocks.
  ///
  /// The button is shown by default.
  pub fn copy_code_button(mut self, copy_code_button: bool) -> Self {
    self.copy_code_button = copy_code_button;
    self
  }

  /// Registers a callback invoked whenever the text selection changes.
  ///
  /// The callback receives the selected text, or `None` when the selection is
  /// cleared. Useful for showing a selection count, syncing a toolbar, or
  /// mirroring the selection elsewhere.
  pub fn on_selection_change(mut self, handler: impl Fn(Option<String>) + 'static) -> Self {
    self.on_selection_change = Some(Rc::new(handler));
    self
  }

  /// Adds custom items to the markdown context menu.
  ///
  /// The builder receives the menu after the built-in items (copy, select all)
  /// and the current selection text, and returns the menu to show. This keeps
  /// the built-in actions intact while letting an application add its own.
  ///
  /// ```no_run
  /// use woocraft::{Markdown, PopupMenuItem};
  ///
  /// let source = "# Title";
  /// let _ = Markdown::new(source).context_menu(|menu, _selected, _window, _cx| {
  ///   menu.separator().item(PopupMenuItem::new("Search selection"))
  /// });
  /// ```
  pub fn context_menu(
    mut self,
    builder: impl Fn(PopupMenu, Option<String>, &mut Window, &mut App) -> PopupMenu + 'static,
  ) -> Self {
    self.context_menu_builder = Some(Rc::new(builder));
    self
  }

  /// Draws a caret at the end of the document's last text run.
  ///
  /// Markdown is block based, so a caret appended after the element would sit
  /// at the start of a new block. This cursor is painted by an overlay on the
  /// last rendered text run instead (paragraph, heading, list item, quote, code
  /// block or table cell), following the last wrapped line. The color carries
  /// its alpha, so an application can animate the cursor by passing a
  /// different color on each frame.
  pub fn cursor(mut self, cursor: MarkdownCursor) -> Self {
    self.cursor = Some(cursor);
    self
  }

  /// Enables or disables pointer text selection.
  ///
  /// Selection is on by default: dragging over the document highlights text,
  /// `cmd/ctrl-c` copies it and the context menu offers the same. Turn it off
  /// for read-only chrome where selecting the text would be noise.
  pub fn selectable(mut self, selectable: bool) -> Self {
    self.selectable = selectable;
    self
  }

  /// Returns the parsed document backing this element.
  pub fn parsed(&self) -> &ParsedMarkdown {
    &self.parsed
  }
}

impl_styled!(Markdown);

impl RenderOnce for Markdown {
  fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
    let palette = MarkdownPalette::new(cx.theme());
    let mut ids = 0usize;
    let id_prefix = self
      .id_prefix
      .clone()
      .unwrap_or_else(|| SharedString::from(format!("md-{}", self.parsed.seed())));
    // The selection must survive across frames: pointer handlers run later than
    // render, so a fresh `default()` per frame would discard every drag. It is
    // kept in window keyed state, keyed by the document's id prefix.
    let selection = self.selectable.then(|| {
      window
        .use_keyed_state(
          ElementId::NamedInteger(SharedString::from("md-selection"), self.parsed.seed()),
          cx,
          |_, _| MarkdownSelection::default(),
        )
        .read(cx)
        .clone()
    });
    // The document text and run registry are rebuilt every frame: they mirror
    // the current render, so they must start empty. The selected range is kept
    // as-is.
    if let Some(selection) = selection.as_ref() {
      selection.runs.borrow_mut().clear();
      if let Some(handler) = self.on_selection_change.clone() {
        *selection.on_change.borrow_mut() = Some(handler);
      }
    }

    let ctx = RenderContext {
      palette: palette.as_ref(),
      on_link_click: self.on_link_click.as_ref(),
      image_handler: self.image_handler.as_ref(),
      custom_blocks: &self.extensions.custom_blocks,
      custom_inlines: &self.extensions.custom_inlines,
      copy_code_button: self.copy_code_button,
      block_spacing: true,
      id_prefix,
      selection: selection.clone(),
      cursor: self.cursor.clone(),
    };

    // The document inherits the surrounding font size (1em) instead of forcing
    // one, and sets a single line height so every block shares the same
    // vertical rhythm. `1.5` matches `Editor`'s line height.
    let actions_selection = selection.clone();
    let select_all_selection = selection.clone();
    let menu_selection = selection.clone();
    let builder = self.context_menu_builder.clone();

    // A focus handle makes the document a keyboard target: without it the
    // `MARKDOWN_CONTEXT` actions never dispatch, so copy and select-all would
    // silently do nothing.
    let focus_handle = window
      .use_keyed_state(
        ElementId::NamedInteger(SharedString::from("md-focus"), self.parsed.seed()),
        cx,
        |_, cx| cx.focus_handle(),
      )
      .read(cx)
      .clone();

    // One window-level gesture listener for the whole document: every run
    // registers its layout with the selection, and this resolves the pointer
    // against all of them. The gesture belongs to the document only between a
    // left press that landed on a text run and its release: anything else
    // (dragging the title bar, a slider, another widget) must not extend a
    // selection left over from an earlier gesture.
    let drag_selection = selection.clone();
    let drag_root = gpui::canvas(
      |_, _, _| (),
      move |_, _, window, _| {
        let Some(selection) = drag_selection.clone() else {
          return;
        };

        // Capture runs before any element handler, so a press that lands on a
        // text run clears the old anchor here and then sets a fresh one in its
        // own bubble mouse-down handler; a press anywhere else leaves it
        // cleared.
        let press = selection.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
          if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            press.cancel_drag();
          }
        });

        let drag = selection.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
          if phase != DispatchPhase::Bubble || !event.dragging() {
            return;
          }
          if drag.drag_anchor().is_none() {
            return;
          }
          if let Some(offset) = drag.offset_at(event.position) {
            drag.extend_drag(offset);
            cx.refresh_windows();
          }
        });

        // The release commits the dragged range and clears the anchor. A
        // double or triple click clears the anchor in its own click handler,
        // which runs before this listener, so the range it picked is kept.
        let release = selection;
        window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
          if phase != DispatchPhase::Bubble || event.button != MouseButton::Left {
            return;
          }
          if release.drag_anchor().is_none() {
            return;
          }
          release.finish_drag(release.offset_at(event.position));
          cx.refresh_windows();
        });
      },
    )
    .absolute()
    .size_0();

    v_flex()
      .id(ElementId::NamedInteger(
        SharedString::from(format!("md-root-{}", self.parsed.seed())),
        0,
      ))
      .relative()
      .child(drag_root)
      .w_full()
      .line_height(relative(Size::Medium.text_line_height().0))
      .text_color(palette.foreground)
      .track_focus(&focus_handle)
      .key_context(crate::actions::MARKDOWN_CONTEXT)
      .when(selection.is_some(), |this| {
        this
          .on_action(move |_: &crate::actions::MarkdownCopy, _window, cx| {
            let Some(text) = actions_selection
              .as_ref()
              .and_then(MarkdownSelection::selected_text)
            else {
              return;
            };
            cx.write_to_clipboard(ClipboardItem::new_string(text));
          })
          .on_action(move |_: &crate::actions::MarkdownSelectAll, _, cx| {
            if let Some(selection) = select_all_selection.as_ref() {
              selection.select_all();
              cx.refresh_windows();
            }
          })
      })
      .refine_style(&self.style)
      .children({
        let blocks = self.parsed.blocks();
        let mut all: Vec<&MarkdownBlock> = Vec::with_capacity(
          self.extensions.prepend_blocks.len() + blocks.len() + self.extensions.append_blocks.len(),
        );
        all.extend(self.extensions.prepend_blocks.iter());
        all.extend(blocks.iter());
        all.extend(self.extensions.append_blocks.iter());
        let mut children = render_block_refs(&all, &ctx, &mut ids, window, cx, true);
        if all.is_empty() && ctx.cursor.is_some() {
          children.push(standalone_cursor(&ctx, window));
        }
        children
      })
      .map(|this| match menu_selection {
        Some(selection) => this
          .menu(move |menu, window, cx| {
            let has_selection = !selection.is_empty();

            let copy = {
              let selection = selection.clone();
              PopupMenuItem::new(t!("markdown.copy"))
                .disabled(!has_selection)
                .on_click(move |_, _, cx| {
                  if let Some(text) = selection.selected_text() {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                  }
                })
            };

            // A link under the pointer gets its own copy action, matching what
            // readers expect from a right-click on a hyperlink.
            let copy_link = selection.hovered_link().map(|url| {
              PopupMenuItem::new(t!("markdown.copy_link")).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.to_string()));
              })
            });

            let select_all = {
              let selection = selection.clone();
              PopupMenuItem::new(t!("markdown.select_all")).on_click(move |_, _, cx| {
                selection.select_all();
                cx.refresh_windows();
              })
            };

            let menu = menu.item(copy);
            let menu = match copy_link {
              Some(item) => menu.item(item),
              None => menu,
            };
            let menu = menu.item(select_all);

            // Application-provided items come last so the built-ins stay put.
            let selected = selection.selected_text();
            match builder.as_ref() {
              Some(builder) => builder(menu, selected, window, cx),
              None => menu,
            }
          })
          .at_pointer()
          .into_any_element(),
        None => this.into_any_element(),
      })
  }
}
