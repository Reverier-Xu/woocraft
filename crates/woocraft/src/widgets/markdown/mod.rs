//! Markdown component: parser and gpui renderer.
//!
//! See [`Markdown`] for the element and [`ParsedMarkdown`] for the cacheable
//! parse result.
//!
//! The renderer is split by responsibility rather than by size:
//!
//! - [`parser`] turns CommonMark/GFM source into [`ParsedMarkdown`], the
//!   cacheable block tree.
//! - [`processor`] defines syntax processors, custom block/inline nodes and the
//!   [`MarkdownExtensions`] bundle used to inject native gpui components.
//! - [`palette`] resolves the active theme into the colors and inline styles
//!   the renderer uses.
//! - [`selection`] owns text-selection offsets over the rendered runs.
//! - [`table`] measures and renders tables.
//! - [`element`] is the component itself: block rendering plus the [`Markdown`]
//!   element and its builder.

use crate::Size;

/// Markdown body text sits at the default 1em (Medium) tier, so document-level
/// containers (code blocks, quotes, tables, image placeholders) derive their
/// size geometry from it.
pub(super) const DOCUMENT_SIZE: Size = Size::Medium;

mod cursor;
mod element;
mod palette;
mod parser;
mod processor;
mod selection;
mod table;

pub use cursor::MarkdownCursor;
pub use element::*;
pub use parser::*;
pub use processor::*;
