//! Editor backends that present a computed [`Diff`] to the text kernel.
//!
//! The unified backend flattens the diff into one synthetic line per display
//! line; the split backends each present one side with padding rows, so the
//! two editors share the same row count and stay aligned. Both rely on the
//! kernel's semantic line decorations and per-row highlight themes rather than
//! drawing anything themselves.

use std::{ops::Range, sync::Arc};

use gpui::{HighlightStyle, SharedString};
use ropey::Rope;

use super::engine::{Diff, DiffRowKind};
use crate::widgets::editor::{
  EditorActionSink, EditorBackend, EditorBackendCapabilities, EditorBackendEditRequest,
  EditorBackendEditResult, EditorContextMenuProvider, EditorEditError, EditorHighlighter,
  EditorHighlighterProvider, EditorLine, EditorLineDecoration, EditorLineDecorationKind,
  EditorSnapshot, EditorTextChange, HighlightTheme, Position, RopeExt as _, SyntaxHighlighter,
};

/// The prefix that marks a unified-diff line. It is fixed-width ASCII so the
/// emphasis ranges stored against the source line translate by a constant.
const UNIFIED_PREFIX_LEN: usize = 2;

#[derive(Clone)]
struct DiffSnapshot {
  revision: u64,
  text: Rope,
  line_numbers: Vec<SharedString>,
  max_line_number: SharedString,
  decorations: Vec<Option<EditorLineDecoration>>,
}

impl DiffSnapshot {
  fn new(
    revision: u64, lines: Vec<SharedString>, line_numbers: Vec<SharedString>,
    max_line_number: SharedString, decorations: Vec<Option<EditorLineDecoration>>,
  ) -> Self {
    let text = Rope::from(lines.join("\n"));
    Self {
      revision,
      text,
      line_numbers,
      max_line_number,
      decorations,
    }
  }
}

impl EditorSnapshot for DiffSnapshot {
  fn revision(&self) -> u64 {
    self.revision
  }

  fn byte_len(&self) -> u64 {
    self.text.len() as u64
  }

  fn line_count(&self) -> u64 {
    self.text.lines_len() as u64
  }

  fn line_number_text(&self, row: u64) -> SharedString {
    self
      .line_numbers
      .get(row as usize)
      .cloned()
      .unwrap_or_default()
  }

  fn max_line_number_text(&self) -> SharedString {
    self.max_line_number.clone()
  }

  fn line_decoration(&self, row: u64) -> Option<EditorLineDecoration> {
    self.decorations.get(row as usize).cloned().flatten()
  }

  fn line(&self, row: u64) -> Option<EditorLine> {
    let row = row as usize;
    if row >= self.text.lines_len() {
      return None;
    }
    let start = self.text.line_start_offset(row) as u64;
    let end = self.text.line_end_offset(row) as u64;
    Some(EditorLine {
      row: row as u64,
      byte_range: start..end,
      text: SharedString::from(self.text.slice_line(row).to_string()),
      line_number: self.line_number_text(row as u64),
    })
  }

  fn text_for_range(&self, range: Range<u64>) -> Option<SharedString> {
    let start = (range.start as usize).min(self.text.len());
    let end = (range.end as usize).min(self.text.len());
    Some(SharedString::from(self.text.slice(start..end).to_string()))
  }

  fn rope(&self) -> Rope {
    self.text.clone()
  }

  fn position_to_offset(&self, position: &Position) -> u64 {
    self.text.position_to_offset(position) as u64
  }

  fn offset_to_position(&self, offset: u64) -> Position {
    let offset = self.text.clip_offset(
      (offset as usize).min(self.text.len()),
      gpui_sum_tree::Bias::Left,
    );
    self.text.offset_to_position(offset)
  }
}

/// Where one synthetic row inherits syntax highlighting from.
#[derive(Clone)]
struct HighlightSpan {
  source_index: usize,
  target: Range<usize>,
  source: Range<usize>,
}

#[derive(Clone)]
struct DiffHighlighterSpec {
  sources: Vec<Option<(SharedString, Rope)>>,
  rows: Vec<Option<HighlightSpan>>,
  row_targets: Vec<Range<usize>>,
}

struct DiffHighlighter {
  sources: Vec<Option<SyntaxHighlighter>>,
  rows: Vec<Option<HighlightSpan>>,
  row_targets: Vec<Range<usize>>,
}

impl DiffHighlighter {
  fn new(spec: DiffHighlighterSpec) -> Self {
    let sources = spec
      .sources
      .into_iter()
      .map(|source| {
        source.map(|(language, rope)| {
          let mut highlighter = SyntaxHighlighter::new(language.as_ref());
          highlighter.update(None, &rope);
          highlighter
        })
      })
      .collect();
    Self {
      sources,
      rows: spec.rows,
      row_targets: spec.row_targets,
    }
  }
}

