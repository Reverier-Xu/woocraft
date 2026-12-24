//! Syntax processors and custom nodes for extending markdown documents.
//!
//! Markdown parsing is intentionally extensible through two cooperating
//! layers:
//!
//! - A [`MarkdownProcessor`] can rewrite the markdown source before the
//!   built-in parser runs ([`MarkdownProcessor::process_source`]) and/or
//!   rewrite the parsed block tree afterwards
//!   ([`MarkdownProcessor::process_blocks`]).
//! - The rewritten tree can contain [`MarkdownBlock::Custom`] /
//!   [`MarkdownInline::Custom`] nodes. Applications register renderers for
//!   those nodes with [`Markdown::custom_block`](crate::Markdown::custom_block)
//!   and [`Markdown::custom_inline`](crate::Markdown::custom_inline), and each
//!   renderer returns any native gpui element.
//!
//! [`MarkdownExtensions`] bundles processors, renderers and injected blocks so
//! host components (for example a chat message body) can pass a complete
//! markdown configuration through without knowing any concrete processor.

use std::{collections::HashMap, rc::Rc};

use gpui::{AnyElement, App, SharedString, Window};

use super::parser::{MarkdownBlock, MarkdownInline};

/// A custom block emitted by a [`MarkdownProcessor`] or injected through
/// [`MarkdownExtensions::prepend_block`] /
/// [`MarkdownExtensions::append_block`].
///
/// `kind` selects the renderer registered with
/// [`Markdown::custom_block`](crate::Markdown::custom_block); `payload` is
/// owned by the processor and handed to that renderer verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MarkdownCustomBlock {
  /// Renderer key, matched against the registered block renderers.
  pub kind: SharedString,
  /// Processor-defined payload passed to the renderer.
  pub payload: SharedString,
}

impl MarkdownCustomBlock {
  /// Creates a custom block with `kind` and `payload`.
  pub fn new(kind: impl Into<SharedString>, payload: impl Into<SharedString>) -> Self {
    Self {
      kind: kind.into(),
      payload: payload.into(),
    }
  }
}

/// A custom inline node emitted by a [`MarkdownProcessor`].
///
/// `kind` selects the renderer registered with
/// [`Markdown::custom_inline`](crate::Markdown::custom_inline); `payload` is
/// handed to that renderer verbatim.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MarkdownCustomInline {
  /// Renderer key, matched against the registered inline renderers.
  pub kind: SharedString,
  /// Processor-defined payload passed to the renderer.
  pub payload: SharedString,
}

impl MarkdownCustomInline {
  /// Creates a custom inline with `kind` and `payload`.
  pub fn new(kind: impl Into<SharedString>, payload: impl Into<SharedString>) -> Self {
    Self {
      kind: kind.into(),
      payload: payload.into(),
    }
  }
}

/// A parse-time markdown syntax processor.
///
/// A document can be parsed with any number of processors (see
/// [`ParsedMarkdown::parse_with`](crate::ParsedMarkdown::parse_with)), or a
/// [`Markdown`](crate::Markdown) element can own processors through
/// [`Markdown::processor`](crate::Markdown::processor). Source hooks run in
/// registration order before parsing; block hooks run in registration order
/// after parsing.
///
/// Implementors commonly use [`MarkdownBlock::visit_inline_lists_mut`] or
/// [`visit_blocks_mut`] to rewrite text nodes into custom inline/block nodes.
///
/// ```
/// use woocraft::{MarkdownBlock, MarkdownInline, MarkdownProcessor};
///
/// struct MentionProcessor;
///
/// impl MarkdownProcessor for MentionProcessor {
///   fn name(&self) -> &str {
///     "mention"
///   }
///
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
/// ```
pub trait MarkdownProcessor {
  /// A stable name identifying the processor.
  ///
  /// The name is mixed into the document's id seed, so two documents parsed
  /// with different processors do not share element state.
  fn name(&self) -> &str {
    "markdown-processor"
  }

  /// Rewrites raw markdown source before the built-in parser runs.
  ///
  /// Processors run in registration order; each receives the previous
  /// processor's output.
  fn process_source(&self, source: &str) -> String {
    source.to_owned()
  }

  /// Rewrites the parsed block tree after the built-in parser runs.
  ///
  /// This is where a processor emits [`MarkdownBlock::Custom`] or
  /// [`MarkdownInline::Custom`] nodes.
  fn process_blocks(&self, blocks: &mut Vec<MarkdownBlock>) {
    let _ = blocks;
  }
}

/// Renderer for a custom markdown block.
pub type MarkdownCustomBlockRenderer =
  Rc<dyn Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static>;

/// Renderer for a custom markdown inline node.
pub type MarkdownCustomInlineRenderer =
  Rc<dyn Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static>;

/// A reusable bundle of markdown processors, custom renderers and injected
/// blocks.
///
/// Host components such as [`ChatMessage`](crate::ChatMessage) use this type
/// to pass a complete markdown injection configuration through to their body
/// while keeping concrete processors and renderers application-owned.
#[derive(Clone, Default)]
pub struct MarkdownExtensions {
  pub(super) processors: Vec<Rc<dyn MarkdownProcessor>>,
  pub(super) custom_blocks: HashMap<SharedString, MarkdownCustomBlockRenderer>,
  pub(super) custom_inlines: HashMap<SharedString, MarkdownCustomInlineRenderer>,
  pub(super) prepend_blocks: Vec<MarkdownBlock>,
  pub(super) append_blocks: Vec<MarkdownBlock>,
}

impl MarkdownExtensions {
  /// Creates an empty extension bundle.
  pub fn new() -> Self {
    Self::default()
  }

