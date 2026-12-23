//! Semantic decorations a backend can attach to lines of an editor.
//!
//! The editor kernel owns the rendering of these decorations — background,
//! gutter marker, in-line emphasis and foreground — and maps each kind to the
//! active theme's tokens. A backend only says *what* a line is (an added line,
//! a removed line, a hunk header); it never supplies colours itself.

use std::ops::Range;

/// The semantic role of a decorated line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorLineDecorationKind {
  /// A line added relative to the compared document.
  Added,
  /// A line removed relative to the compared document.
  Removed,
  /// A separator line (a diff hunk header) that groups changed regions.
  Hunk,
}

/// A decoration attached to one logical line of an [`super::EditorSnapshot`].
///
/// `emphasis` holds byte ranges relative to the start of the line's text (as
/// rendered by the editor), marking a stronger in-line change highlight for
/// word-level diffs. The ranges are optional; a plain line-level decoration
/// leaves them empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLineDecoration {
  pub kind: EditorLineDecorationKind,
  pub emphasis: Vec<Range<usize>>,
}

impl EditorLineDecoration {
  pub fn new(kind: EditorLineDecorationKind) -> Self {
    Self {
      kind,
      emphasis: Vec::new(),
    }
  }

  pub fn with_emphasis(mut self, emphasis: Vec<Range<usize>>) -> Self {
    self.emphasis = emphasis;
    self
  }
}