impl EditorHighlighter for DiffHighlighter {
  fn sync(&mut self, _snapshot: &dyn EditorSnapshot, _change: Option<&EditorTextChange>) {
    // A rebuilt diff creates a fresh backend and a fresh highlighter, so the
    // parse state is already current when this highlighter is installed.
  }

  fn highlight_range(
    &self, _snapshot: &dyn EditorSnapshot, range: Range<u64>, theme: &HighlightTheme,
  ) -> Vec<(Range<u64>, HighlightStyle)> {
    let range = range.start as usize..range.end as usize;
    let mut styles = Vec::new();
    // Rows are ordered by their synthetic byte start, so a visible range only
    // touches the contiguous slice around it.
    let first = self
      .row_targets
      .partition_point(|target| target.end <= range.start);
    for (span, target) in self.rows[first..]
      .iter()
      .zip(self.row_targets[first..].iter())
    {
      if target.start >= range.end {
        break;
      }
      let Some(span) = span else {
        continue;
      };
      if span.target.end <= range.start || span.target.start >= range.end {
        continue;
      }
      let Some(Some(source)) = self.sources.get(span.source_index) else {
        continue;
      };
      let delta = span.target.start as isize - span.source.start as isize;
      for (source_range, style) in source.styles(&span.source, theme) {
        let start = (source_range.start as isize + delta)
          .max(span.target.start as isize)
          .max(range.start as isize);
        let end = (source_range.end as isize + delta)
          .min(span.target.end as isize)
          .min(range.end as isize);
        if start < end {
          styles.push((start as u64..end as u64, style));
        }
      }
    }
    styles
  }
}

fn source_line_starts(lines: &[SharedString]) -> Vec<usize> {
  let mut starts = Vec::with_capacity(lines.len());
  let mut offset = 0;
  for line in lines {
    starts.push(offset);
    offset += line.len() + 1;
  }
  starts
}

fn line_number(index: Option<u32>) -> SharedString {
  index
    .map(|index| SharedString::from((index + 1).to_string()))
    .unwrap_or_default()
}

/// A synthetic line being assembled for a snapshot, together with where its
/// syntax colours come from.
struct Builder {
  lines: Vec<SharedString>,
  line_numbers: Vec<SharedString>,
  decorations: Vec<Option<EditorLineDecoration>>,
  spans: Vec<Option<HighlightSpan>>,
  row_targets: Vec<Range<usize>>,
  next_start: usize,
}

impl Builder {
  fn new(capacity: usize) -> Self {
    Self {
      lines: Vec::with_capacity(capacity),
      line_numbers: Vec::with_capacity(capacity),
      decorations: Vec::with_capacity(capacity),
      spans: Vec::with_capacity(capacity),
      row_targets: Vec::with_capacity(capacity),
      next_start: 0,
    }
  }

  fn push(
    &mut self, text: String, number: SharedString, decoration: Option<EditorLineDecoration>,
    span: Option<HighlightSpan>,
  ) {
    let start = self.next_start;
    let text = SharedString::from(text);
    self.next_start += text.len() + 1;
    self.row_targets.push(start..start + text.len());
    self.lines.push(text);
    self.line_numbers.push(number);
    self.decorations.push(decoration);
    self.spans.push(span.map(|mut span| {
      span.target = start + span.target.start..start + span.target.end;
      span
    }));
  }

  fn finish(
    self, revision: u64, max_line_number: SharedString,
  ) -> (
    Arc<DiffSnapshot>,
    Vec<Option<HighlightSpan>>,
    Vec<Range<usize>>,
  ) {
    let snapshot = Arc::new(DiffSnapshot::new(
      revision,
      self.lines,
      self.line_numbers,
      max_line_number,
      self.decorations,
    ));
    (snapshot, self.spans, self.row_targets)
  }
}

fn emphasis(prefix_len: usize, ranges: &[Range<usize>]) -> Vec<Range<usize>> {
  ranges
    .iter()
    .map(|range| range.start + prefix_len..range.end + prefix_len)
    .collect()
}

/// The unified-diff backend: one editor, lines prefixed with `+ `, `- ` or
/// `  `, and hunk header rows between folded regions.
pub(super) struct UnifiedDiffBackend {
  revision: u64,
  snapshot: Arc<DiffSnapshot>,
  spec: Arc<DiffHighlighterSpec>,
}