  /// Appends a syntax processor.
  pub fn processor(mut self, processor: impl MarkdownProcessor + 'static) -> Self {
    self.add_processor(processor);
    self
  }

  /// Registers a renderer for custom blocks of `kind`.
  ///
  /// The renderer can return any native gpui element; it replaces the default
  /// muted-text fallback for blocks with that kind.
  pub fn custom_block(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.add_custom_block(kind, renderer);
    self
  }

  /// Registers a renderer for custom inline nodes of `kind`.
  ///
  /// The renderer can return any native gpui element; it is laid out inline
  /// with the surrounding text run.
  pub fn custom_inline(
    mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) -> Self {
    self.add_custom_inline(kind, renderer);
    self
  }

  /// Prepends a block to the rendered document without re-parsing the source.
  ///
  /// Use this for plugin-owned content that belongs above the message body
  /// (for example a reply quote); pair it with a renderer registered through
  /// [`Self::custom_block`] so the block renders as a native gpui element.
  pub fn prepend_block(mut self, block: MarkdownBlock) -> Self {
    self.add_prepend_block(block);
    self
  }

  /// Appends a block to the rendered document without re-parsing the source.
  pub fn append_block(mut self, block: MarkdownBlock) -> Self {
    self.add_append_block(block);
    self
  }

  /// Merges another extension bundle into this one.
  ///
  /// Processors, renderers and injected blocks keep registration order; a
  /// later renderer for the same kind replaces an earlier one.
  pub fn merge(&mut self, other: MarkdownExtensions) {
    self.processors.extend(other.processors);
    self.custom_blocks.extend(other.custom_blocks);
    self.custom_inlines.extend(other.custom_inlines);
    self.prepend_blocks.extend(other.prepend_blocks);
    self.append_blocks.extend(other.append_blocks);
  }

  pub(crate) fn add_processor(&mut self, processor: impl MarkdownProcessor + 'static) {
    self.processors.push(Rc::new(processor));
  }

  pub(crate) fn add_custom_block(
    &mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomBlock, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.custom_blocks.insert(kind.into(), Rc::new(renderer));
  }

  pub(crate) fn add_custom_inline(
    &mut self, kind: impl Into<SharedString>,
    renderer: impl Fn(&MarkdownCustomInline, &mut Window, &mut App) -> AnyElement + 'static,
  ) {
    self.custom_inlines.insert(kind.into(), Rc::new(renderer));
  }

  pub(crate) fn add_prepend_block(&mut self, block: MarkdownBlock) {
    self.prepend_blocks.push(block);
  }

  pub(crate) fn add_append_block(&mut self, block: MarkdownBlock) {
    self.append_blocks.push(block);
  }

  pub(crate) fn has_processors(&self) -> bool {
    !self.processors.is_empty()
  }

  pub(crate) fn processor_refs(&self) -> Vec<&dyn MarkdownProcessor> {
    self
      .processors
      .iter()
      .map(|processor| processor.as_ref())
      .collect()
  }
}

/// Visits every block in `blocks`, depth-first, including nested blocks.
///
/// The visitor runs before recursing into a block's children, so replacing the
/// block removes its nested children from further visits.
pub fn visit_blocks_mut(blocks: &mut [MarkdownBlock], visitor: &mut dyn FnMut(&mut MarkdownBlock)) {
  for block in blocks {
    visitor(block);
    match block {
      MarkdownBlock::BlockQuote { blocks, .. }
      | MarkdownBlock::FootnoteDefinition { blocks, .. } => {
        visit_blocks_mut(blocks, visitor);
      }
      MarkdownBlock::List(list) => {
        for item in &mut list.items {
          visit_blocks_mut(&mut item.blocks, visitor);
        }
      }
      _ => {}
    }
  }
}

impl MarkdownBlock {
  /// Visits every inline sequence in this block tree, recursively.
  ///
  /// The visitor receives each paragraph, heading, table cell and nested
  /// inline container's `Vec<MarkdownInline>` and may rewrite it freely,
  /// including inserting [`MarkdownInline::Custom`] nodes.
  pub fn visit_inline_lists_mut(&mut self, visitor: &mut dyn FnMut(&mut Vec<MarkdownInline>)) {
    match self {
      MarkdownBlock::Paragraph(inlines) | MarkdownBlock::Heading { inlines, .. } => {
        visit_inline_list(inlines, visitor);
      }
      MarkdownBlock::BlockQuote { blocks, .. }
      | MarkdownBlock::FootnoteDefinition { blocks, .. } => {
        for block in blocks {
          block.visit_inline_lists_mut(visitor);
        }
      }
      MarkdownBlock::List(list) => {
        for item in &mut list.items {
          for block in &mut item.blocks {
            block.visit_inline_lists_mut(visitor);
          }
        }
      }
      MarkdownBlock::Table(table) => {
        for cell in &mut table.header.cells {
          visit_inline_list(cell, visitor);
        }
        for row in &mut table.rows {
          for cell in &mut row.cells {
            visit_inline_list(cell, visitor);
          }
        }
      }
      _ => {}
    }
  }
}

fn visit_inline_list(
  inlines: &mut Vec<MarkdownInline>, visitor: &mut dyn FnMut(&mut Vec<MarkdownInline>),
) {
  visitor(inlines);
  for inline in inlines.iter_mut() {
    match inline {
      MarkdownInline::Emphasis(inlines)
      | MarkdownInline::Strong(inlines)
      | MarkdownInline::Strikethrough(inlines)
      | MarkdownInline::Link { inlines, .. }
      | MarkdownInline::Image { alt: inlines, .. } => visit_inline_list(inlines, visitor),
      _ => {}
    }
  }
}
