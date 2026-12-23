//! Semantic decorations a backend can attach to lines of an editor.
//!
//! The editor kernel owns the rendering of these decorations — background,
//! gutter marker, in-line emphasis and foreground — and maps each kind to the
//! active theme's tokens. A backend only says *what* a line is (an added line,
//! a removed line, a hunk header); it never supplies colours itself.

use std::ops::Range;

use gpui::Hsla;

use crate::{ColorExt as _, foreground_for};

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
/// word-level diffs. A pure added/removed line has no untouched text to keep
/// on the base wash, so `line_emphasis` paints the whole row at the emphasis
/// strength instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorLineDecoration {
  pub kind: EditorLineDecorationKind,
  pub emphasis: Vec<Range<usize>>,
  pub line_emphasis: bool,
}

impl EditorLineDecoration {
  pub fn new(kind: EditorLineDecorationKind) -> Self {
    Self {
      kind,
      emphasis: Vec::new(),
      line_emphasis: false,
    }
  }

  pub fn with_emphasis(mut self, emphasis: Vec<Range<usize>>) -> Self {
    self.emphasis = emphasis;
    self
  }

  /// Paint the whole row at the emphasis strength: used when the entire line
  /// is new or deleted rather than a partial edit within the line.
  pub fn with_line_emphasis(mut self) -> Self {
    self.line_emphasis = true;
    self
  }
}

/// The resolved diff colours for the active theme.
///
/// There are no dedicated diff colour tokens: the line wash is the semantic
/// `success` / `danger` fill overlaid with alpha on the editor background, and
/// every text colour is solved for body-text contrast against that composite.
/// The emphasis wash is the stronger alpha composite; solving against it makes
/// the same foreground also valid on the lighter line wash.
#[derive(Clone, Copy)]
pub(crate) struct DiffPalette {
  added: Hsla,
  added_emphasis: Hsla,
  added_foreground: Hsla,
  removed: Hsla,
  removed_emphasis: Hsla,
  removed_foreground: Hsla,
  hunk: Hsla,
  hunk_foreground: Hsla,
}

impl DiffPalette {
  pub(crate) fn new(theme: &crate::Theme) -> Self {
    let base = theme.editor_background;
    let added = base.blend(theme.success.opacity(crate::opacity::DIFF_LINE));
    let added_emphasis = base.blend(theme.success.opacity(crate::opacity::DIFF_EMPHASIS));
    let removed = base.blend(theme.danger.opacity(crate::opacity::DIFF_LINE));
    let removed_emphasis = base.blend(theme.danger.opacity(crate::opacity::DIFF_EMPHASIS));
    Self {
      added,
      added_emphasis,
      added_foreground: foreground_for(added_emphasis),
      removed,
      removed_emphasis,
      removed_foreground: foreground_for(removed_emphasis),
      hunk: theme.muted,
      hunk_foreground: theme.muted_foreground,
    }
  }

  pub(crate) fn background(&self, kind: EditorLineDecorationKind) -> Hsla {
    match kind {
      EditorLineDecorationKind::Added => self.added,
      EditorLineDecorationKind::Removed => self.removed,
      EditorLineDecorationKind::Hunk => self.hunk,
    }
  }

  pub(crate) fn emphasis(&self, kind: EditorLineDecorationKind) -> Hsla {
    match kind {
      EditorLineDecorationKind::Added => self.added_emphasis,
      EditorLineDecorationKind::Removed => self.removed_emphasis,
      EditorLineDecorationKind::Hunk => self.hunk,
    }
  }

  pub(crate) fn foreground(&self, kind: EditorLineDecorationKind) -> Hsla {
    match kind {
      EditorLineDecorationKind::Added => self.added_foreground,
      EditorLineDecorationKind::Removed => self.removed_foreground,
      EditorLineDecorationKind::Hunk => self.hunk_foreground,
    }
  }
}