impl UnifiedDiffBackend {
  pub(super) fn new(diff: Arc<Diff>, language: SharedString, revision: u64) -> Self {
    let old_starts = source_line_starts(diff.old_lines());
    let new_starts = source_line_starts(diff.new_lines());
    let mut builder = Builder::new(diff.rows().len());

    let push_old = |builder: &mut Builder,
                    row_kind: DiffRowKind,
                    text_prefix: &str,
                    row: &super::engine::DiffRow| {
      let line = diff.old_line(row).unwrap_or("");
      let index = row.old_line.unwrap_or(0) as usize;
      let source_start = old_starts.get(index).copied().unwrap_or(0);
      let text = format!("{text_prefix}{line}");
      let target_start = UNIFIED_PREFIX_LEN;
      let decoration = if row_kind == DiffRowKind::Context {
        None
      } else {
        Some(
          EditorLineDecoration::new(EditorLineDecorationKind::Removed)
            .with_emphasis(emphasis(UNIFIED_PREFIX_LEN, &row.old_emphasis)),
        )
      };
      builder.push(
        text,
        line_number(row.old_line),
        decoration,
        Some(HighlightSpan {
          source_index: 0,
          target: target_start..target_start + line.len(),
          source: source_start..source_start + line.len(),
        }),
      );
    };
    let push_new = |builder: &mut Builder,
                    row_kind: DiffRowKind,
                    text_prefix: &str,
                    row: &super::engine::DiffRow| {
      let line = diff.new_line(row).unwrap_or("");
      let index = row.new_line.unwrap_or(0) as usize;
      let source_start = new_starts.get(index).copied().unwrap_or(0);
      let text = format!("{text_prefix}{line}");
      let target_start = UNIFIED_PREFIX_LEN;
      let decoration = if row_kind == DiffRowKind::Context {
        None
      } else {
        Some(
          EditorLineDecoration::new(EditorLineDecorationKind::Added)
            .with_emphasis(emphasis(UNIFIED_PREFIX_LEN, &row.new_emphasis)),
        )
      };
      builder.push(
        text,
        line_number(row.new_line),
        decoration,
        Some(HighlightSpan {
          source_index: 1,
          target: target_start..target_start + line.len(),
          source: source_start..source_start + line.len(),
        }),
      );
    };

    for row in diff.rows() {
      match row.kind {
        DiffRowKind::Hunk => {
          let text = row.hunk.map(|hunk| hunk.format()).unwrap_or_default();
          builder.push(
            text,
            SharedString::default(),
            Some(EditorLineDecoration::new(EditorLineDecorationKind::Hunk)),
            None,
          );
        }
        DiffRowKind::Context => push_old(&mut builder, DiffRowKind::Context, "  ", row),
        DiffRowKind::Removed => push_old(&mut builder, DiffRowKind::Removed, "- ", row),
        DiffRowKind::Added => push_new(&mut builder, DiffRowKind::Added, "+ ", row),
        DiffRowKind::Modified => {
          push_old(&mut builder, DiffRowKind::Modified, "- ", row);
          push_new(&mut builder, DiffRowKind::Modified, "+ ", row);
        }
      }
    }

    let max_line_number = SharedString::from(
      diff
        .old_lines()
        .len()
        .max(diff.new_lines().len())
        .max(1)
        .to_string(),
    );
    let (snapshot, spans, row_targets) = builder.finish(revision, max_line_number);
    let spec = Arc::new(DiffHighlighterSpec {
      sources: vec![
        Some((language.clone(), diff.old_rope().clone())),
        Some((language, diff.new_rope().clone())),
      ],
      rows: spans,
      row_targets,
    });
    Self {
      revision,
      snapshot,
      spec,
    }
  }
}

impl EditorActionSink for UnifiedDiffBackend {}
impl EditorContextMenuProvider for UnifiedDiffBackend {}

impl EditorBackend for UnifiedDiffBackend {
  fn revision(&self) -> u64 {
    self.revision
  }

  fn capabilities(&self) -> EditorBackendCapabilities {
    EditorBackendCapabilities {
      editable: false,
      custom_line_numbers: true,
      custom_highlighter: true,
    }
  }

  fn snapshot(&self) -> Arc<dyn EditorSnapshot> {
    self.snapshot.clone()
  }

  fn apply_edit(
    &mut self, _request: EditorBackendEditRequest,
  ) -> Result<EditorBackendEditResult, EditorEditError> {
    Err(EditorEditError::Unsupported)
  }
}

