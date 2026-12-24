//! Diff support for the editor: a pure line diff engine, unified and split
//! editor backends, and the [`DiffState`]/[`DiffEditor`] view pair.
//!
//! The engine ([`Diff`], [`DiffStats`], [`DiffRow`]) computes aligned rows,
//! hunks and in-line emphasis from two texts. The backends feed those rows to
//! the editor kernel through the public [`EditorBackend`](super::EditorBackend)
//! and line-decoration APIs, so the diff view inherits the kernel's shaping,
//! wrapping, scrolling, selection, search and syntax highlighting instead of
//! re-implementing them.

mod backend;
mod engine;
mod rail;
mod split;
mod state;

pub use engine::{Diff, DiffRow, DiffRowKind, DiffStats, HunkHeader};
pub use state::{DiffEditor, DiffLayout, DiffOptions, DiffState};