impl EditorHighlighterProvider for UnifiedDiffBackend {
  fn create_highlighter(&self) -> Option<Box<dyn EditorHighlighter>> {
    Some(Box::new(DiffHighlighter::new((*self.spec).clone())))
  }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SplitSide {
  Old,
  New,
}

/// One half of the split diff. Both halves iterate the same display rows, so a
/// padding row keeps the old and new documents aligned line for line.
pub(super) struct SplitDiffBackend {
  revision: u64,
  snapshot: Arc<DiffSnapshot>,
  spec: Arc<DiffHighlighterSpec>,
}

impl SplitDiffBackend {
  pub(super) fn new(
    diff: Arc<Diff>, side: SplitSide, language: SharedString, revision: u64,
  ) -> Self {
    let (starts, source_line_count, source_rope) = match side {
      SplitSide::Old => (
        source_line_starts(diff.old_lines()),
        diff.old_lines().len(),
        diff.old_rope().clone(),
      ),
      SplitSide::New => (
        source_line_starts(diff.new_lines()),
        diff.new_lines().len(),
        diff.new_rope().clone(),
      ),
    };

    let mut builder = Builder::new(diff.rows().len());
    for row in diff.rows() {
      let (text, number, decoration, source_index) = match (side, row.kind) {
        (SplitSide::Old, DiffRowKind::Hunk) => (
          row.hunk.map(|hunk| hunk.format()).unwrap_or_default(),
          SharedString::default(),
          Some(EditorLineDecoration::new(EditorLineDecorationKind::Hunk)),
          None,
        ),
        (SplitSide::New, DiffRowKind::Hunk) => (
          String::new(),
          SharedString::default(),
          Some(EditorLineDecoration::new(EditorLineDecorationKind::Hunk)),
          None,
        ),
        (_, DiffRowKind::Context) => {
          let (line, index) = match side {
            SplitSide::Old => (diff.old_line(row), row.old_line),
            SplitSide::New => (diff.new_line(row), row.new_line),
          };
          (
            line.unwrap_or("").to_string(),
            line_number(index),
            None,
            index.map(|index| index as usize),
          )
        }
        (SplitSide::Old, DiffRowKind::Modified | DiffRowKind::Removed) => {
          let line = diff.old_line(row).unwrap_or("");
          (
            line.to_string(),
            line_number(row.old_line),
            Some(
              EditorLineDecoration::new(EditorLineDecorationKind::Removed)
                .with_emphasis(row.old_emphasis.clone()),
            ),
            row.old_line.map(|index| index as usize),
          )
        }
        (SplitSide::New, DiffRowKind::Modified | DiffRowKind::Added) => {
          let line = diff.new_line(row).unwrap_or("");
          (
            line.to_string(),
            line_number(row.new_line),
            Some(
              EditorLineDecoration::new(EditorLineDecorationKind::Added)
                .with_emphasis(row.new_emphasis.clone()),
            ),
            row.new_line.map(|index| index as usize),
          )
        }
        (SplitSide::Old, DiffRowKind::Added) | (SplitSide::New, DiffRowKind::Removed) => {
          (String::new(), SharedString::default(), None, None)
        }
      };

      let span = source_index.map(|source_index| {
        let source_start = starts.get(source_index).copied().unwrap_or(0);
        HighlightSpan {
          source_index: 0,
          target: 0..text.len(),
          source: source_start..source_start + text.len(),
        }
      });
      builder.push(text, number, decoration, span);
    }

    let max_line_number = SharedString::from(source_line_count.max(1).to_string());
    let (snapshot, spans, row_targets) = builder.finish(revision, max_line_number);
    let spec = Arc::new(DiffHighlighterSpec {
      sources: vec![Some((language, source_rope))],
      rows: spans,
      row_targets,
    });
    Self {
      revision,
      snapshot,
      spec,
    }
  }
}

impl EditorActionSink for SplitDiffBackend {}
impl EditorContextMenuProvider for SplitDiffBackend {}

impl EditorBackend for SplitDiffBackend {
  fn revision(&self) -> u64 {
    self.revision
  }

  fn capabilities(&self) -> EditorBackendCapabilities {
    EditorBackendCapabilities {
      editable: false,
      custom_line_numbers: true,
      custom_highlighter: true,
    }
  }

  fn snapshot(&self) -> Arc<dyn EditorSnapshot> {
    self.snapshot.clone()
  }

  fn apply_edit(
    &mut self, _request: EditorBackendEditRequest,
  ) -> Result<EditorBackendEditResult, EditorEditError> {
    Err(EditorEditError::Unsupported)
  }
}

impl EditorHighlighterProvider for SplitDiffBackend {
  fn create_highlighter(&self) -> Option<Box<dyn EditorHighlighter>> {
    Some(Box::new(DiffHighlighter::new((*self.spec).clone())))
  }
}
